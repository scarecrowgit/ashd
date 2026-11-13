# NixOS flake

Personal NixOS configuration: a niri fork plus the `rice` Rust shell. One host,
`Ivant-main` (AMD GPU, Secure Boot via lanzaboote, home-manager as a NixOS module).

## Layout

```text
flake.nix  flake.lock
hosts/Ivant-main/     one machine: default, boot, storage, hardware-configuration,
                      vars (plain data), packages, desktop (sets the rice.* options)
modules/base/         shared system settings: nix, locale, boot, fonts, zsh, starship,
                      tmux, gh, hermes, docker/, openvpn/
modules/apps/         kitty, yazi, files (fm), flclashx, claude-desktop, browsers,
                      neovim/, zen-twilight/
modules/desktop/      the rice desktop; default.nix declares the rice.* options
  niri.nix            /etc/niri/config.kdl, assembled from niri/*.nix (Nix data -> KDL)
  shell.nix           rice-shell user service, /etc/rice/{theme,shell.json,keybinds.json},
                      theme-apply activation hook
  session.nix portals.nix audio.nix env.nix theme.nix lock.nix
packages/             adspower, octo-browser, dolphin-anty, flclashx, learnharness,
                      multica, fm (GPUI file manager), rice (Cargo workspace in ./rice)
overlays/             discord.nix, rice.nix (adds pkgs.rice and pkgs.fm)
docs/KEYBINDS.md      keybind table (source: modules/desktop/niri/binds.nix)
```

## Inputs worth knowing

- `niri`: the fork, `git+file` on branch `rice`. After committing there run
  `nix flake update niri`. It becomes a GitHub URL once the fork is published.
- `fm-src`: the file manager checkout (`git+file`, `flake = false`), built by `packages/fm`.
- `crane`: builds the `rice` workspace.

## Commands

```sh
sudo nixos-rebuild switch --flake .#Ivant-main     # or the `rebuild` zsh alias
nix build .#niri                                   # the compositor fork
nix build .#fm                                     # file manager
nix build .#rice                                   # rice, rice-shell, rice-lock (crane)
nix build .#checks.x86_64-linux.vm                 # VM test: greetd login, niri, rice-shell, `rice ping` (needs KVM)
nix develop                                        # dev shell from rice/shell.nix, if present
```

`rice.shell.enable` (set in `hosts/Ivant-main/desktop.nix`) turns on `rice-shell.service`,
`/etc/rice/shell.json` (dock: terminal, browser, file manager from `rice.apps`, then
`rice.dock.pinned`), the shell keybinds and the `rice theme apply --quiet` home-manager
activation step. With it off, binds that need the shell are omitted or use fallbacks.

## Theme files

`rice theme set|apply` writes `~/.local/state/rice/generated/` (`kitty.conf`,
`starship-palette.toml`, `nvim.lua`, `gtk.css`, `niri.kdl`; contract in
`rice/ARCHITECTURE.md` section 8). kitty, niri, GTK and neovim include them when
present and fall back to the static Ash values written by Nix. `/etc/rice/theme` is the
configured default theme (`rice.theme`).

The compositor config lives in `/etc/niri/config.kdl`; `niri.service` gets
`NIRI_CONFIG` pointing at it, so a leftover `~/.config/niri` is ignored.

## New host / hardware config

```sh
rice sys generate-hardware-config <host>
```

writes `hosts/<host>/hardware-configuration.nix` (wraps `nixos-generate-config
--show-hardware-config`). Until the CLI exists, run
`nixos-generate-config --show-hardware-config > hosts/<host>/hardware-configuration.nix`.
