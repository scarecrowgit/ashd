# ashd

A Linux desktop built as one piece: a fork of the [niri](https://github.com/niri-wm/niri)
compositor with a scrolling strip **and** an infinite canvas per workspace, the `ashd` shell
written in Rust on [GPUI](https://github.com/zed-industries/zed) (rail, status bar, dock,
launcher, notifications, quick settings, scratchpad, minimap, overview, lock screen, …), two
GPUI apps made for it (**File Manager** and **Activity Monitor**), and the NixOS flake that
ties them together. No scripts: every helper is the `ashd` binary.

| | |
| --- | --- |
| ![Ash theme](docs/screenshots/desktop-ash.png) | ![Canvas mode](docs/screenshots/canvas.png) |
| ![Launcher](docs/screenshots/launcher.png) | ![Quick settings](docs/screenshots/quick-settings.png) |
| ![Scratchpad](docs/screenshots/scratch-shown.png) | ![Notifications](docs/screenshots/notifications.png) |
| ![Activity Monitor](docs/screenshots/activity-monitor.png) | ![File Manager](docs/screenshots/file-manager.png) |
| ![Overview](docs/screenshots/overview.png) | ![Lumen theme](docs/screenshots/theme-lumen.png) |

The shell has two designs, and the theme picks one: `ash` (amber on graphite: title strips, a strip header,
bordered cards) and `lumen` (monochrome: hairlines, one lit frame at a time, the overview in rows).
`ashd theme set` switches a running shell from one to the other.

- **Activity Monitor** (`ashd-am`): htop and btop in one window, with history. Per-core CPU,
  memory, disks, network and GPU meters; 5 min / 1 h / 24 h / 7 day charts with a time
  cursor that rewinds every meter and the process table to that moment; process tree,
  threads, per-process detail (files, environment, strace, locks, affinity, I/O), nice and
  signals.
- **File Manager** (`ashd-fm`): keyboard-first, tabs, quick look, archives, git status,
  devices, and the system file chooser (xdg-desktop-portal) and "show in folder" service.
- **Overview** (Super+Esc): niri's own, with live windows to drag between workspaces and
  monitors, and a search field: type and the windows that do not match dim.

The screenshots are taken in a nested test session.

- **Compositor fork:** [scarecrowgit/niri](https://github.com/scarecrowgit/niri), branch
  `ashd`; `ASHD-FORK.md` there documents what it adds.
- **Building and testing everything:** [docs/BUILD.md](docs/BUILD.md).
- **Shell internals:** [ashd/ARCHITECTURE.md](ashd/ARCHITECTURE.md),
  [docs/GPUI-NOTES.md](docs/GPUI-NOTES.md). **Keys:** [docs/KEYBINDS.md](docs/KEYBINDS.md).
- **Licence:** the `ashd/` workspace is GPL-3.0-or-later (it vendors niri's `niri-ipc`).

This is also a personal NixOS configuration: one host, `Ivant-main` (AMD GPU, Secure Boot
via lanzaboote, home-manager as a NixOS module). Take `modules/desktop` and `ashd/`; the
host and app list are specific to that machine.

## Layout

```text
flake.nix  flake.lock
hosts/Ivant-main/     the machine: default, boot, storage, hardware-configuration,
                      vars (plain data), packages, desktop (sets the ashd.* options)
modules/base/         shared system settings: nix, locale, boot, fonts, zsh, starship,
                      tmux, gh, docker/, openvpn/
modules/apps/         kitty, yazi, fm + am (files.nix), flclashx, claude-desktop, browsers, neovim/
modules/desktop/      the ashd desktop; default.nix declares the ashd.* options
  niri.nix            /etc/niri/config.kdl, assembled from niri/*.nix (Nix data -> KDL)
  niri/               layout, animations, workspaces (hidden scratchpad), input, rules, binds
  shell.nix           ashd-shell user service, /etc/ashd/{theme,shell.json,keybinds.json},
                      theme-apply activation hook, polkit agent choice
  session.nix         greetd + ashd-greeter (or tuigreet), session entry
  portals.nix audio.nix env.nix theme.nix lock.nix power.nix
packages/             adspower, octo-browser, dolphin-anty, flclashx, learnharness,
                      multica, fm (File Manager), am (Activity Monitor),
                      ashd (Cargo workspace in ./ashd)
overlays/             discord.nix, ashd.nix (adds pkgs.ashd, pkgs.fm and pkgs.am)
ashd/                 the shell's Cargo workspace (ARCHITECTURE.md is the contract)
tests/vm.nix          VM test: greetd login, niri, ashd-shell, `ashd ping`
docs/BUILD.md         how to build, test and install
docs/KEYBINDS.md      keybind table (source: modules/desktop/niri/binds.nix)
docs/screenshots/     the pictures above
```

## Inputs worth knowing

- `niri`: the fork, [scarecrowgit/niri](https://github.com/scarecrowgit/niri), branch `ashd`.
  After pushing there run `nix flake update niri` and commit the new `flake.lock`.
  `ASHD-FORK.md` in that repo documents every option and action the config uses.
- `fm-src`: File Manager, [scarecrowgit/ashd-fm](https://github.com/scarecrowgit/ashd-fm)
  (`flake = false`), built by `packages/fm`.
- `am-src`: Activity Monitor, the `ashd-am` repository (`flake = false`), built by
  `packages/am`.
- `crane`: builds the `ashd` workspace.

## Check, build, switch, roll back

```sh
nix flake check --no-build                         # evaluates everything, incl. the keybind assertions
nix build .#niri                                   # the compositor fork
nix build .#ashd                                   # ashd, ashd-shell, ashd-lock (crane)
nix build .#fm                                     # File Manager
nix build .#am                                     # Activity Monitor
nix build .#checks.x86_64-linux.vm                 # VM test (needs KVM)
nix build .#checks.x86_64-linux.greeter-pam        # VM test: who gets in at the login screen
nix build .#checks.x86_64-linux.vm-login           # VM test: the drawn login screen in both themes, in and out

sudo nixos-rebuild build  --flake .#Ivant-main     # build only, nothing activates
sudo nixos-rebuild switch --flake .#Ivant-main     # activate now (the `rebuild` zsh alias)
sudo nixos-rebuild boot   --flake .#Ivant-main     # activate on next boot

sudo nixos-rebuild switch --rollback               # back to the previous generation
nixos-rebuild list-generations                     # or pick one in the boot menu
nix develop                                        # dev shell from ashd/shell.nix
```

Details, the dev loop and the test harness: [docs/BUILD.md](docs/BUILD.md).

The generated niri config can be checked without a session. Write it out and validate it
with the fork's binary (a file validation, not a compositor start):

```sh
nix eval --raw '.#nixosConfigurations.Ivant-main.config.environment.etc."niri/config.kdl".text' > /tmp/config.kdl
$(nix build .#niri --no-link --print-out-paths)/bin/niri validate -c /tmp/config.kdl
```

## Theme and keybinds

- **Theme.** `ashd.theme` (ash or lumen) picks the colours and the layout of the shell, the lock and the
  login screen, and what niri draws around the windows. It is the configured default and
  lands in `/etc/ashd/theme`. `ashd theme set|cycle|pick|apply` switches at runtime and
  writes `~/.local/state/ashd/generated/` (`kitty.conf`, `starship-palette.toml`,
  `nvim.lua`, `gtk.css`, `niri.kdl`; contract in `ashd/ARCHITECTURE.md` section 8).
  `home-manager` runs `ashd theme apply --quiet` on activation.
- **niri config.** `/etc/niri/config.kdl` carries the Ash values for everything the fork
  adds: the ring of the focused window, title strips, canvas captions, grid and regions, zoom steps, canvas
  animations, the hidden `scratch` workspace, window rules. The last line includes the
  generated `niri.kdl`, which restates the theme-dependent keys (colours, gaps, fonts,
  grid style, corner radius, default workspace mode, top strut). For `ash` that is a ring with a gap,
  title strips, room for the strip header and the overview as labelled cards; for `lumen` the light on
  the focused window, the switcher's band and the overview in rows.
  Both are parsed into one config and merge per key; the comment at the top of
  `modules/desktop/niri/layout.nix` lists the exceptions (`struts` on equal sides, sticky `off`,
  accumulating window rules). `niri.service` gets `NIRI_CONFIG`, so a leftover
  `~/.config/niri` is ignored.
- **Keybinds.** Nix data in `modules/desktop/niri/binds.nix`, rendered to the `binds`
  block, to `/etc/ashd/keybinds.json` (the `Super+/` cheatsheet) and mirrored by hand in
  `docs/KEYBINDS.md`. A build assertion rejects a key combination bound twice.
- **Options worth knowing** (`modules/desktop/default.nix`): `ashd.apps.*`, `ashd.dock.pinned` (the default
  dock; right-click an app or `ashd dock pin|unpin|list|reset` changes it at runtime),
  `ashd.outputs`, `ashd.scratchpad.{enable,name}`.

## Fallbacks

| Option | Default | Fallback |
| --- | --- | --- |
| `ashd.shell.enable` | `false` (Ivant-main sets `true`) | `false`: no `ashd-shell` service, no shell binds (the ones with a niri equivalent keep it), no `/etc/ashd/keybinds.json`; niri and the static config still work |
| `ashd.polkitAgent` | `soteria` | `ashd` selects the shell's built-in agent (needs the shell) |
| `ashd.greeter.kind` | `tuigreet` | `ashd` opts into the graphical ashd-greeter; the VM test `vm-login` shows it end to end without a GPU, a new machine's graphics driver it cannot show, so enable it after a first successful login and keep Ctrl+Alt+F2 in mind |
| `ashd.greeter.theme` | `null` | theme of the graphical login screen, layout included; `null`: that of `ashd.theme` (a theme picked in the session does not reach the login screen) |
| `ashd.greeter.face.enable` | `false` (surface sets `true`) | face sign-in on the graphical login screen (Howdy); the password always works, the login keyring stays locked after a face |
| `ashd.scratchpad.enable` | `true` | `false`: no hidden workspace (Super+N is `focus-workspace N` either way, the fork skips hidden workspaces when counting) |
| `ashd.fm.enable` | `true` | `false` if `packages/fm` does not build |

## New host / hardware config

```sh
ashd sys generate-hardware-config <host>
```

writes `hosts/<host>/hardware-configuration.nix` (wraps `nixos-generate-config
--show-hardware-config`).

<sub>ashd: Another SHell Daemon.</sub>
