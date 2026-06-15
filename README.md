# NixOS vxwm starter

This repo packages [vxwm](https://codeberg.org/wh1tepearl/vxwm) and exposes:

- a reusable module
- a bootable flake host in `hosts/nixos`
- a helper app that generates `hardware-configuration.nix`

## What is included

- A pinned `vxwm` derivation in `packages/vxwm`
- A minimal compile-time config with:
- infinite tags left enabled
- `alacritty` as the terminal
- `dmenu` as the launcher
- optional upstream extras like zoom and external bars removed
- A NixOS module in `modules/vxwm.nix`
- A sample host config in `examples/configuration.nix`
- A bootable host config in `hosts/nixos`
- An app: `nix run .#generate-hardware-config -- hosts/nixos`

## Upstream startup model

The upstream README expects `vxwm` to be launched from `startx` through an `xinitrc`. This repo follows that model instead of adding a display manager.

When enabled, the module installs `/etc/X11/xinit/xinitrc` that:

- sets the default X cursor
- updates the `vxwm` status bar clock every 30 seconds
- starts `vxwm` under `dbus-run-session`

## Use it in your host config

Import the module and enable it:

```nix
{
  imports = [
    inputs.self.nixosModules.vxwm
    ./hardware-configuration.nix
  ];

  desktop.vxwm.enable = true;
}
```

Then rebuild and log into a TTY:

```bash
sudo nixos-rebuild switch --flake .#your-host
startx
```

## Bootable flake

The repo now includes `nixosConfigurations.nixos`, so you can rebuild directly from this checkout:

```bash
nix run .#generate-hardware-config -- hosts/nixos
sudo nixos-rebuild switch --flake .#nixos
startx
```

Change these first in `hosts/nixos/configuration.nix`:

- `users.users.vxwwx`
- `networking.hostName`
- `time.timeZone`

If you move this config to another machine, regenerate the hardware file again:

```bash
nix run .#generate-hardware-config -- hosts/nixos
```

## Default keybindings

- `Super+Shift+Enter`: terminal
- `Super+p`: app launcher
- `Super+t`: tiled layout
- `Super+f`: floating layout
- `Super+m`: monocle layout
- `Super+Shift+q`: quit `vxwm`
- `Super+r`: return the infinite canvas to origin
- `Super+Shift+Arrow`: move around the canvas

## Files to tweak first

- `packages/vxwm/config.h`: colors, keybindings, layouts, commands
- `packages/vxwm/modules.h`: feature toggles
- `modules/vxwm.nix`: reusable session module
- `hosts/nixos/configuration.nix`: bootable host config
- `hosts/nixos/hardware-configuration.nix`: generated machine hardware config
