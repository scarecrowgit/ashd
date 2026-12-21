# Overview on top of niri's own Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the shell's picture board with niri's live overview: it follows the fingers, takes drag and drop, fits many windows, and is searched and driven from a small shell surface.

**Architecture:** The niri fork gets the gesture, zoom, parting, labels and a highlight action, in a new `src/layout/overview_ext.rs` with short `// ashd` hooks elsewhere. The shell's `OverviewPanel` becomes a search surface that opens when niri reports its overview open and turns keys into niri actions; its canvas map page stays.

**Tech Stack:** Rust (niri/smithay, GPUI), KDL, Nix.

**Spec:** `docs/superpowers/specs/2026-12-22-overview-native-design.md`

## Global Constraints

- Two trees: niri = `~/worktrees/overview-native/niri` (branch `overview-native`, from `ashd`), shell and config = `~/worktrees/overview-native/nix-new` (branch `common/overview-native`). Never edit `~/nix-new` or `~/projects/niri`.
- Every build and test runs on the desktop: `rsync` to `~/builds/niri-overview-native/src` and `~/builds/nix-new-overview-native`, with `CARGO_TARGET_DIR` inside that build directory. Nothing compiles on the laptop.
- No push to `ashd` or `master`, no `rebuild`, no `nixos-rebuild` without the user's word.
- Fork code is marked `// ashd`; every behaviour change is described in `ASHD-FORK.md`.
- Shell colours, fonts and radii come from `theme(cx)`, durations from `ashd_tokens::motion`. All five themes must work.
- Nothing with a window runs on the live desktop: nested session only.
- Test commands: niri `cargo test -p niri <filter>`; shell `cargo test -p <crate>`; both warning-free under clippy.

## Review Focus

1. The swipe is taken back half way: the overview closes, no search surface stays, the keyboard is back in the window (Tasks 1, 7).
2. The shell dies or restarts while a search dims windows: nothing stays dimmed once the overview closes (Task 5).
3. A window closes while it is dragged or highlighted: no panic, workspaces and columns close up again (Tasks 3, 5).
4. The Russian layout is active: arrows, digits, Enter, Esc, Tab, Delete work, and Cyrillic letters search (Task 7).
5. A monitor is unplugged with the overview open: the other one keeps its zoom, labels and search surface (Tasks 2, 7).

---

### Task 1: The four-finger swipe drives the overview

**Files:**
- Modify (niri): `src/input/gesture_ext.rs`, `src/input/mod.rs`, `ASHD-FORK.md`
- Test: `src/tests/ashd_gestures.rs`

**Interfaces:**
- Produces: `State::swipe_trigger_has_bind(&mut self, trigger: Trigger) -> bool`; `TouchMode::Overview`.

- [ ] **Step 1: Write failing tests** (use the file's `set_up`, `touchpad_swipe` and touch helpers)
  - `four_finger_swipe_follows_the_fingers`: begin, then part of an upward swipe without ending it; `overview_progress` of the monitor is strictly between 0 and 1 and grows with the next update.
  - `four_finger_swipe_taken_back_closes`: up, then the same distance down, then end; `!layout.is_overview_open()` after the animation.
  - `four_finger_swipe_down_closes_gradually`: overview open, partial downward swipe; progress strictly between 0 and 1.
  - `touch_four_finger_swipe_follows_the_fingers`: the same as the first through `on_touch_*`.
- [ ] **Step 2: Run** `cargo test -p niri four_finger_swipe`. Expected: the new tests fail (progress jumps to an animation).
- [ ] **Step 3: Implement.** `SwipeUp`/`SwipeDown` with a bind keep `fire_swipe_trigger`. Without one the touchpad calls `layout.overview_gesture_begin()` and does not set `gesture_swipe_swallow` (the update and end calls in `input/mod.rs` already feed the gesture; the sign must make up = open regardless of natural scrolling). The touchscreen enters `TouchMode::Overview`, feeding `overview_gesture_update` with the centroid's upward movement and calling `overview_gesture_end` when the gesture finishes. The movement up to the decision is applied, as for the other gestures.
- [ ] **Step 4: Run** `cargo test -p niri gesture`. Expected: PASS, including the older bind tests.
- [ ] **Step 5: Commit** `overview: the four-finger swipe follows the fingers`.

### Task 2: Zoom that fits the workspaces

**Files:**
- Create (niri): `src/layout/overview_ext.rs`
- Modify: `src/layout/mod.rs`, `src/layout/monitor.rs`, `ASHD-FORK.md`
- Test: in `overview_ext.rs`, `src/layout/tests.rs`

**Interfaces:**
- Produces: `pub fn fitted_zoom(workspaces: usize, widest: f64, max: f64) -> f64`; `pub const ZOOM_FLOOR: f64 = 0.3`; `Monitor::refresh_overview_zoom(&mut self)`; `compute_overview_zoom(target_zoom: f64, progress: Option<f64>) -> f64`.

- [ ] **Step 1: Write failing tests**

```rust
#[test]
fn zoom_fits_workspaces_and_strips() {
    let z = |n, w| (fitted_zoom(n, w, 0.5) * 1000.).round() / 1000.;
    assert_eq!(z(1, 1.), 0.455); // two rows are always in sight
    assert_eq!(z(2, 1.), 0.455);
    assert_eq!(z(3, 1.), 0.303);
    assert_eq!(z(9, 1.), 0.303); // more scroll, they do not shrink further
    assert_eq!(z(2, 2.5), 0.4);  // a strip 2.5 screens wide
    assert_eq!(z(2, 9.), 0.3);   // the floor
    assert_eq!(fitted_zoom(2, 1., 0.2), 0.2); // a smaller configured zoom wins
}
```

  And in `tests.rs`: `overview_zoom_changes_without_a_jump` (open, add a third workspace's window, the zoom right after equals the zoom before and reaches the new target when animations finish) and `overview_zoom_is_per_monitor` (two outputs with 1 and 5 workspaces have different zooms; removing one leaves the other's unchanged).
- [ ] **Step 2: Run** `cargo test -p niri overview_zoom zoom_fits`. Expected: does not compile (`fitted_zoom` missing).
- [ ] **Step 3: Implement.** `fitted_zoom` = min(1 / (1.1 · clamp(n, 2, 3)), 1 / widest), clamped to `[min(ZOOM_FLOOR, max), max]`. `workspaces` counts visible ones including the empty last one; `widest` is the widest strip divided by the view width, at least 1, and a canvas counts as 1. Each monitor holds its target with an animation (`overview_open_close` config); the target is set when the overview starts opening and refreshed when workspaces or columns change, but not while a window is dragged. Every caller of `compute_overview_zoom` takes the monitor's target.
- [ ] **Step 4: Run** `cargo test -p niri layout`. Expected: PASS, including the randomised layout tests.
- [ ] **Step 5: Commit** `overview: the zoom fits the workspaces and strips`.

### Task 3: Neighbours part around the drop place

**Files:**
- Modify (niri): `src/layout/overview_ext.rs`, `src/layout/monitor.rs`, `src/layout/scrolling.rs`, `ASHD-FORK.md`
- Test: `src/layout/tests.rs`

**Interfaces:**
- Consumes: `Monitor::insert_hint` (`InsertWorkspace`, `InsertPosition`).
- Produces: `pub struct Parting { index: usize, amount: Animation }`; `WS_PART: f64 = 0.2` (share of a workspace's height); `COLUMN_PART: f64 = 150.` (workspace px on each side).

- [ ] **Step 1: Write failing tests**
  - `workspaces_part_at_the_gap`: drag a window over the gap between workspaces 1 and 2; once animations finish they are `WS_PART` × zoomed height further apart than before, and `insert_position` at the same point still returns the same `NewAt`.
  - `columns_part_at_the_insert_position`: over the gap between columns 0 and 1, column 0 renders 150 px further left and column 1 150 px further right; `scrolling_insert_position` at the same point is unchanged.
  - `parting_closes_when_the_drag_ends`: after the drop, and separately after the dragged window is closed, all offsets return to 0.
- [ ] **Step 2: Run** `cargo test -p niri part`. Expected: FAIL (nothing moves).
- [ ] **Step 3: Implement.** Workspaces: half the amount up for those above the gap, half down for those below, in `workspaces_render_geo`; hit tests use the parted geometry (the gap only grows around the pointer, so the answer is stable). Columns: render offset only, hit tests keep the real positions. Only while the overview is open. Animations use the `window_movement` config; both count in `are_animations_ongoing`.
- [ ] **Step 4: Run** `cargo test -p niri layout`. Expected: PASS.
- [ ] **Step 5: Commit** `overview: workspaces and columns part around the drop place`.

### Task 4: Workspace labels

**Files:**
- Modify (niri): `src/layout/overview_ext.rs`, `src/layout/monitor.rs`, `src/niri.rs`, `niri-config/src/misc.rs`, `ASHD-FORK.md`
- Test: `overview_ext.rs`, `niri-config/src/lib.rs`

**Interfaces:**
- Consumes: `title_bar::{LabelStyle, label_element}` and its cache.
- Produces: `pub fn label_text(number: Option<usize>, name: Option<&str>, windows: usize) -> String`; config `overview { workspace-label { off; font "..."; active-color "..."; inactive-color "..."; } }`, off by default.

- [ ] **Step 1: Write failing tests**

```rust
#[test]
fn label_texts() {
    assert_eq!(label_text(Some(2), Some("code"), 4), "02  code  ·  4");
    assert_eq!(label_text(Some(5), None, 1), "05  ·  1");
    assert_eq!(label_text(Some(6), None, 0), "06  ·  empty");
    assert_eq!(label_text(None, None, 1), "fullscreen");
}
```

  And a config test that parses the block above and one that checks labels are off without it.
- [ ] **Step 2: Run** `cargo test -p niri label_texts`. Expected: does not compile.
- [ ] **Step 3: Implement.** The label sits in the gap above its workspace, aligned with its left edge, 13 logical px whatever the zoom, active colour on the active workspace, alpha = overview progress, hidden at the gap a drag is over. The number is the visual one (hidden workspaces do not count).
- [ ] **Step 4: Run** `cargo test -p niri -p niri-config label`. Expected: PASS.
- [ ] **Step 5: Commit** `overview: workspace labels`.

### Task 5: Highlighting windows over IPC

**Files:**
- Modify (niri): `niri-ipc/src/lib.rs`, `niri-config/src/binds.rs`, `src/input/canvas_actions.rs`, `src/input/mod.rs`, `src/layout/overview_ext.rs`, `src/layout/tile.rs`, `ASHD-FORK.md`
- Test: `src/layout/tests.rs`

**Interfaces:**
- Produces: `niri_ipc::Action::SetOverviewHighlight { ids: Option<Vec<u64>> }` (`None` clears, `Some(vec![])` dims everything); `Layout::set_overview_highlight(&mut self, ids: Option<HashSet<W::Id>>)`; `DIMMED_ALPHA: f32 = 0.25`.

- [ ] **Step 1: Write failing tests**
  - `highlight_dims_the_others`: two windows, highlight one; after animations its alpha is 1 and the other's 0.25; `None` brings both to 1.
  - `closing_the_overview_clears_the_highlight`: also when it closes by a taken-back swipe.
  - `highlight_survives_a_closed_window`: a highlighted window closes and an unknown id is sent; no panic, `verify_invariants` passes.
  - `highlight_outside_the_overview_does_nothing`.
- [ ] **Step 2: Run** `cargo test -p niri highlight`. Expected: does not compile.
- [ ] **Step 3: Implement.** The alpha animates with the `overview_open_close` config. The config action is `#[knuffel(skip)]`: IPC only.
- [ ] **Step 4: Run** the whole suite, `cargo test -p niri -p niri-config -p niri-ipc`. Expected: PASS.
- [ ] **Step 5: Commit** `overview: set-overview-highlight dims the other windows`.

### Task 6: A modal that takes clicks only on itself

**Files:**
- Modify (shell): `ashd/crates/ashd-shell-core/src/{panel,overlay}.rs`, every `ModalStyle { scrim }` literal, `ashd/ARCHITECTURE.md`, `ashd/vendor/niri-ipc/src` (byte copy of the fork's)
- Test: `overlay.rs`

**Interfaces:**
- Produces: `ModalStyle { scrim: bool, input: ModalInput }`; `pub enum ModalInput { #[default] Full, Hits }`. With `Hits` the input region is the panel's `hit_area`s and an outside click does not dismiss.

- [ ] **Step 1: Write the failing test** `modal_region`: a pure `fn modal_region(input: ModalInput, closing: bool, hits: &[Bounds<Pixels>]) -> Option<Vec<Bounds<Pixels>>>` returns `None` for open `Full`, the hits for open `Hits`, and `Some(vec![])` whenever closing.
- [ ] **Step 2: Run** `cargo test -p ashd-shell-core modal_region`. Expected: does not compile.
- [ ] **Step 3: Implement** and use it in `render_modal`, collecting hits as `render_passive` does.
- [ ] **Step 4: Run** `cargo test -p ashd-shell-core && cargo clippy --workspace --all-targets -- -D warnings`. Expected: PASS.
- [ ] **Step 5: Commit** `shell-core: a modal can take input only on its own areas`.

### Task 7: The search surface

**Files:**
- Create (shell): `ashd/crates/panels/overview/src/keys.rs`, `src/search.rs`
- Modify: `src/{lib,view,map,model,geom}.rs`, `ashd/ARCHITECTURE.md`, `ashd/xtask/src/smoke.rs`
- Delete: `src/thumb.rs` and the board parts of `view.rs` / `model.rs` that neither the map nor the hints use (the map's tiles keep their `window_shots` pictures, with the app glyph until one arrives)

**Interfaces:**
- Consumes: `SetOverviewHighlight` (Task 5), `ModalInput::Hits` (Task 6), `NiriState::overview_open`.
- Produces: `pub enum Cmd { Niri(Vec<Action>), Search(char), Backspace, Submit, Back, Map, None }`; `pub fn command(key: &str, key_char: Option<&str>, m: Modifiers, query_empty: bool) -> Cmd`.

- [ ] **Step 1: Write failing tests** for `command`, comparing the action names:

| Key | Result |
|---|---|
| ← → ↑ ↓ | `FocusColumnLeft`, `FocusColumnRight`, `FocusWindowOrWorkspaceUp`, `FocusWindowOrWorkspaceDown` |
| Shift+← → | `MoveColumnLeft`, `MoveColumnRight` |
| Shift+↑ ↓ | `MoveWindowToWorkspaceUp`, `MoveWindowToWorkspaceDown` |
| Ctrl+← → | `MoveWindowToMonitorLeft`, `MoveWindowToMonitorRight` |
| 3, Shift+3 (also as `#`) | `FocusWorkspace` index 3, `MoveWindowToWorkspace` index 3 |
| Delete; `x` with an empty query | `CloseWindow` |
| `x` with a query; `o`; `m`; `ч`; `о` | `Search` of that character |
| a digit with a query | `Search` |
| Enter, Esc, Tab, Backspace | `Submit`, `Back`, `Map`, `Backspace` |

  And for `search::matches(model, query) -> Vec<u64>`: by title, app and workspace name, case-insensitive in Latin and Cyrillic, the focused workspace's windows first.
- [ ] **Step 2: Run** `cargo test -p ashd-panel-overview`. Expected: does not compile.
- [ ] **Step 3: Implement.**
  - The panel opens on the focused display when `overview_open` turns true and closes when it turns false. A gesture taken back does both, so opening is idempotent and closing never sends `CloseOverview` again.
  - Look: 420 × 34 field, top centre, 20 px from the edge, result count on the right, up to six results under it while searching (glyph, title, workspace label); `t.surface`, `t.line`, mono and sans from the theme. It fades with the host's motion.
  - Every query change sends `SetOverviewHighlight` with the matches, `None` for an empty query. Submit: `FocusWindow` of the first match (plus `CanvasFlyToWindow` on a canvas), then `CloseOverview`; with an empty query just `CloseOverview`. Back: clear the query, else `CloseOverview`.
  - Two panels, because the input area is fixed per panel: `OverviewPanel` (id `overview`, `ModalInput::Hits`) is the search surface, `CanvasMapPanel` (id `canvas-map`, `ModalInput::Full`) is today's map page. Register both in `ashd-shell/src/main.rs`.
  - If the search surface is dismissed or replaced by another modal while niri's overview is still open, it sends `CloseOverview` once.
  - With a query, digits and Shift+digits search; the workspace commands need an empty query.
  - `Request::Overview`: `Windows` and `Find` send `ToggleOverview` / `OpenOverview` / `CloseOverview` by `op`; `Map` closes niri's overview first, then opens the map page as today, and Esc there closes it.
- [ ] **Step 4: Run** `cargo test -p ashd-panel-overview`, clippy as in Task 6. Expected: PASS.
- [ ] **Step 5: Commit** `overview: a search surface over niri's overview replaces the board`.

### Task 8: Configuration

**Files:**
- Modify: `flake.lock` (niri), `hosts/surface/desktop.nix`, `modules/desktop/default.nix`, `modules/desktop/niri/{binds,default}.nix` (or where `layout` is rendered), `docs/KEYBINDS.md`, `CLAUDE.md`

- [ ] **Step 1:** Remove the four swipe binds, `ashd.input.swipeGestureBinds` and `niriHasSwipeTriggers`; give the `CLAUDE.md` table another existing option as its example. Render `overview { zoom 0.5; backdrop-color; workspace-label { … } }` from the theme tokens, without `off`. Update the key and gesture tables.
- [ ] **Step 2: Check** `grep -rn 'swipeGestureBinds\|Swipe4' modules hosts` prints nothing.
- [ ] **Step 3: Evaluate both hosts** with `--override-input niri path:<niri worktree>`: `nix eval --raw .#nixosConfigurations.{surface,Ivant-main}.config.system.build.toplevel.drvPath`. Expected: two store paths. `niri validate` of both rendered configs passes on the desktop.
- [ ] **Step 4: Commit** `niri: the overview swipe needs no binds; labels from the theme`. The lock moves to the new fork revision only after the user agrees to push the branch.

### Task 9: End to end in the nested session

**Files:**
- Modify: `ashd/xtask/src/smoke.rs`, `ashd/xtask/assets/nested-niri.kdl`

- [ ] **Step 1:** Smoke steps: `overview` → `overview_open` and the modal; `overview --find` keeps it open; `overview --close` → both closed; `overview --map` → modal only.
- [ ] **Step 2:** Build niri and the shell on the desktop, run `cargo xtask smoke` with `NIRI=` the new binary. Expected: every step passes, no panic in the shell log.
- [ ] **Step 3:** Screenshots with six windows on three workspaces in all five themes: open, searching, dragging over a gap, dragging between columns. Look at each.
- [ ] **Step 4:** With two nested outputs, drag a window to the other one and check `niri msg windows`.
- [ ] **Step 5: Commit** `xtask: smoke steps for the new overview`. Then hand over: the swipe on the real touchpad and touchscreen is the user's to try.
