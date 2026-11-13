# Keybinds

Source of truth: `modules/desktop/niri/binds.nix` (Nix data). It is rendered to the
`binds { }` block of `/etc/niri/config.kdl` and, when `rice.shell.enable` is set, to
`/etc/rice/keybinds.json` for the shell's cheatsheet (`Super+/`). This file mirrors that
table by hand; change the Nix first.

`Super` is niri's `Mod` (it is `Alt` when niri runs nested inside another compositor).
Entries marked **shell** are only bound when `rice.shell.enable = true`; where a fallback
exists it is bound otherwise.

## Apps

| Keys | Action | Notes |
| --- | --- | --- |
| Super+Space | `rice launcher` | **shell** |
| Super+Ctrl+Space | `rice launcher --mode emoji` | **shell** |
| Super+Return | terminal (`rice.apps.terminal`, kitty) | |
| Super+E | file manager (`rice.apps.fileManager`, fm) | |
| Super+B | browser (`rice.apps.browser`, zen-twilight) | |

## Windows

| Keys | Action | Notes |
| --- | --- | --- |
| Super+Q | `rice app quit` | **shell**; fallback `close-window` |
| Super+W | `close-window` | |
| Super+H, Super+M | `rice scratch hide` | **shell** |
| Super+Shift+H | `rice scratch show` | **shell** |
| Super+Escape | `toggle-overview` | |
| Super+Tab, Super+\` (Shift reverses) | recent windows | niri built-in, not re-bound (Alt+Tab works too) |
| Super+LMB drag / Super+RMB drag | move / resize | niri built-in |

## Focus and move

| Keys | Action |
| --- | --- |
| Super+Left / Right | `focus-column-left` / `focus-column-right` |
| Super+Up / Down | `focus-window-up` / `focus-window-down` |
| Super+Shift+Left / Right | `move-column-left` / `move-column-right` |
| Super+Shift+Up / Down | `move-window-up` / `move-window-down` |

## Workspaces

| Keys | Action |
| --- | --- |
| Super+Ctrl+Up / Down | `focus-workspace-up` / `focus-workspace-down` |
| Super+Ctrl+Shift+Up / Down | `move-column-to-workspace-up` / `move-column-to-workspace-down` |
| Super+1 ... Super+9 | `focus-workspace N` |
| Super+Ctrl+1 ... Super+Ctrl+9 | `move-column-to-workspace N` |

## Layout

| Keys | Action |
| --- | --- |
| Super+R | `switch-preset-column-width` (1/3, 1/2, 2/3) |
| Super+F | `maximize-column` |
| Super+Ctrl+F | `fullscreen-window` |
| Super+BracketLeft / BracketRight | `consume-or-expel-window-left` / `consume-or-expel-window-right` |
| Super+C | `center-column` |
| Super+Minus / Super+Equal | `set-column-width "-10%"` / `"+10%"` |

## Screenshots

| Keys | Action |
| --- | --- |
| Super+Shift+3 | `screenshot-screen` |
| Super+Shift+4 | `screenshot` (region UI) |
| Super+Shift+5 | `screenshot-window` |

## Session and shell panels

| Keys | Action | Notes |
| --- | --- | --- |
| Super+Ctrl+Q | `rice lock` | **shell** |
| Super+Alt+Escape | `rice session` | **shell** |
| Super+N | `rice notifications` | **shell** |
| Super+Shift+V | `rice clipboard` | **shell** |
| Super+Comma | `rice quick-settings` | **shell** |
| Super+Slash | `rice cheatsheet` | **shell**; fallback `show-hotkey-overlay` |

## Media keys (also while locked)

| Keys | Action | Notes |
| --- | --- | --- |
| XF86AudioRaiseVolume / LowerVolume | `rice osd volume +5` / `-5` | **shell**; fallback `wpctl set-volume` |
| XF86AudioMute | `rice osd volume mute` | **shell**; fallback `wpctl set-mute` |
| XF86AudioMicMute | `rice osd mic-mute` | **shell**; fallback `wpctl set-mute` on the source |
| XF86MonBrightnessUp / Down | `rice osd brightness +5` / `-5` | **shell** |

## Planned (milestone 2, canvas)

Not emitted yet: the niri fork does not have these actions.

| Keys | Action |
| --- | --- |
| Super+Ctrl+C | toggle canvas mode |
| Super+Alt+arrows | pan the canvas |
| Super+0 | fit all windows |
| Super+P | pin window |
| Super+Home | go home |
| Super+wheel | zoom |
