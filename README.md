# NixOS flake

Personal NixOS configuration: a niri fork (scrolling strip plus an infinite canvas mode)
and the `rice` Rust shell. One host, `Ivant-main` (AMD GPU, Secure Boot via lanzaboote,
home-manager as a NixOS module).

## Layout

```text
flake.nix  flake.lock
hosts/Ivant-main/     the machine: default, boot, storage, hardware-configuration,
                      vars (plain data), packages, desktop (sets the rice.* options)
modules/base/         shared system settings: nix, locale, boot, fonts, zsh, starship,
                      tmux, gh, docker/, openvpn/
modules/apps/         kitty, yazi, fm, flclashx, claude-desktop, browsers, neovim/
modules/desktop/      the rice desktop; default.nix declares the rice.* options
  niri.nix            /etc/niri/config.kdl, assembled from niri/*.nix (Nix data -> KDL)
  niri/               layout, animations, workspaces (hidden scratchpad), input, rules, binds
  shell.nix           rice-shell user service, /etc/rice/{theme,shell.json,keybinds.json},
                      theme-apply activation hook, polkit agent choice
  session.nix         greetd + rice-greeter (or tuigreet), session entry
  portals.nix audio.nix env.nix theme.nix lock.nix power.nix
packages/             adspower, octo-browser, dolphin-anty, flclashx, learnharness,
                      multica, fm (GPUI file manager), rice (Cargo workspace in ./rice)
overlays/             discord.nix, rice.nix (adds pkgs.rice and pkgs.fm)
rice/                 the shell's Cargo workspace (ARCHITECTURE.md is the contract)
tests/vm.nix          VM test: greetd login, niri, rice-shell, `rice ping`
docs/KEYBINDS.md      keybind table (source: modules/desktop/niri/binds.nix)
docs/design/          design tokens and mock pages
```

## Inputs worth knowing

- `niri`: the fork, `git+file` on branch `rice` (`/mnt/storage/projects/rice/rice-design/niri`).
  After committing there run `nix flake update niri` and commit the new `flake.lock`.
  `RICE-FORK.md` in that repo documents every option and action the config uses.
- `fm-src`: the file manager checkout (`git+file`, `flake = false`), built by `packages/fm`.
- `crane`: builds the `rice` workspace.

## Check, build, switch, roll back

```sh
nix flake check --no-build                         # evaluates everything, incl. the keybind assertions
nix build .#niri                                   # the compositor fork
nix build .#rice                                   # rice, rice-shell, rice-lock (crane)
nix build .#fm                                     # file manager
nix build .#checks.x86_64-linux.vm                 # VM test (needs KVM)

sudo nixos-rebuild build  --flake .#Ivant-main     # build only, nothing activates
sudo nixos-rebuild switch --flake .#Ivant-main     # activate now (the `rebuild` zsh alias)
sudo nixos-rebuild boot   --flake .#Ivant-main     # activate on next boot

sudo nixos-rebuild switch --rollback               # back to the previous generation
nixos-rebuild list-generations                     # or pick one in the boot menu
nix develop                                        # dev shell from rice/shell.nix
```

Disk is tight on this machine: build the system once, not every package separately.

The generated niri config can be checked without a session. Write it out and validate it
with the fork's binary (a file validation, not a compositor start):

```sh
nix eval --raw '.#nixosConfigurations.Ivant-main.config.environment.etc."niri/config.kdl".text' > /tmp/config.kdl
$(nix build .#niri --no-link --print-out-paths)/bin/niri validate -c /tmp/config.kdl
```

## Theme and keybinds

- **Theme.** `rice.theme` (ash, ink, midnight, moss, dusk) is the configured default and
  lands in `/etc/rice/theme`. `rice theme set|cycle|pick|apply` switches at runtime and
  writes `~/.local/state/rice/generated/` (`kitty.conf`, `starship-palette.toml`,
  `nvim.lua`, `gtk.css`, `niri.kdl`; contract in `rice/ARCHITECTURE.md` section 8).
  `home-manager` runs `rice theme apply --quiet` on activation.
- **niri config.** `/etc/niri/config.kdl` carries the Ash values for everything the fork
  adds: title strips, focus ring with gap, canvas grid and regions, zoom steps, canvas
  animations, the hidden `scratch` workspace, window rules. The last line includes the
  generated `niri.kdl`, which restates the theme-dependent keys (colours, gaps, fonts,
  grid style, corner radius, default workspace mode, top strut, and for the floating themes the
  work-area outline and clip).
  Both are parsed into one config and merge per key; the comment at the top of
  `modules/desktop/niri/layout.nix` lists the exceptions (`struts` on equal sides, sticky `off`,
  accumulating window rules). `niri.service` gets `NIRI_CONFIG`, so a leftover
  `~/.config/niri` is ignored.
- **Keybinds.** Nix data in `modules/desktop/niri/binds.nix`, rendered to the `binds`
  block, to `/etc/rice/keybinds.json` (the `Super+/` cheatsheet) and mirrored by hand in
  `docs/KEYBINDS.md`. A build assertion rejects a key combination bound twice.
- **Options worth knowing** (`modules/desktop/default.nix`): `rice.apps.*`, `rice.dock.pinned`,
  `rice.outputs`, `rice.layout.topStrut`, `rice.scratchpad.{enable,name}`,
  `rice.windowRules.noTitleBar` (app-id regexes that get no compositor title strip).

## Fallbacks

| Option | Default | Fallback |
| --- | --- | --- |
| `rice.shell.enable` | `false` (Ivant-main sets `true`) | `false`: no `rice-shell` service, no shell binds (the ones with a niri equivalent keep it), no `/etc/rice/keybinds.json`; niri and the static config still work |
| `rice.polkitAgent` | `soteria` | `rice` selects the shell's built-in agent (needs the shell) |
| `rice.greeter.kind` | `tuigreet` | `rice` opts into the graphical rice-greeter; never seen working end to end yet (the VM test cannot show it), so enable it after a first successful login and keep Ctrl+Alt+F2 in mind |
| `rice.scratchpad.enable` | `true` | `false`: no hidden workspace (Super+N is `focus-workspace N` either way, the fork skips hidden workspaces when counting) |
| `rice.fm.enable` | `true` | `false` if `packages/fm` does not build |

## New host / hardware config

```sh
rice sys generate-hardware-config <host>
```

writes `hosts/<host>/hardware-configuration.nix` (wraps `nixos-generate-config
--show-hardware-config`).
