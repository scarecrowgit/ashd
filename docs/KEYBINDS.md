# Keybinds

Source of truth: `modules/desktop/niri/binds.nix` (Nix data). It is rendered to the
`binds { }` block of `/etc/niri/config.kdl` and, when `rice.shell.enable` is set, to
`/etc/rice/keybinds.json` for the shell's cheatsheet (`Super+/`). This file mirrors that
table; regenerate it from `/etc/rice/keybinds.json` (`nix eval --raw
'.#nixosConfigurations.Ivant-main.config.environment.etc."rice/keybinds.json".text'`) when
the Nix data changes. A Nix assertion fails the build if a key combination is bound twice
(modifier order and key-name case do not matter).

`Super` is niri's `Mod` (it is `Alt` when niri runs nested inside another compositor).
Entries marked **shell** are only bound when `rice.shell.enable = true`; where a fallback
exists it is bound otherwise. niri's own recent-windows switcher (`Alt+Tab`, `Super+Tab`,
with `Shift` reversed and `grave` for the same app) is built in and not listed.

Rows with `if-canvas { A; B; }` do `A` when the focused workspace is a canvas and `B` when
it is a strip (`B` missing: nothing). Super+Ctrl+C switches the focused workspace between
the two; the theme decides the mode of new workspaces (Ink and Moss start as canvas).
The cheatsheet shows the **Canvas** group only while the focused workspace is a canvas.

The hidden scratchpad workspace (`rice.scratchpad`, default name `scratch`) does not count
in workspace numbers: the fork's `focus-workspace N` and `move-column-to-workspace N` count
visible workspaces only, so Super+1..9 are plain `focus-workspace 1..9` on every monitor.

Pointer (built in, not in the table): Super+left-drag moves a window, Super+right-drag
resizes it, Super+middle-drag pans a canvas, Super+left-drag on the empty plane pans it,
a title-strip drag moves the window, a double click on a strip maximizes the column (strip)
or zooms to 100% / fits all windows (canvas), a touchpad three-finger swipe pans the canvas,
and a pinch zooms it.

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
| Super+Up | `focus-window-up` | |
| Super+Down | `focus-window-down` | |
| Super+Shift+Up | `move-window-up` | |
| Super+Shift+Down | `move-window-down` | |
| Super+Ctrl+F | `fullscreen-window` | |
| Super+Escape | `toggle-overview` | |

## Columns

| Keys | Action | Notes |
| --- | --- | --- |
| Super+Left | `focus-column-left` | |
| Super+Right | `focus-column-right` | |
| Super+Shift+Left | `move-column-left` | |
| Super+Shift+Right | `move-column-right` | |
| Super+R | `switch-preset-column-width` | |
| Super+F | `maximize-column` | |
| Super+BracketLeft | `consume-or-expel-window-left` | |
| Super+BracketRight | `consume-or-expel-window-right` | |
| Super+C | `center-column` | |
| Super+Shift+WheelScrollUp | `if-canvas { canvas-pan-left; focus-column-left; }` | 150 ms cooldown |
| Super+Shift+WheelScrollDown | `if-canvas { canvas-pan-right; focus-column-right; }` | 150 ms cooldown |

## Workspaces

| Keys | Action | Notes |
| --- | --- | --- |
| Super+Ctrl+Up | `focus-workspace-up` | |
| Super+Ctrl+Down | `focus-workspace-down` | |
| Super+Ctrl+Shift+Up | `move-column-to-workspace-up` | |
| Super+Ctrl+Shift+Down | `move-column-to-workspace-down` | |
| Super+1 ... Super+9 | `focus-workspace N` | N counts visible workspaces only (the hidden scratchpad is skipped) |
| Super+Ctrl+1 ... Super+Ctrl+9 | `move-column-to-workspace N` | same numbering |

## Canvas

| Keys | Action | Notes |
| --- | --- | --- |
| Super+Ctrl+C | `toggle-workspace-mode` | |
| Super+Alt+Left | `if-canvas { canvas-pan-left; }` | |
| Super+Alt+Right | `if-canvas { canvas-pan-right; }` | |
| Super+Alt+Up | `if-canvas { canvas-pan-up; }` | |
| Super+Alt+Down | `if-canvas { canvas-pan-down; }` | pans by `pan-step` (120 px); does nothing in the strip |
| Super+Equal | `if-canvas { canvas-zoom-in; set-column-width "+10%"; }` | |
| Super+Minus | `if-canvas { canvas-zoom-out; set-column-width "-10%"; }` | |
| Super+0 | `if-canvas { canvas-fit; center-column; }` | |
| Super+Ctrl+0 | `canvas-set-zoom 1.0` | |
| Super+Home | `canvas-home` | |
| Super+P | `toggle-window-pinned` | |
| Super+WheelScrollUp | `if-canvas { canvas-zoom-in at-cursor=true; focus-workspace-up; }` | 150 ms cooldown |
| Super+WheelScrollDown | `if-canvas { canvas-zoom-out at-cursor=true; focus-workspace-down; }` | 150 ms cooldown |

## Scratchpad

| Keys | Action | Notes |
| --- | --- | --- |
| Super+H, Super+M | `rice scratch hide` | **shell** |
| Super+Shift+H | `rice scratch show` | **shell** |
| Super+S | `rice scratch toggle` | **shell** |

## Shell

| Keys | Action | Notes |
| --- | --- | --- |
| Super+N | `rice notifications` | **shell** |
| Super+Shift+V | `rice clipboard` | **shell** |
| Super+Comma | `rice quick-settings` | **shell** |
| Super+Shift+C | `rice calendar` | **shell** |
| Super+Shift+M | `rice media` | **shell** |
| Super+Shift+T | `rice theme pick` | **shell** |
| Super+Slash | `rice cheatsheet` | **shell**; fallback `show-hotkey-overlay` |

## Media

| Keys | Action | Notes |
| --- | --- | --- |
| XF86AudioRaiseVolume | `rice osd volume +5` | **shell**; fallback `wpctl set-volume` |
| XF86AudioLowerVolume | `rice osd volume -5` | **shell**; fallback `wpctl set-volume` |
| XF86AudioMute | `rice osd volume mute` | **shell**; fallback `wpctl set-mute` |
| XF86AudioMicMute | `rice osd mic-mute` | **shell**; fallback `wpctl set-mute` |
| XF86MonBrightnessUp | `rice osd brightness +5` | **shell** |
| XF86MonBrightnessDown | `rice osd brightness -5` | **shell** |
| XF86AudioPlay | `rice media play-pause` | **shell** |
| XF86AudioNext | `rice media next` | **shell** |
| XF86AudioPrev | `rice media previous` | **shell** |
| XF86AudioStop | `rice media stop` | **shell** |

## Screenshots

| Keys | Action | Notes |
| --- | --- | --- |
| Super+Shift+3 | `rice screenshot --output` | **shell**; fallback `screenshot-screen` |
| Super+Shift+4 | `rice screenshot --region` | **shell**; fallback `screenshot` |
| Super+Shift+5, Print | `rice screenshot` | **shell**; fallback `screenshot-window` |
| Super+Shift+7 | `rice screenshot --window` | **shell** |
| Super+Shift+6 | `rice record toggle` | **shell** |

## Session

| Keys | Action | Notes |
| --- | --- | --- |
| Super+Ctrl+Q | `rice lock` | **shell** |
| Super+Alt+Escape | `rice session` | **shell** |
