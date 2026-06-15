# NixOS vxwm starter

This repo packages [vxwm](https://codeberg.org/wh1tepearl/vxwm) and gives you two ways to boot it with `startx` on NixOS:

- a reusable module
- a single-file standalone host config

## What is included

- A pinned `vxwm` derivation in `packages/vxwm`
- A minimal compile-time config with:
- infinite tags left enabled
- `alacritty` as the terminal
- `dmenu` as the launcher
- optional upstream extras like zoom and external bars removed
- A NixOS module in `modules/vxwm.nix`
- A sample host config in `examples/configuration.nix`
- A standalone host config in `examples/standalone-vxwm.nix`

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

## Minimal standalone config

If you want one file instead of a custom module, use `examples/standalone-vxwm.nix`.

Copy it into your system config, place your generated `hardware-configuration.nix` next to it, then rebuild.

The only values you will usually change first are:

- `users.users.vxwwx`
- `networking.hostName`
- `time.timeZone`

The startup path stays the same:

```bash
sudo nixos-rebuild switch
startx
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
- `examples/standalone-vxwm.nix`: all-in-one startup config
