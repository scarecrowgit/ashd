# Keybinds

Source of truth: `modules/desktop/niri/binds.nix` (Nix data). It is rendered to the
`binds { }` block of `/etc/niri/config.kdl` and, when `ashd.shell.enable` is set, to
`/etc/ashd/keybinds.json` for the shell's cheatsheet (`Super+/`). This file mirrors that
table; regenerate it from `/etc/ashd/keybinds.json` (`nix eval --raw
'.#nixosConfigurations.Ivant-main.config.environment.etc."ashd/keybinds.json".text'`) when
the Nix data changes. A Nix assertion fails the build if a key combination is bound twice
(modifier order and key-name case do not matter).

`Super` is niri's `Mod` (it is `Alt` when niri runs nested inside another compositor).
Entries marked **shell** are only bound when `ashd.shell.enable = true`; where a fallback
exists it is bound otherwise. The recent-windows switcher keys (Super+Tab, Super+grave)
are niri's switcher, generated into `recent-windows { binds { } }`; they replace niri's
defaults, which also took Alt+Tab, so Alt+Tab reaches the applications. While the
switcher is open (Super held), W, O and S narrow it to the workspace / output or cycle the
scope; every Super+Tab starts again with all windows (`scope="all"`; niri would otherwise
keep the last scope, and a quick Super+Tab on a workspace with one window did nothing).

Rows with `if-canvas { A; B; }` do `A` when the focused workspace is a canvas and `B` when
it is a strip (`B` missing: nothing). Super+G (or Super+Ctrl+C) switches the focused
workspace between the two; the theme decides the mode of new workspaces (a strip in both themes).
The cheatsheet always shows the **Canvas** group; a row that means something else on a strip names both.

The hidden scratchpad workspace (`ashd.scratchpad`, default name `scratch`) does not count
in workspace numbers: the fork's `focus-workspace N` and `move-column-to-workspace N` count
visible workspaces only, so Super+1..9 are plain `focus-workspace 1..9` on every monitor.
Workspaces are created by number (the fork's `create-workspaces-by-index`, set in
`modules/desktop/niri/layout.nix`): Super+5 with two workspaces creates workspaces 3, 4
and 5 and goes to 5, and Super+Ctrl+5 moves the column there. An empty workspace stays as
long as a higher-numbered one has windows or is focused, so the numbers never shift; only
the empty workspaces after the last used one are removed.

Fullscreen (the fork's `fullscreen-workspaces` and `edge-reveal`, `modules/desktop/niri/layout.nix`):
a fullscreen window lives on its own workspace right after the one it came from; it has no
number (Super+1..9 skip it) and Super+Ctrl+Up/Down reach it. New windows opened from it open
on that origin workspace. Over a fullscreen window, rest the pointer against the left edge
(rail, after 600 ms: a stop there on the way to an app's sidebar does nothing) or the bottom
edge (bar and dock, after 150 ms) to slide them in; they slide out when the pointer leaves
them. Not while a game holds the pointer, a button is held or a menu grab is open.

Pointer (built in, not in the table): Super+left-drag moves a window, Super+right-drag
resizes it, Super+middle-drag pans a canvas, Super+left-drag on the empty plane pans it,
a title-strip drag moves the window, a double click on a strip maximizes the column (strip)
or zooms to 100% / fits all windows (canvas). Touchpad and touchscreen gestures are in
[Gestures](#gestures) below.

## Apps

| Keys | Action | Notes |
| --- | --- | --- |
| Super+Space | `ashd launcher` | **shell** |
| Super+Ctrl+Space | `ashd launcher --mode emoji` | **shell** |
| Super+Return | terminal (`ashd.apps.terminal`, kitty) | |
| Super+E | file manager (`ashd.apps.fileManager`, ashd-fm) | |
| Super+B | browser (`ashd.apps.browser`, zen-twilight) | |
| Super+Alt+R | `meetrec toggle`: start / stop a meeting recording; on stop it is transcribed into `~/Meetings/<date>/transcript.md` | for a Zoom meeting the `meetrec-watch` user service asks with a notification (Записывать / Не записывать) and stops what it started when the meeting ends |

## Windows

| Keys | Action | Notes |
| --- | --- | --- |
| Super+Q | `ashd app quit` | **shell**; closes the focused window and any other windows of the same process (one browser with three windows: all three; four separate terminals: only the focused one); fallback `close-window` |
| Super+W | `close-window` | |
| Super+Shift+Q | `close-window` | niri carries it into the Super+Tab switcher on Q: Super+Q there closes the selected window |
| Super+Up | `focus-window-up` | |
| Super+Down | `focus-window-down` | |
| Super+Shift+Up | `move-window-up` | |
| Super+Shift+Down | `move-window-down` | |
| Super+F | `fullscreen-window` | the window gets a workspace of its own after the current one (no number); again: back to its place |
| Super+Escape | `ashd overview` | **shell**; opens and closes niri's overview with the shell's search field over it, see [Overview](#overview); fallback `toggle-overview` |
| Super+Shift+Escape | `ashd overview --map` | **shell**; the canvas map |
| Super+Ctrl+Escape | `ashd overview --find` | **shell**; the same as Super+Escape |
| Super+Tab | `next-window scope="all"` (recent windows) | tap: previous window; hold Super and tap Tab: walk the list |
| Super+Shift+Tab | `previous-window scope="all"` (recent windows) | |
| Super+grave | `next-window scope="all" filter="app-id"` (recent windows) | windows of the focused app |
| Super+Shift+grave | `previous-window scope="all" filter="app-id"` (recent windows) | |

## Overview

Inside the open overview; built into the shell (`ashd/crates/panels/overview/src/keys.rs`) and the
niri fork, not binds. Four fingers up and down open and close it too, and in the open overview
three do the same on the touchpad ([Gestures](#gestures)).

So does the pointer in the top left corner of the screen, over a fullscreen window as well. The corner does
nothing while a popup of the shell is open, a screen capture included, and a click in it leaves the open
overview alone. What it did, or why it did nothing, is in the log:
`journalctl --user -u niri -b | grep "hot corner"`.

| Keys | Action |
| --- | --- |
| Left, Right, Up, Down | choose a window, with a search and without; the chosen one is lit, and every key below is about it |
| Shift+Left, Shift+Right | move the column |
| Shift+Up, Shift+Down | move the window to the workspace above, below |
| Ctrl+Left, Ctrl+Right | move the window to the monitor on that side |
| 1 ... 9 | go to workspace N (only while the search is empty) |
| Shift+1 ... Shift+9 | move the window to workspace N (only while the search is empty, and not in its first moment, see below) |
| Delete | close the window |
| x | the same, only while the search is empty and only the Latin letter, and not in its first moment |
| other characters, Backspace | search by title, app or workspace name: the first match is chosen, windows that do not match dim |
| Enter | go to the chosen window; nothing when the search has no match |
| Escape | clear the search; without one close the overview |
| Tab | the canvas map |

For the first 300 ms after the search field got the keyboard (when the overview opens or the field
moves to another monitor), and after Backspace or Escape emptied the search, x and Shift+digit are
typed into the search: a word typed at once never closes or moves a window. Delete closes at any time.

While there is a search, Shift and Ctrl with an arrow do nothing: no window moves. A canvas shows only
its current view, so a match on it can be out of sight; Enter flies to it.

| Pointer, touchscreen | Action |
| --- | --- |
| click or tap on a window | go to it |
| click or tap on an empty part of a workspace | go to it and close the overview |
| left-drag a window; on the touchscreen long press, then drag | move it to another place, workspace or monitor; between two workspaces it gets a new one |
| right-drag | scrolls the strip |
| wheel, Shift+wheel | the workspace above or below, the column to the left or right |
| touchpad two-finger scroll, touchscreen one-finger drag | vertical: switches workspaces; horizontal: scrolls the strip |

## Columns

| Keys | Action | Notes |
| --- | --- | --- |
| Super+Left | `focus-column-left` | |
| Super+Right | `focus-column-right` | |
| Super+Shift+Left | `move-column-left` | |
| Super+Shift+Right | `move-column-right` | |
| Super+R | `switch-preset-column-width` | |
| Super+Ctrl+F | `maximize-column` | |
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
| Super+1 ... Super+9 | `focus-workspace N` | N counts visible workspaces only (the hidden scratchpad is skipped); creates workspace N if needed |
| Super+Ctrl+1 ... Super+Ctrl+9 | `move-column-to-workspace N` | same numbering; creates workspace N if needed |

## Canvas

| Keys | Action | Notes |
| --- | --- | --- |
| Super+G | `toggle-workspace-mode` | strip / canvas |
| Super+Ctrl+C | `toggle-workspace-mode` | same |
| Super+Alt+Left | `if-canvas { canvas-pan-left; }` | |
| Super+Alt+Right | `if-canvas { canvas-pan-right; }` | |
| Super+Alt+Up | `if-canvas { canvas-pan-up; }` | |
| Super+Alt+Down | `if-canvas { canvas-pan-down; }` | pans by `pan-step` (120 px); does nothing in the strip |
| Super+Equal | `if-canvas { canvas-zoom-in; set-column-width "+10%"; }` | zoom steps 0.4 0.55 0.75 1.0; holding the key keeps zooming |
| Super+Minus | `if-canvas { canvas-zoom-out; set-column-width "-10%"; }` | |
| Super+0 | `if-canvas { canvas-fit; center-column; }` | |
| Super+Ctrl+0 | `canvas-set-zoom 1.0` | |
| Super+Home | `canvas-home` | |
| Super+P | `toggle-window-pinned` | |
| Super+Alt+1 ... Super+Alt+5 | `ashd canvas-view N` | **shell**; fly to saved view N of the focused canvas |
| Super+Alt+Shift+1 ... Super+Alt+Shift+5 | `ashd canvas-view N --save` | **shell**; save the current view as N (`~/.local/state/ashd/canvas-views.json`) |
| Super+WheelScrollUp | `if-canvas { canvas-zoom-in at-cursor=true; focus-workspace-up; }` | over a canvas: continuous zoom at the pointer, x1.2 per notch, no cooldown (built in); strip: 150 ms cooldown |
| Super+WheelScrollDown | `if-canvas { canvas-zoom-out at-cursor=true; focus-workspace-down; }` | same; Super+two-finger scroll on a touchpad zooms too |

## Scratchpad

| Keys | Action | Notes |
| --- | --- | --- |
| Super+H, Super+M | `ashd scratch hide` | **shell** |
| Super+Shift+H | `ashd scratch show` | **shell** |
| Super+S | `ashd scratch toggle` | **shell** |

Drag and drop (pointer, with the panel open):

| Drag | Result |
| --- | --- |
| a window (Super+left-drag, title strip) released over the panel | hidden to the scratchpad (fork layer rule `hide-dropped-windows`, `modules/desktop/niri/rules.nix`) |
| a hidden window's card out of the panel, released outside | the window comes back (like a click) |
| files from any app (file manager, browser) onto the panel | kept on the **Shelf** by reference (`$ASHD_STATE_DIR/scratch-shelf.json`, at most 24) |
| a Shelf file or an image (screenshot, copied image) out of the panel | a real file drag (`text/uri-list`): drop it into a chat, a browser, a file manager |

## Shell

| Keys | Action | Notes |
| --- | --- | --- |
| Super+N | `ashd notifications` | **shell** |
| Super+Shift+V | `ashd clipboard` | **shell** |
| Super+Comma | `ashd quick-settings` | **shell** |
| Super+Shift+C | `ashd calendar` | **shell** |
| Super+Shift+M | `ashd media` | **shell** |
| Super+Shift+T | `ashd theme pick` | **shell** |
| Super+Slash | `ashd cheatsheet` | **shell**; fallback `show-hotkey-overlay` |

## Media

| Keys | Action | Notes |
| --- | --- | --- |
| XF86AudioRaiseVolume | `ashd osd volume +5` | **shell**; fallback `wpctl set-volume` |
| XF86AudioLowerVolume | `ashd osd volume -5` | **shell**; fallback `wpctl set-volume` |
| XF86AudioMute | `ashd osd volume mute` | **shell**; fallback `wpctl set-mute` |
| XF86AudioMicMute | `ashd osd mic-mute` | **shell**; fallback `wpctl set-mute` |
| XF86MonBrightnessUp | `ashd osd brightness +5` | **shell** |
| XF86MonBrightnessDown | `ashd osd brightness -5` | **shell** |
| XF86AudioPlay | `ashd media play-pause` | **shell** |
| XF86AudioNext | `ashd media next` | **shell** |
| XF86AudioPrev | `ashd media previous` | **shell** |
| XF86AudioStop | `ashd media stop` | **shell** |

## Screenshots

| Keys | Action | Notes |
| --- | --- | --- |
| Super+Shift+3 | `ashd screenshot --output` | **shell**; fallback `screenshot-screen` |
| Super+Shift+4 | `ashd screenshot --region` | **shell**; fallback `screenshot` |
| Super+Shift+5, Print | `ashd screenshot` | **shell**; fallback `screenshot-window` |
| Super+Shift+7 | `ashd screenshot --window` | **shell** |
| Super+Shift+6 | `ashd record toggle` | **shell** |

## Session

| Keys | Action | Notes |
| --- | --- | --- |
| Super+Ctrl+Q | `ashd lock` | **shell** |
| Super+Alt+Escape | `ashd session` | **shell** |
| Ctrl+Space | `switch-layout "next"` | `ashd.input.layoutSwitchKey`; also in the greeter and on the lock screen. The lock screen switches to English by itself (and back on unlock), `sudo` in zsh before it asks for the password |

## Gestures

Built into the niri fork (`ASHD-FORK.md`, "Touchpad and touchscreen gestures"); none of them is a
bind. "Plane" is the empty place of a canvas: no window and no panel under the fingers or the
pointer. Super is decided when the gesture starts. In the open overview the touchscreen has, of the
fork's gestures, only the vertical four-finger swipe; its other gestures there are in
[Overview](#overview), and the shell's panels take touch as usual.

| Gesture | Canvas, over the plane | Canvas, over a window | Strip workspace |
| --- | --- | --- | --- |
| Touchpad two-finger scroll | pans the canvas | to the app | to the app |
| Touchpad pinch | zooms the canvas at the pointer | to the app | to the app |
| Touchpad Super+pinch | zooms the canvas at the pointer | resizes that window, both sides together (the touchpad reports only a scale) | resizes the window under the pointer, else the focused one, both sides together |
| Touchpad three-finger swipe | pans the canvas | pans the canvas | horizontal: scrolls the strip; vertical: switches workspaces |
| Touchpad Super+three-finger swipe | resizes the window under the pointer, else the focused one, one side at a time (right: wider, down: taller) | same | same |
| Touchpad four-finger swipe up / down | opens / closes the overview, which follows the fingers: taken back, it ends where it began | same | same |
| Touchpad four-finger swipe left / right | next / previous workspace (with natural scrolling, as on the laptop) | same | same |
| Touchscreen one-finger drag | pans the canvas (not from within 100 px of a screen edge) | to the app | to the app |
| Touchscreen two fingers | pan and pinch zoom | to the app | to the app |
| Touchscreen Super+two fingers on a window, moving together | pan | drags the edge or corner nearest to where the fingers landed, like Super+right-button drag | same |
| Touchscreen Super+two-finger pinch (fingers spreading or closing) | pan and pinch zoom | resizes the window: the width follows the fingers' horizontal distance, the height their vertical distance; a clearly sideways or vertical start locks to that side | same |
| Touchscreen tap or drag on the shell (bar, rail, dock, canvas map, quick settings) and other apps without touch support | acts as the mouse: press, drag, release; in the open overview only on the shell's own panels, the search field and its matches included | same | same |
| Touchscreen three-finger drag | pans the canvas; spreading the fingers zooms | same | horizontal: scrolls the strip; vertical: switches workspaces |
| Touchscreen four-finger swipe up / down | opens / closes the overview, like on the touchpad | same | same |
| Touchscreen four-finger swipe left / right | next / previous workspace | same | same |
| Touchscreen one-finger swipe from an edge | shell panels (lisgd, the laptop only): left overview, bottom launcher, right notifications, top quick settings | same | same |
