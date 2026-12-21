# Overview on top of niri's own: design

Approved by the user on 2026-12-22 (variant 2 of the two below).

## Why

The overview has to make many windows easy to handle: see them, find one, spread them over
workspaces and monitors. The board of 2026-12-11 does not: its tiles are pictures retaken every
2 s, windows cannot be dragged, nothing animates, and the four-finger swipe is a one-shot trigger.
On the laptop the swipe stopped opening it at all, because the gesture work in the niri fork was
never committed: a rebuild took the pinned niri without it and dropped the binds.

## Goals

- **Opening follows the fingers**: four fingers up shrinks the desktop with the hand, and it can be
  taken back half way; four fingers down closes it the same way. Touchpad and touchscreen.
- **Drag and drop** with the mouse or a finger: to another workspace, another monitor, or a gap
  between workspaces (a new workspace). The place is highlighted and the neighbours move apart.
- **Many windows**: the zoom adapts so that more workspaces and long strips fit.
- **Labels**: every workspace shows its number, name and window count.
- **Search**: typing dims everything that does not match; Enter goes to the match.
- **Keys**: arrows select, Shift+arrows and Shift+1–9 move the window, 1–9 go to a workspace,
  Ctrl+←→ send it to the monitor on that side, `x` or Delete closes, Tab opens the canvas map.
- Look: Lumen values from the user's mockup, through theme tokens (all themes keep working).

## Non-goals

- The mockup's layout (rows, right-hand panel): the old board already was that layout.
- Changes to the canvas map, the edge hints, saved views.
- Showing all monitors on one screen: every monitor shows its own workspaces.

## Approaches

1. **Improve the board** in the shell: all monitors on one screen, but windows stay pictures and
   the opening cannot be the real desktop shrinking.
2. **niri's own overview as the base, the shell on top** — picked. Live windows, springs and
   dragging between workspaces and monitors exist already. Costs work in the niri fork.

## Parts

**niri fork** (branch from `ashd`, after the gesture work is committed there)

- A four-finger vertical swipe without a bind drives `overview_gesture_begin/update/end`. A
  configured bind still wins and stays one-shot.
- Zoom per monitor, chosen when the overview opens from the number of workspaces and the widest
  strip, between a floor and `overview.zoom`; it changes with an animation, never by a jump.
- While a window is dragged, workspaces part at the gap where a new one would appear, and columns
  part at the insert position.
- Workspace labels drawn by niri, so that they move with the workspaces frame by frame.
- An IPC action that sets the highlighted windows; the others dim with an animation. Closing the
  overview clears it.

**Shell** (`ashd-panel-overview`)

- A small search surface at the top centre with the keyboard, shown when niri reports the overview
  open. It covers only itself, so dragging reaches niri. It sends the matches and turns keys into
  niri actions.
- `ashd overview` toggles niri's overview, `--find` too, `--map` opens the canvas map as before.
- The board page, its aside and its thumbnails go away.

**Config**

- The four-finger binds and `ashd.input.swipeGestureBinds` go away: the swipe is niri's own, so a
  missing bind cannot break it again.

## Calls made here, not by the user

- Selection is niri's active window, so the ring and the keyboard agree with the desktop.
- `o` and `m` are no longer command keys: on the old board typing "obsidian" sent the window to
  the other monitor. Only `x` still is one, and only while the search is empty.
- Esc clears a search first, then closes.
- Without the shell niri's overview works alone, with its built-in keys.

## Checks

Tests in the fork (gesture progress and take-back, zoom choice, parting, highlight), `cargo test`
and the nested session for the shell, both hosts evaluated. All builds on the desktop. The real
gesture on the laptop's hardware needs the user. Merging and activating only when the user asks.
