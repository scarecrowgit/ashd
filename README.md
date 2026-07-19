# NixOS Config

Multi-host NixOS flake with shared modules and host-local configuration.

## Structure

```text
.
├── flake.nix
├── flake.lock
├── hosts/
│   └── host1/
├── modules/
│   ├── base/
│   └── desktop/
└── packages/
    ├── adspower/
    ├── dolphin-anty/
    ├── keybinds-help/
    ├── octo-browser/
    ├── st/
    ├── vcompmgr/
    └── vxwm/
```

## Directories

- `flake.nix`: flake entrypoint, exports all hosts from `hosts/`
- `hosts/<name>/`: one machine
- `hosts/<name>/vars.nix`: simple host variables
- `hosts/<name>/default.nix`: assembles the host
- `hosts/<name>/boot.nix`: bootloader configuration
- `hosts/<name>/desktop.nix`: selects and configures the desktop stack
- `hosts/<name>/packages.nix`: host-specific package list
- `hosts/<name>/hardware-configuration.nix`: generated hardware config
- `modules/base/`: shared settings for all hosts
- `modules/desktop/`: reusable desktop modules like `vxwm` and `hyprland`
- `packages/`: custom packages built by this repo

## Commands

Build a host:

```bash
sudo nixos-rebuild switch --flake .#host1
```

Generate hardware config for a host:

```bash
nix run .#generate-hardware-config -- hosts/host1
```

Evaluate a host without switching:

```bash
nix eval "path:$PWD#nixosConfigurations.\"host1\".config.system.build.toplevel.drvPath"
```
