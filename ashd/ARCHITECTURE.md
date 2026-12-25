# ashd — architecture (as built)

ashd is a Linux desktop shell in Rust on [GPUI](https://github.com/zed-industries/zed)
(git, pinned), drawn as **wlr-layer-shell surfaces** on the ashd fork of niri (branch
`ashd`), deployed by the NixOS flake (`../flake.nix`, `../packages/ashd`). Visual reference:
the design mockups (`docs/design`, not part of the public repository; their values live in
`tokens/tokens.json` and `ashd-tokens`' `metrics`/`motion`; Ash is the reference theme). GPUI specifics, the pinned rev and the gotchas that cost time (G1–G8):
`../docs/GPUI-NOTES.md` — read it before writing GPUI code.

This file describes the system as it is. Signatures quoted here are the public API other
crates build on; changing one is an integrator decision.

## 1. Build

NixOS, no global Rust: everything runs through the dev shell (nixpkgs from the repo's
`flake.lock` → rustc 1.97.1, the same as the flake build).

    nix-shell ashd/shell.nix --run 'cd ashd && cargo check -p <crate>'
    nix-shell ashd/shell.nix --run 'cd ashd && cargo xtask ci'        # the whole gate, §13

- Build output goes to `ashd/target` (gitignored), or to `$CARGO_TARGET_DIR` if you set it
  (the artefacts reach ~20 GB). Concurrent cargo runs serialise on the target-dir lock.
- The workspace is **warning-free**: `cargo clippy --workspace --all-targets -- -D warnings`.
- Binaries: `ashd` (crates/ashd-cli), `ashd-shell`, `ashd-lock`, `ashd-greeter` — exactly the
  `default-members` and what `packages/ashd` builds (`--locked -p ashd-shell -p ashd-cli -p
  ashd-lock -p ashd-greeter`). `Cargo.lock` is committed and must satisfy `--locked`.
- Packaging: crane; the source filter keeps Cargo sources plus `tokens/`, `assets/`,
  `vendor/`, `fixtures/` and `*.lua`. **Every file embedded with `include_str!` /
  `include_bytes!` / rust-embed must live under one of those** (today: `tokens/tokens.json`,
  `assets/**` (rust-embed in ashd-ui, icons in ashd-lockui),
  `xtask/assets/nested-niri.kdl`, test fixtures under `*/fixtures/` and `*/tests/assets/`).
  dlopen'ed libs (wayland, xkbcommon, vulkan-loader, fontconfig, libGL) go into RUNPATH, never
  an `LD_LIBRARY_PATH` wrapper.
- Anything with a window runs **only** in the headless nested session (§13), never with the
  inherited `WAYLAND_DISPLAY`/`DISPLAY`.

## 2. Crate graph

```
ashd-shell (bin: registers panels) ──► panels/* ──► ashd-shell-core ──► ashd-ui ──► ashd-tokens
                                          │              ├──► ashd-ipc ──► ashd-tokens
                                          │              ├──► ashd-niri ──► vendor/niri-ipc
                                          │              └──► services/* (all of them, §10)
                                          └──► services/*, ashd-niri, ashd-tokens, ashd-ipc (types)
                                          └──► ashd-theme (quick_settings, theme_switcher)
ashd-cli (bin `ashd`) ──► ashd-ipc, ashd-theme, ashd-niri, ashd-tokens            (no GPUI)
ashd-theme ──► ashd-tokens, ashd-niri                                             (no GPUI)
ashd-lock / ashd-greeter ──► ashd-lockui ──► ashd-gfx (sctk + wgpu + vello + parley) ──► ashd-tokens
xtask ──► ashd-ipc, ashd-tokens
```

Rules: **services and ashd-theme never depend on GPUI** (plain data + channels; testable
without a display). Panels never depend on each other — they name each other by `PanelId`
and talk through `ShellHandle::request` / `open_modal`. Only `ashd-shell` knows every panel
crate. Only shell-core opens windows. ashd-lock/greeter use crates.io wgpu 30 for vello;
gpui uses its own git wgpu — no binary links both (GPUI-NOTES §1).

## 3. Module map

| path | package | what |
|---|---|---|
| `crates/ashd-tokens` | ashd-tokens | tokens.json → `Tokens`; `metrics`, `motion`, `render` (generated theme files), `state` (theme persistence, `apply_selected`), `dock_pins` (the user's dock pins, `dock.json`), `canvas_views` (saved canvas views 1–5, `canvas-views.json`) |
| `crates/ashd-ui` | ashd-ui | GPUI kit: `Theme` global + crossfade, components, `TextInput`, `icons`, `anim`, `Assets` |
| `crates/ashd-ipc` | ashd-ipc | CLI ↔ shell protocol (§7), `Client`, `Server` |
| `crates/ashd-niri` | ashd-niri | niri event-stream reducer `NiriState`, `NiriHandle`, strip / canvas helpers, live views, blocking helpers (§9) |
| `crates/ashd-theme` | ashd-theme | the one theme-apply sequence + "apply to" consumers + `ashd fm` argv (§8) |
| `crates/ashd-shell-core` | ashd-shell-core | `Shell`, `Panel`, surfaces, overlay host, named anchors, IPC dispatch, service bridges, notices, power bridge (§11) |
| `crates/ashd-shell` | ashd-shell | `main.rs` registers 31 panels; `examples/spike.rs` (M0 gate) |
| `crates/ashd-cli` | ashd-cli (bin `ashd`) | clap CLI (§7) |
| `crates/services/<x>` | ashd-svc-<x> | §10 |
| `crates/panels/<x>` | ashd-panel-<x> | rail, bar (+ now-playing), dock, launcher, toasts, osd, quick_settings, session, scratchpad, strip_header, canvas_hud, minimap, calendar, media, clipboard, cheatsheet, notification_center, screenshot, polkit_dialog, battery, theme_switcher, overview (+ canvas edge hints) |
| `crates/ashd-gfx`, `ashd-lockui`, `ashd-lock`, `ashd-greeter` | | lock screen and greetd greeter (no GPUI: ext-session-lock surfaces cannot be GPUI windows) |
| `vendor/niri-ipc` | niri-ipc | vendored copy of the fork's IPC crate (§9) |
| `xtask` | xtask | the test harness (§13) |
| `tokens/tokens.json`, `assets/icons/*.svg` | | design tokens, icons (both embedded) |
| `target-notes/` | | screenshots / logs of verification runs |

## 4. Rules

1. Edit what you own; shared crates get additive, minimal edits. Never rename or re-sign a
   public item without updating every user in the same change.
2. **Never block the main thread** (disk, D-Bus, subprocess, socket, sleep):
   `let task = cx.background_spawn(async move { … }); cx.spawn(async move |this, cx| { let r = task.await; this.update(cx, |this, cx| { …; cx.notify() }).ok(); }).detach();`
   Services run on their own threads and talk through channels.
3. **Never hard-code a colour, font or radius**: `let t = ashd_ui::theme(cx).clone();` then
   `t.accent`, `t.font_mono.clone()`, `t.radius_control`; sizes from `ashd_tokens::metrics`
   (no panel-local copy of a metric) / `t.rail_w` / `t.bar_h`; durations from `motion`.
4. **Never launch on the live desktop**, never touch the real session bus, clipboard, audio,
   polkit, network, Bluetooth or power from tests: nested session only (§13).
5. No git index/history commands; the integrator commits. No `cargo update`.
6. **Apps are launched through niri** (`ctx.shell.spawn(argv, cx)` → `Action::Spawn`), never
   `std::process::Command` from the shell. Binaries never rely on `LD_LIBRARY_PATH`. The one
   exception is the launcher's inline command output (`panels/launcher/src/runner.rs`): a
   typed command runs as `sh -lc` in `$HOME` from the shell's own environment, because its
   stdout/stderr have to come back through pipes the shell owns (capped buffer, killed with
   the launcher). Everything else the launcher starts still goes through niri.
7. One module per region: a panel's state lives in its struct, its view in `render`, its
   reactions in `on_request` / listeners. Don't reach into another panel's state.
8. No bash/python scripts in the repo: tooling is Rust (`xtask`).
9. Workspace numbers shown to the user are `NiriState::visible_number(id)` (niri's `idx`
   counts the hidden scratch workspace); the mode word is from `NiriState::is_canvas(id)`.

## 5. ashd-tokens (no GPUI)

```rust
pub enum ThemeName { Ash, Lumen }   // serde/FromStr/Display "ash" …; ALL, label(), title(), next(), from_label()
pub struct Rgba { r, g, b, a: u8 }                      // hex(), alpha(), with_alpha(), contrast() …
pub struct Colors { bg, surface, surface_2, line, frame, fg, fg_muted, accent, on_accent, ok, warn, err, info,
                    syn_keyword, syn_string, syn_number, syn_comment: Rgba }
pub struct Tokens { name, colors, fonts: Fonts { sans, mono }, radius: Radii { panel, window, control }, shape: Shape }
pub struct Shape { layout: LayoutVariant /* Attached|Floating */, gap, rail: RailVariant /* Num|Thumb|Pill */, rail_width,
                   dock: DockVariant /* Bar|Split|Pill */, dock_height, scratchpad: ScratchpadVariant /* Stack|Tabs */,
                   default_mode: WindowMode /* Scroll|Canvas */ }
pub fn tokens(ThemeName) -> &'static Tokens;  pub fn shared() -> &'static Shared;  pub const TOKENS_JSON: &str;
```

- `metrics` (Ash reference px): `RAIL_W 64`, `RAIL_HEADER_H 52`, `RAIL_BUTTON 56`,
  `RAIL_FLYOUT_W 268`, `BAR_H 46`, `STATUS_W 560`, `DOCK_CENTER_X 822`, `DOCK_BUTTON 36`,
  `SCRATCH_W 340`, `STRIP_GAP 12`, `POPUP_GAP 8`, `QUICK_SETTINGS_W 400`,
  `NOTIFICATION_CENTER_W 400`, `CALENDAR_W 340`, `MEDIA_W 340` (det-11), `LAUNCHER_W 620`,
  `TOAST_W 380`, `TOAST_COMPACT_W 340` (det-12 network toasts), `OSD_W/H 260/48`,
  `CLIPBOARD_W/H 860/466` (det-10 panel, not the 980×620 board), `SESSION_BUTTON 40`,
  `type_scale::*`, `icon_size::*`, …
- `motion`: durations, `timing::*`, Bézier curves, springs (TOKENS.md §9).
- `render::Target { Kitty, Starship, StarshipConfig, Nvim, Gtk, Niri }` with `ALL`,
  `file_name()`, `render(&Tokens)`.
- `state`: `state_dir()` (`$ASHD_STATE_DIR`, else `$XDG_STATE_HOME/ashd`), `theme_file()`,
  `generated_dir()`, `etc_dir()` (`$ASHD_ETC_DIR`, else `/etc/ashd`), `current_theme()`
  (state file → `/etc/ashd/theme` → Ash), `set_current_theme`, `apply`, `apply_selected(name,
  &[Target])`, `apply_to_in`, `write_atomic`.

## 6. ashd-ui (GPUI kit)

```rust
pub fn init(ThemeName, &mut App);  pub fn theme(&App) -> &Theme;  pub fn set_theme(ThemeName, animate: bool, &mut App);
pub fn current_theme_name(&App) -> ThemeName;  pub fn color(Rgba) -> Hsla;  pub struct Assets;  // rust-embed ashd/assets/**
pub struct Theme { name, bg … syn_comment: Hsla, font_sans, font_mono, radius_panel/window/control: Pixels,
                   layout, gap, rail, rail_w, dock, bar_h, scratchpad, default_mode, label_caps, … }
// components: label mono numeric title keycap kbd icon_button(_sized) button(_small/_with_icon) segmented tabs toggle
// checkbox radio slider meter progress list_row rich_row panel overlay_panel menu tooltip toast_card badge status_dot
// field empty_state window_frame hline vline alpha empty
pub struct TextInput; pub enum TextInputEvent { Changed, Submit, Cancel, Tab, Up, Down, Blur }
pub enum Icon { … }  pub fn icon(Icon, size) -> IconElement /* grid-fitted */;  pub fn app_icon(..);  pub fn theme_icon(path, size) -> Img;  pub fn spinner(..);
pub mod anim { tween, ease_*, SpringValue, duration_ms /* ASHD_REDUCE_MOTION, ASHD_MOTION_SCALE */ }
pub mod presence { Tween, Presence, PresenceList, Timing }   // time-based state machines, plain data
pub mod fx { hover_wash, hover_ring, flip, follow, fill_bar, reveal, state_layer, select_plate, fade_slide, mix, swap }
```

### Motion (shared; TOKENS.md §9, `ashd-tokens::motion`)

Everything that appears, changes or leaves moves on the clock — never on the frame count — and
asks for frames only while something moves (a settled desktop draws **nothing**; verify with
`ASHD_FRAME_LOG=1`, below). One reduce-motion switch for all of it.

| need | use |
|---|---|
| a thing appears / leaves (popup, row, badge) | [`presence::Presence`]: 0..1 with enter / exit [`Timing`]; closing keeps the thing alive until `is_gone`; reversing mid-flight continues from the current value. `movement()` is the end state at once under reduced motion, `value()` keeps the 80 ms fade. |
| a keyed list gains / loses rows | [`presence::PresenceList`]: removed rows stay (leaving) with their last value and place; the first `sync` does not animate what was already there |
| layout moved an element (a row above went) | `fx::flip(key, el)`: glides from the old position on the view spring (800) instead of jumping; scrolling an ancestor does not count |
| hover / pressed fill (80 ms standard) | `fx::hover_wash(color, press, radius)` as the *first child* of an element that has an id (instead of `.hover(|s| s.bg(..))`); `hover_ring` for a border that lights up |
| a value that changes (`fill_bar` = meter / progress fill, needs no id; slider / toggle / indicator / a selected row) | `fx::follow(id, target, timing, \|v\| el)` (first frame = target, later changes ease; `.fade()` for opacity/colour values, `.immediate(drag)`), `fx::state_layer`, `fx::select_plate` |
| content that changes under a fixed id (a label, a glyph, a mode chip) | `fx::swap(id, key, \|p\| el)`: the old content fades out and the new one in over the same slot (`p` is the opacity, 4 px of travel instead of a scale: GPUI cannot scale a div); keyed by `key` (equal key = no motion) |
| a surface that is shown in one mode and not in the other (strip header, canvas chip, minimap) | `canvas_hud::common::ModeFade<T>`: 280 ms out-cubic; keeps the last model so the leaving surface draws from a snapshot and tells the host to drop the passive overlay when the exit is over |
| a frame surface (bar, rail, scratchpad) appears: a theme shape change recreates it | `Surface::appear` (a `Presence`): the surface fades in over the theme crossfade after a recreate (`sync_shape`). Never tied to fullscreen: see below |
| a block that expands / collapses | `fx::reveal(id, p, \|p\| el)` with `p` from the caller's `Presence` (the caller keeps building it until the presence is gone) |

Reduce motion: `"reduceMotion": true` in `shell.json` (applied at start and on SIGHUP),
or `ASHD_REDUCE_MOTION=1` (wins), or `anim::set_reduced_motion`. Movement jumps to its end
state, fades are shortened to 80 ms; `SpringValue` snaps. `ASHD_MOTION_SCALE=N` (1..100, test
aid) makes every shell tween and spring N× slower: `cargo xtask motion` uses it to photograph
the frames in between.

## 7. ashd-ipc — CLI ↔ shell protocol

Socket `$ASHD_SOCKET`, else `$XDG_RUNTIME_DIR/ashd/shell.sock` (dir 0700), else
`/tmp/ashd-$UID/shell.sock`. Newline-delimited JSON, one `Response` per `Request`, in order.
Serde externally tagged, kebab-case. `PROTOCOL_VERSION = 1`.

```rust
pub enum Request {
    Ping, Status, Dismiss, Quit, Lock,
    Launcher { op: PanelOp, mode: Option<LauncherMode /* Calc|Files|Run|Emoji|Web */> },
    Clipboard { op }, Notifications { op }, QuickSettings { op }, Calendar { op }, Session { op },
    Cheatsheet { op }, ThemeSwitcher { op }, Media { op },
    MediaControl(MediaControl /* PlayPause|Next|Previous|Stop */),
    Osd(OsdRequest /* Volume(Step(i32)|Mute) | MicMute | Brightness(i32) */),
    Scratch(ScratchOp /* Hide|Show|Toggle|Open|Close|HideWindow(u64)|ShowWindow(u64) */),
    Canvas(CanvasOp /* Toggle|ZoomIn|ZoomOut|Fit|Home */),
    Theme(ThemeRequest /* Get|Set(ThemeName)|Cycle */),
    Screenshot(ScreenshotRequest { mode: Option<CaptureMode /* Region|Window|Output */>, record: bool, op }),
    Record(RecordOp /* Stop|Toggle */),
    Overview { op: PanelOp, page: OverviewPage /* Windows (default)|Map|Find */ },
    CanvasView(CanvasViewOp /* Go(u8)|Save(u8), 1..=5 */),
}
pub enum PanelOp { Toggle /* default */, Open, Close }
pub enum Response { Ok, Pong { version, protocol, pid }, Theme(ThemeName), Status(ShellStatus), Error(String) }
pub struct ShellStatus { version, theme, niri_connected, modal: Option<String>, surfaces: Vec<SurfaceStatus { kind, output, width, height }> }
pub fn socket_path() -> PathBuf;  pub fn request(&Request) -> Result<Response, IpcError>;  Client, Server, Incoming
```

### CLI (`ashd`; exit 0 ok / 1 error / 2 shell not running)

| command | does |
|---|---|
| `ashd launcher [--mode calc\|files\|run\|emoji\|web] [--open\|--close]` | `Launcher` |
| `ashd clipboard \| notifications \| quick-settings \| calendar \| session \| cheatsheet [--open\|--close]` | the panel's toggle |
| `ashd media [--open\|--close]` · `ashd media play-pause\|next\|previous\|stop` | `Media` · `MediaControl` |
| `ashd screenshot [--region\|--window\|--output] [--record]` · `ashd record stop\|toggle` | `Screenshot` · `Record` |
| `ashd osd volume <+N\|-N\|mute>` · `osd mic-mute` · `osd brightness <±N>` | `Osd` (wpctl fallback without a shell) |
| `ashd scratch hide\|show [--id N]` · `scratch toggle\|open\|close` | `Scratch` (hide/show go straight to niri without a shell) |
| `ashd canvas toggle\|zoom-in\|zoom-out\|fit\|home` | `Canvas` (straight to niri without a shell) |
| `ashd overview [--map\|--find] [--open\|--close]` | `Overview` (niri's overview; `--map`: the canvas map) |
| `ashd canvas-view <1-5> [--save]` | `CanvasView` (fly the focused canvas to saved view N / save the current one; without a shell: the views file + niri, locally) |
| `ashd lock` | `Lock` (shell spawns `ashd-lock` via niri); without a shell execs `ashd-lock` |
| `ashd theme get` / `set <name>` / `cycle` / `apply [--quiet]` [`--no-reload`] | `ashd_theme::set` / `reapply_current` (§8), then `Theme(Set)` to the shell |
| `ashd theme pick [--open\|--close]` | `ThemeSwitcher` |
| `ashd fm [-- ARGS…]` | exec `ashd-fm --theme <current> ARGS…` (`$ASHD_FM_BIN` or `ashd-fm` from PATH; no `--theme` when "fm" is unchecked in the switcher) |
| `ashd power-profile get \| set <name> \| cycle` | power-profiles-daemon over D-Bus, locally (no shell needed; the shell follows `PropertiesChanged`) |
| `ashd dock list \| pin <app> \| unpin <app> \| reset` | `ashd_tokens::dock_pins` (local: edits `<state>/dock.json`, which the shell watches; works without a shell; `<app>` = desktop id with or without `.desktop`) |
| `ashd app quit` | niri: close every window of the focused window's process, by niri's `Window.pid` (local) |
| `ashd status` / `ping` / `dismiss` / `quit-shell` / `completions <shell>` | introspection & control |
| `ashd sys generate-hardware-config <host>` · `sys flclashx-sync` · `sys fm-pick …` · `ashd claude-rc` | NixOS helpers (fm-pick = xdg-desktop-portal-termfilechooser backend, themed like `ashd fm`) |

## 8. Theme files (contract with the NixOS config) — `ashd-theme`

One sequence, used by `ashd theme set|cycle|apply`, the quick-settings theme row and the
theme switcher: `ashd_theme::apply(name, &ApplyTo, reload)` =

1. persist the name (`<state>/theme`; `ashd-shell` reads it at startup);
2. write the generated files of the selected consumers (`ApplyTo`, persisted by the theme
   switcher's "apply to" checkboxes in `<state>/apply-to.json`, all on by default);
   unchecked consumers keep their previous files;
3. reload niri (`LoadConfigFile`) and kitty (`SIGUSR1` to the user's kitty processes, only if
   kitty is selected), and set the GTK cursor theme of running apps (`dconf write
   /org/gnome/desktop/interface/cursor-theme 'ashd-<theme>'`, only if GTK apps are selected, the
   cursor follows the theme and a session bus exists) — **skipped when `ASHD_NO_RELOAD` or
   `ASHD_FAKE_POWER` is set**.

The cursor follows the theme when `<etc>/cursor` (`/etc/ashd/cursor`, written from
`ashd.cursor.name`) says `follow`: then `niri.kdl` ends in `cursor { xcursor-theme
"ashd-<theme>" }` (niri merges `cursor` field by field; size and `hide-when-typing` stay with the
static block) and the dconf key above is written. Any other content is a cursor theme the user
chose, which a theme switch never touches; without the file nothing about the cursor is touched.
The themes are the `ashd-cursors` package (`packages/ashd-cursors`).

`ashd_theme::set(name, reload)` uses the persisted selection; `reapply_current(reload)` is
`ashd theme apply`. The shell part (crossfade) is the caller's: `ashd_ui::set_theme` in the
shell, `Request::Theme(Set)` from the CLI. `<state>` = `$ASHD_STATE_DIR`, else
`$XDG_STATE_HOME/ashd` (`~/.local/state/ashd`):

| file | consumer | the NixOS side must |
|---|---|---|
| `theme` | ashd-shell | — (`/etc/ashd/theme` is the default before the first switch) |
| `generated/kitty.conf` | kitty | `include ~/.local/state/ashd/generated/kitty.conf` (colours, cursor, selection, borders, flat tab bar on top, `color0..15`: board det-14; kitty.nix keeps no colours of its own) |
| `generated/starship-palette.toml` | starship | palette table only (if you assemble the config yourself) |
| `generated/starship.toml` | starship | `STARSHIP_CONFIG=~/.local/state/ashd/generated/starship.toml` (= `/etc/ashd/starship-base.toml` + `palette = "ashd"` + the table) |
| `generated/nvim.lua` | nvim | nothing to wire: `modules/apps/neovim/config` (`lua/ashd`, `colors/ashd-*.lua`, `lua/lualine/themes/ashd.lua`) `dofile`s it. Data only: `return { current = "ash", themes = { ash = { bg = …, ansi = { … } }, … } }` with the palette of every theme; a running nvim watches the file and recolours itself (`require("ashd").watch()`) |
| `generated/gtk.css` | GTK 3/4 | `@import url("file://…/generated/gtk.css");` in `gtk-3.0/gtk.css`, `gtk-4.0/gtk.css` |
| `generated/niri.kdl` | niri | `include "~/.local/state/ashd/generated/niri.kdl"` (focus ring, gaps, radius, canvas look, overview backdrop and workspace labels, the cursor theme) |
| `apply-to.json` | ashd-theme | — |
| (fm) | fm | use **`ashd fm`** as the file-manager command (it passes `--theme`) |

Fonts the themes name (Inter, JetBrains Mono, Geist, Geist Mono) must be in `fonts.packages`;
missing ones fall back (GPUI-NOTES §4).

## 9. ashd-niri (no GPUI)

```rust
pub use niri_ipc;                                                   // the vendored crate
pub fn start() -> (NiriHandle, Receiver<NiriState>);               // thread `ashd-niri`; reconnects with backoff
impl NiriHandle { send_action(Action); async action(Action); async request(Request);
                  subscribe_views() -> Receiver<Arc<LiveViews>>;   // per-frame canvas/strip view state, ≤ 1 per VIEWS_MIN_INTERVAL
                  disconnected() }
pub struct NiriState { connected, workspaces, windows, keyboard_layouts, overview_open, overview_seq, config_failed, casts,
                       touchpad_on, outputs, last_screenshot, canvas_views, strip_views }
impl NiriState {
    apply(Event) -> bool;
    workspaces_on(output) /* visible only */; workspaces_on_including_hidden; workspaces_sorted(_including_hidden);
    visible_number(ws) -> Option<usize>;      // what the user sees: 1-based among the output's non-hidden workspaces
    hidden_workspaces(); workspace_mode(ws); is_canvas(ws); canvas_view(ws); strip_view(ws);
    canvas_windows(ws); canvas_bounds(ws); canvas_bounds_in(ws, view);
    focused_workspace(); active_workspace(output); focused_output(); focused_window();
    windows_on(ws); windows_of_app(app_id); strip(ws) -> Strip; current_layout()
}
pub mod canvas { PlaneRect, CanvasWindow, canvas_windows, bounds, visible_plane_rect, target_plane_rect, offset_centering,
               target_center, pan_to_center, fit_zoom, LiveViews }
pub mod strip { Strip { columns, floating }, StripColumn { index, windows, width, x, view_x, focused } }
pub fn spawn_action(argv) -> Action;  pub fn spawn_sh_action(cmd) -> Action;  pub const SOCKET_ENV;
pub mod blocking { request, action, close_focused_app_windows, Connection }
```

Fork additions read through niri-ipc: `Workspace::{mode, is_hidden}`,
`Window::hidden_from_workspace_id`, `WindowLayout::{pos_in_canvas, is_pinned}`,
`Action::{SetWorkspaceMode, ToggleWorkspaceMode, hide/unhide-window, canvas zoom/pan …}`,
`Screenshot*{ copy_to_clipboard, notify }` (the screenshot panel's internal stills pass
`false, false`: no clipboard, no niri notification). Since fork 6f311d7b `Workspace::idx` is
the visual index among the output's visible workspaces and **0 for hidden ones**
(`focus-workspace N` counts visible ones); ashd-niri sorts hidden workspaces last and every
number shown comes from `visible_number` (never 0), which is right for a stock niri, the
current fork and older forks alike.

**Fullscreen workspaces** (fork option `layout { fullscreen-workspaces }`): a window that goes
fullscreen moves to a workspace of its own right after its origin; `Workspace::{fullscreen_window_id,
fullscreen_origin_id}` (additive, `serde(default)`) mark it, its `idx` is 0 and it is visible. The
model: `NiriState::workspaces_on` / `workspaces_sorted` return the **on-screen order** (numbered
desks by `idx`; a fullscreen workspace right after its origin, the newest nearest; hidden last),
`visible_number` counts desks only (a fullscreen workspace has none, so no other desk's number
moves), `desk(id)` / `desk_number(id)` give a fullscreen workspace's origin (what the bar label,
dock pill, canvas HUD and launcher rows show), `fullscreen_window(id)`, `is_fullscreen_workspace`.
Empty workspaces in the middle of the list (`create-workspaces-by-index`) are ordinary desks.
The rail draws a fullscreen workspace as a compact **app entry** under its origin desk
(`RailKind::Fullscreen`, `geom::FS_H`: the window's app icon, a 1 px elbow to the desk above,
the active marker shorter), never as a numbered desk; its flyout shows the window and one action,
*Leave fullscreen*. **The shell never reacts to fullscreen with the bar or the rail**: they are
Top-layer surfaces, the compositor covers them over a fullscreen window and slides them in on an
edge dwell (`edge-reveal`), so they always render their real content. Only the passive overlay
chrome that lives on the *overlay* layer and would sit on top of the window (strip header, canvas
chip, minimap: `canvas_hud::common::suppressed`, via `frame::is_fullscreen`) steps aside, with
the usual `ModeFade`; the OSD and toasts stay (an OSD over a video is wanted). The same
chrome is away while niri's overview is open, and does not come back over a modal opened from there
(the canvas map, the launcher): its new surface would lie on top of the modal's.
**Vendored niri-ipc** (`vendor/niri-ipc`, GPL-3.0-or-later): `src/` is a byte copy of the
fork's `niri-ipc/src`; only the manifest differs. Re-sync whenever the fork's IPC changes
(integrator); unknown events are skipped. The workspace licence is GPL-3.0-or-later.

## 10. Services (no GPUI)

Shape of every service: `XxxState` (plain data, full snapshot), `Handle` (fire-and-forget
command methods, `disconnected()`), `start() -> (Handle, Receiver<XxxState>)` spawning a
named thread; state channel `bounded(1)` + `force_send` (newest wins); one-shot signals are
counters in the state (`lock_seq`, `last_event.seq`). Unavailability is state
(`available: false`), never an error. D-Bus via zbus 5.

| crate | state (key fields) | handle |
|---|---|---|
| sysinfo | cpu, per-core, mem/swap, temp, load, uptime, network summary; battery (`/sys/class/power_supply` by `type`: level, state, watts, energy, health, cycles, mains online), `power_history` (10 min of the machine's draw: battery discharge, else RAPL `psys`), `rapl` (the root helper's `/run/ashd-power/rapl.json`, ignored when older than 15 s) | `set_interval`, `refresh_now` |
| audio (pulse) | `available, sinks, sources` | `set_volume`, `step_volume`, `set_mute`, `toggle_mute`, `set_default` |
| apps | `loaded, apps` (+ launch counts in redb) | `reload`, `record_launch`; free fn `search` |
| notifications (`org.freedesktop.Notifications`) | `available, notifications (history), dnd, last_seq` | `dismiss`, `expire`, `dismiss_all`, `invoke_action`, `reply`, `set_dnd`, **`post(LocalNotification)`** |
| logind | session, locked, idle hint, `lock_seq`, can_* | `lock_session`, `suspend`, `reboot`, `power_off`, `logout` (`ASHD_FAKE_POWER` logs instead) |
| mpris | `players, active, pinned` | `play_pause`, `next`, `previous`, `stop`, `seek_to`, `go_to`, `set_active` … |
| network (NM / sysfs) | `primary, interfaces, vpns, wifi, profiles, throughput, last_event { seq, kind, ifname, detail }` | connect/disconnect, profiles, static apply + safe revert, Wi-Fi |
| bluetooth (BlueZ) | adapter, devices, pairing | power, discovery, connect, pair, trust, remove |
| clipboard (wlr data-control) | history entries, pinned | `activate`, `set_pinned`, `remove`, `clear_unpinned`, `save_to` |
| idle (ext-idle-notify) | stages, `lock_seq`, inhibited | `set_config`, `set_inhibited` |
| nightlight | enabled, temperature, mode | `toggle`, `set_temperature`, `set_mode` |
| brightness (backlight / DDC) | displays | `set`, `step` |
| polkit (built-in agent) | `pending` request (phase, identities), queue | `respond_to`, `cancel_request`, `select_identity_for`, `retry` |
| upower | peripheral batteries only, no thread (the laptop battery comes from sysinfo) | free fn `devices` |
| powerprofiles (power-profiles-daemon, `net.hadess.PowerProfiles`) | `available, active, profiles (offered), degraded, holds, last_error/error_seq` | `set(Profile)`, `cycle`; `blocking::{get, set}` for the CLI |

`LocalNotification { app_name, summary, body, icon /* theme name, path or "ashd:<glyph>" */,
urgency, timeout, actions, category, tag }`: shell-originated notifications take the same
store, toast path and history as D-Bus ones, without a bus (works with none at all); a
`tag` replaces the previous local one with that tag.

## 11. ashd-shell-core (GPUI)

### Surfaces (per display; created by shell-core only)

| kind | namespace | layer | anchor | exclusive zone | margin (floating) | keyboard | lifetime |
|---|---|---|---|---|---|---|---|
| bar | `ashd-bar` | Top | L\|R\|B, h = `t.bar_h` | `bar_h + gap` | 0 / gap / gap / gap (t r b l) | None | always, created **first** |
| rail | `ashd-rail` | Top | T\|B\|L, w = `t.rail_w` | `rail_w + gap` | gap top/left, 0 bottom | None | always |
| scratchpad (attached) | `ashd-scratchpad` | **Overlay** (above a fullscreen window) | T\|B\|R, w = `SCRATCH_W` | `SCRATCH_W` | — | OnDemand | while `scratch_visible` |
| scratchpad (floating) | `ashd-scratchpad` | **Overlay** | T\|B\|R | **-1** (full height, ignores the bar) | gap t/r/b | OnDemand | while `scratch_visible` |
| scratchpad-zone (floating) | `ashd-scratchpad-zone` | Top | T\|B\|R, 1 px, empty input region | `SCRATCH_W + 2·gap` | — | None | with the floating scratchpad |
| overlay-passive | `ashd-overlay-passive` | Overlay | all | -1 | — | None | while a passive panel `is_live` |
| overlay-modal | `ashd-overlay-modal` | Overlay | all | -1 | — | Exclusive | while a modal is open (+ linger, below) |

Zones as niri applies them: the reserved strip is `exclusive_zone + margin` on the anchored
edge; surfaces created later lay out inside what is left, hence the creation order. Attached
themes (Ash, Lumen: the same shape) have no margins. A theme switch that changes the frame
`ShapeKey` (layout, gap, rail width, bar height; not between the built-in themes) recreates
bar/rail/scratchpad; everything else is a re-render (300 ms crossfade). The bar draws per `DockVariant`: `Bar` (Ash: one bar, status block with a
border, dock centred on `DOCK_CENTER_X`), `Split` (desk-06: status pill + three pills),
`Pill` (desk-07: status pill + one centred pill). The status block hugs its content, at
most `STATUS_W` (560): shell-core puts it in a fixed `STATUS_W` wrapper, so the dock and the
other pills never move when the set of indicators changes. In floating layouts the row ends at
the main area's right edge while the scratchpad is shown. Every surface root also carries
`pointer_exit_reset()` (sticky-hover fix, GPUI-NOTES G8). `layer_options(kind, &DisplayInfo,
&Theme)` is public. Displays map to niri outputs by `output_uuid(name)` (GPUI's v5 uuid).

### Panel contract

```rust
pub struct PanelId(pub &'static str);
pub enum Slot { Rail, BarStart, BarCenter, BarEnd, Scratchpad }
pub enum Placement { Frame(Slot), Passive, Modal(ModalStyle) }
pub struct ModalStyle { scrim: bool, input: ModalInput }                 // consts SCRIM, PLAIN: input Full
pub enum ModalInput { Full, Hits }                                       // Hits: input only inside hit_area(..)
pub type ModalAnchor = Bounds<Pixels>;                                   // output-local px
pub trait Panel: Render + Sized + 'static {
    const ID: PanelId;  const PLACEMENT: Placement;
    const ANCHORS: &'static [&'static str] = &[];                        // named anchors a popup grows from
    const RANK: ModalRank = ModalRank::Popup;                            // Popup, Request, Alarm: who waits for whom
    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self;
    fn on_request(&mut self, &Request, &mut Context<Self>) -> Option<Response> { None }
    fn is_live(&self, &App) -> bool { false }                            // passive panels
    fn on_open(&mut self, &mut Window, &mut Context<Self>) {}            // modal: focus inputs
    fn still_wanted(&self, &App) -> bool { true }                        // ranked modals: asked before it comes back
    fn on_close(&mut self, &mut Context<Self>) {}
}
pub struct PanelContext { shell: ShellHandle, services: Services, niri: Entity<NiriState>, niri_handle, display: Option<DisplayInfo> }
```

Frame and passive panels: one instance per display; modal panels: one per app, shown on the
focused display. Registration (`crates/ashd-shell/src/main.rs`) order = order within a slot
and request-offer order. Requests: shell-core answers `Ping`, `Status`, `Quit`, `Dismiss`,
`Theme(..)`, `Lock`; everything else is offered to the modal panels, then the focused
display's panels; first `Some` wins; nothing → `Error("no panel handles `x` yet")`
(`Scratch` falls back to showing/hiding the scratchpad surface).

### Shell / ShellHandle / Services

```rust
pub struct Services { niri, sysinfo, audio, apps, notifications, logind, clipboard, mpris, idle, nightlight,
                      brightness, polkit, network, bluetooth, power_profiles: Service<State, Handle> }   // Service { state: Entity<S>, handle: H }
impl ShellHandle {
    // deferred to the end of the effect cycle (safe inside your own update, GPUI-NOTES G3):
    open_modal(PanelId, Option<ModalAnchor>, cx); open_modal_on(PanelId, DisplayId, Option<ModalAnchor>, cx);
    close_modal(cx); toggle_modal(..); refresh_overlays(cx); set_scratch_visible(bool, cx); shutdown(cx);
    request(Request, Option<ModalAnchor>, cx);     // dispatch like `ashd …`, the anchor goes to the opened popup
    // immediate:
    modal(cx); modal_anchor(PanelId, cx); modal_display(cx); display(DisplayId, cx); is_fullscreen(DisplayId, cx);
    request_anchor(cx); niri_action(Action, cx); spawn(argv, cx); launch(id_or_command, cx); config(cx); status(cx); entity();
}
pub fn hit_area(element) -> Div;            // input region of the passive overlay and of `Hits` modals
pub fn pointer_exit_reset() -> impl IntoElement;
pub mod anchors { names::{CLOCK, NETWORK, VOLUME, MEDIA, BELL, SESSION}, publish, forget, track, resolve, resolve_first }
pub mod notices;                             // shell-originated notifications
pub fn run(ShellOptions, register) -> anyhow::Result<()>;  dispatch; bridge; start_service; ShellConfig (shell.json)
```

Also wired in `run`: the power bridge (`idle.lock_seq` / `logind.lock_seq` / PrepareForSleep →
`Lock`; a playing MPRIS player inhibits idle), notices (network link events → toast),
signals (SIGTERM/SIGINT → clean shutdown, SIGHUP → reload `shell.json`).

### Overlay host behaviour

- **Motion of modals** (`overlay.rs`; panels get it without code). A modal surface fades in with
  its scrim (dialogs / launcher class: 140 ms out-expo in, 100 ms out-quad out; popups growing out
  of the bar: 120 / 100 ms and a 4 px rise) and **stays alive while it leaves**: dismissing it
  (Escape, outside click, `--close`, another modal) removes it from `Shell::modal` at once
  (`ShellHandle::modal()` is `None`, toggles and bar highlights see it closed) but the surface
  keeps drawing the panel from the state it had, click-through, with the keyboard focus on the
  surface root, until the exit is over; then `Panel::on_close` runs and the surface is removed
  (waiting for held keys, G7). While it leaves, `modal_anchor` / `modal_display` still answer for
  that panel, so a popup does not jump. Opening the same panel again while it leaves **reverses the
  exit on the same surface** (only `on_open` runs again; no restart, no stuck half-transparent
  surface). A different modal may open while the old one leaves. `Panel::MOTION`:
  `Auto` (above), `Fade` (never travels), `Instant` (the screenshot overlay: `on_close` and the
  removal are immediate, no fade). Panels must not add their own fade of the whole card.
- **Scratchpad**: the surface is created on show and the panel springs in from the right edge
  (1.0 / 700); on hide it keeps the surface until the spring is done, with no exclusive zone (windows
  re-flow at once) and no input; showing again reverses the spring.

- **Passive** (toasts, OSD, rail flyout, strip header, canvas HUD, minimap, canvas edge hints, screenshot HUD):
  each passive panel draws over the whole output; pointer input only inside
  `hit_area(..)`s (union applied every frame with `set_input_region`), click-through
  elsewhere. The surface exists while any passive panel of the display is live; call
  `refresh_overlays` when that flips outside an IPC request. Both overlays are on the Overlay
  layer, stacked in creation order, so a passive surface created before a modal sits under
  it: toasts stand aside while the notification centre is open (they are in its list) and
  come back when it closes; network/link notices are compact 340 px toasts (`network.*`).
  At most `MAX_CARDS` (2) ordinary cards are up; a newer one folds the oldest into the
  **tail** row above them ("+15 more", one chip per app with its count), so nothing waits
  for a slot and a burst (resume, unlock) is one row instead of minutes of cards. Critical
  cards are outside the limit. The tail waits while timed cards are up, then lingers 6 s
  (hover pauses); when it goes, or is closed, what it summed up is expired like timed-out
  cards (still in the centre). Clicking it opens the centre.
- **Modal** (launcher, quick settings, session, popups, dialogs): one at a time, on the
  focused display, keyboard Exclusive; opening another closes the current one (`on_close`).
  Modals that open by themselves have a rank (`Panel::RANK`, `rank.rs`): `Request` (polkit),
  `Alarm` (critical battery). Between those two the higher one is on screen and the lower one
  waits: a request under an alarm is *set aside* (no `on_close`, so it keeps its state, a
  half-typed password too), a request that arrives later waits; when the modal on screen closes,
  the one that waits opens if `Panel::still_wanted`. A popup never waits: over
  an alarm (the overview's search surface too) it only covers it, the countdown goes on and the
  card is back when the popup closes; over anything else it replaces it, which is then closed.
  Dismissed by mouse-down outside the panel's `.occlude()`d content, Escape (`ModalDismiss`
  in key context `AshdModal`; a focused `TextInput` turns Escape into `Cancel`: close
  yourself), `Request::Dismiss`, `PanelOp::Close`. The surface is created on open and
  destroyed on close (~50 ms; keyboard interactivity is immutable).
  With `ModalInput::Hits` the surface takes pointer and touch input only inside the panel's
  `hit_area(..)`s, updated every frame like the passive overlay's; everything else goes to what
  is below, so an outside click does not dismiss it. The keyboard stays Exclusive and the other
  ways to dismiss work as usual. While no area is laid out it takes no input at all.
  `overlay::modal_region` alone decides the region of a modal surface, a leaving one included.
- **Key release across modals** (GPUI-NOTES G7): a modal closed while keys pressed in it are
  still down **lingers** — out of the registry (a new modal gets a fresh surface), empty,
  click-through, focused — until those keys are released or `LINGER_MAX` (1 s), so the
  release reaches a GPUI window and the platform key repeat stops. A modal opened while keys
  are down **swallows their repeats** (keystroke interceptor, before key bindings) until
  release or another key, unless the previous modal was on another display: the keyboard left it, so its
  release may be lost and the repeat has stopped. Holding Escape over a queue of polkit requests cancels exactly one;
  launcher → Escape → reopen stays open. Panels need no local debounce.
- **Named anchors**: frame panels publish where their popup controls are while they paint
  (`anchors::track` / `publish`; the bar: `clock`, `network`, `volume`, `media`, `bell`,
  `session`, in every dock variant). `open_modal(id, None, …)` resolves, in order: the
  explicit anchor, the anchor of the `ShellHandle::request` being dispatched (a click), then
  the panel's `ANCHORS` on the target display (keybind / CLI). Popups position themselves at
  `bottom: t.bar_h (+ gap) + POPUP_GAP` from the anchor; modal dim = `t.scrim_power()` (60 %).

### Status area (bar)

clock │ cpu, mem │ network + volume + battery (one control: one hover, a click opens quick
settings; VPN name capped at `VPN_LABEL_MAX`; the battery only on laptops, `GAP` after the
volume: the 14 px icon-set glyph `Icon::battery` in quarters, the bolt in place of the fill on
the charger, `accent` there, `warn` ≤ 20 % / `err` ≤ 10 % only when not charging; percent; the
draw `6.2W`; no power-profile mark, quick settings shows the profile) │ layout chip ·
[now-playing control] · bell. Cpu and mem sit in right-aligned slots as wide as their widest
value (`geom::slot_w`), so their digits never move a neighbour. In the network + volume
control the volume value and the battery percent hug their text (`geom::text_w`; they change
rarely, and what follows moves by a character when they gain or lose a digit; the row width
counts their real length, `geom::Parts::volume` / `battery`); the watts, which change every few
seconds, sit centred in a box of their common width (`geom::WATTS_CHARS`, `6.8W`; `12W` leaves
half a character on each side). Groups stand `GAP` apart, each text `ICON_GAP` from its glyph,
and the control's padding (`CONTROL_PAD_X`) is the same on both sides; `geom::row_width` / `row_gap` pick the widest gap at
which the row fits the block's maximum (`geom::BLOCK_MAX_W`; the network control clips, a VPN
shield that cannot fit is left out). The block is as wide as its content (it changes when an indicator appears or goes: VPN, now-playing, battery, its watts, and
when the volume or the battery percent gains or loses a digit).
The gap ladder is 12 / 8 / 6 / 5 (the 5 step is for the laptop row); the control's own
groups follow it down to 8 (`geom::control_gap`). When the row does not fit at 5, things go
one at a time (`geom::fit_row`): the VPN shield, the network text (the glyph still says it),
the watts, the battery percent (all of them are in quick settings). Without a player a laptop
keeps the watts in every network state, and the network text too unless the volume and the
percent are at their widest; the bell follows the
layout chip (or the now-playing control) at the row's gap and the block's border is that same gap behind it.
`ASHD_BAR_FIXTURE=worst|worst-desktop|worst-read|calm|volume` (nested session only; `worst-read` leaves the unread dot to real notifications, `calm` shows the narrowest readouts, `volume[:N]` only adds a sink) forces the widest value of every
readout for screenshots. The layout chip is the only keyboard-layout
indicator (the OSD has no layout popup). There is no system tray: the shell owns no
`org.kde.StatusNotifierWatcher` or host name, so applications see no tray and keep their windows
instead of hiding them "to the tray". The now-playing control (only while MPRIS has an active player: music glyph +
title, accent while playing; click → `Request::Media` anchored there, middle click
play/pause, wheel next/previous) takes what the rest of the row leaves (`geom::media_avail`,
`nowplaying::fit`): the title shrinks, then disappears, down to the glyph.

### Dock pins

The dock's pinned apps are the `dock` list of `shell.json` (NixOS: `ashd.dock.pinned`) until the user
edits them; then `<state>/dock.json` (`{ "pins": ["kitty", "firefox"] }`, desktop ids without
`.desktop`, a window app id for an app without a desktop entry) is the list, even when it is empty.
The first edit (dock menu or `ashd dock pin|unpin`) writes it as a copy of the Nix list plus the
change; `ashd dock reset` deletes it. Missing or corrupt file = the Nix list, never an error. Writes
are atomic (`state::write_atomic`). `ashd_tokens::dock_pins` is the file logic (shell and CLI);
`ashd_shell_core::dock_pins` holds the user list as a global, watches the state directory with
inotify (an `ashd dock` run or a hand edit shows in the dock at once, no signal, no restart) and
offers `pins(cx)` / `pin` / `unpin`. The dock panel (`ashd-panel-dock`) draws `dock_items(pins(cx), …)`
and opens `DockMenuPanel` (a `Modal`, no scrim, id `dock-menu`) on a right click of an app button:
one entry, "Pin to dock" (running, unpinned app) or "Unpin from dock" (pinned app), in the shared
`ashd_ui::menu` / `MenuItem` (sys-04 menu), centred above the button at the popups' `bar_h + POPUP_GAP`.
Unpinning a running app leaves it in the dock as a running app (`dock_items` order); the launcher
button and the mode switch have no menu.

### Dock window groups

Boards "Dock — several windows of one app" / "Dock — 40+ windows or tabs" (`ashd-panel-dock`:
`model`, `cycle`, `preview`, `thumbs`, `tooltip`; geometry and timing in `geom`). Indicator: one
4×2 segment per window (at most four, then a mono `+N`), the focused one 10 wide (14 when it is
the only window) in accent, fg on this desk, fg-muted at 65 % elsewhere; hidden scratchpad windows
are not counted (`DockItem::hidden`); a pinned app that is not running has no indicator and its
glyph in fg-muted. Click / wheel cycle the app's windows over an MRU snapshot (`cycle`: plain MRU
would flip between two), middle click opens a new window. Hovering a button 300 ms opens
`DockWindowsPanel` (`Modal`, no scrim, id `dock-windows`) for two or more windows, else the
`DockTooltipPanel` (passive, click-through: the bar surface is too short for a GPUI tooltip).
The preview draws cards up to five windows (176×110, the window's picture from niri's
`ScreenshotWindow { id }` with the fork's `copy_to_clipboard: false, notify: false`, written under
`$XDG_RUNTIME_DIR/ashd/dock-thumb-*.png`, decoded and deleted, retaken every 2 s while open) and a
searchable list from six on (fixed 380 px list, sticky desk headers, preview pane, tick + "Close N",
confirmation over ten). Browser tabs are not listed (no browser bridge). The modal covers the bar,
so it draws a transparent stand-in over the button (click, middle click, wheel, right click keep
working); leaving button and popup closes it after 200 ms; closed under the resting pointer it does
not reopen until the pointer leaves the button.

### Overview and canvas map

The overview is **niri's own** (the fork's: live windows, swipe, drag and drop, workspace labels;
`ASHD-FORK.md`, "Overview"). `ashd-panel-overview` puts a search surface over it and has the canvas
map; `follow`, `keys`, `search` and `model` are plain data, tested.

**Search surface** (`OverviewPanel`, `Modal` with `ModalInput::Hits`, id `overview`): a 420 px field at
the top centre with the keyboard, and under it up to six matches while searching. Everything outside
it goes to niri. niri decides when it is there: `follow::Follow` is fed a snapshot (`overview_open`,
the focused display, the shell's modal, a pending polkit request or the lock screen) after every
change and answers with one step.

- `overview_open` turns true: open on the focused display, in place of an ordinary modal. While a
  polkit dialog or the lock screen is up it waits, and appears when they are gone. False: close.
  Taking a swipe back does both within a moment. niri may even close and reopen it between two
  snapshots: `NiriState::overview_seq` counts the openings, and a new one starts with an empty query and
  gets its surface back.
- The focus moves to another display (`WorkspaceActivated { focused: true }`): reopen there, since niri
  gives exclusive keyboard only to surfaces of the active output. The query stays. The same when the
  display is unplugged.
- The surface is dismissed or replaced by another modal while niri's overview is open, or the user
  leaves it (Enter, Escape, `ashd overview --close`, the map): `CloseOverview`, once per opening, and
  never as an answer to niri closing it.

Keys are `keys::command`; they act on niri's active window, the surface has no selection of its own.
niri's built-in overview keys work only while no surface has the keyboard. Letters and digits go by
`key_char`, so `x` closes a window and `ч` on the same key searches. Digits and `x` are commands only
with an empty query. A held key repeats focus and column moves and typing, nothing that closes or sends
windows away. Actions go through one queue: `NiriHandle` runs them side by side.

Typing never closes or moves a window. Keys typed before the surface has the keyboard (70–100 ms) are
lost, so an `x` may be the rest of a word: while the field is **fresh** (`keys::fresh`) `x` and Shift+digit
type. Fresh is 300 ms (`keys::FRESH`, not a motion timing) from the moment the surface got the keyboard
(`observe_window_activation`; a surface taken back while it faded out may have it already) and from
Backspace or Escape emptying the query. Plain digits stay commands and Delete always closes.

| key | does |
|---|---|
| ←→ ↑↓ | niri's focus: columns, windows and workspaces |
| Shift+←→ · Shift+↑↓ | move the column · the window to the workspace above / below |
| Ctrl+←→ | the window to the monitor on that side |
| 1–9 · Shift+1–9 | focus workspace N · send the window there (not while fresh) |
| `x` (not while fresh), Delete | close the window |
| other characters, Backspace | the query: title, app or workspace name (`search::matches`) |
| Enter, a click on a match | the first match, that match: `FocusWindow` (+ `CanvasFlyToWindow` on a canvas), then `CloseOverview` |
| Escape | clear the query, then close |
| Tab | the canvas map |

Each change of the matches (typing, or windows that come, go and change their title) sends
`SetOverviewHighlight`, which dims the other windows. niri drops it when the overview closes.

`ashd overview` and `--find` send `ToggleOverview` / `OpenOverview` / `CloseOverview`; the surface follows.

**Canvas map** (`CanvasMapPanel`, `Modal` over the whole output on its own 97 % `bg`, id `canvas-map`;
Tab in the search surface, `ashd overview --map`; both close niri's overview first): the plane of one
canvas (the active window's, else the focused / shown one) fitted to the page, with groups (fly
targets: fit; the canvas regions plus automatic clusters of the windows in no region,
`model::groups`, 600 px), windows (`window_shots` pictures, the app's glyph until one arrives), the
viewport and the dotted jump trail; left: groups with direction, saved views 1–5, windows nearest
first. Tab goes to the overview, Escape closes. Flying (`nav::fly`): focus the canvas if it is not focused (niri's canvas actions act on the
focused workspace), `CanvasSetZoom`, read the view back (`Request::CanvasViews`), then
`CanvasPanTo` for the zoom niri took. Jumps (fly, group, view, fit) go into a 30-entry history
walked with `[` `]`. **Saved views** are `ashd_tokens::canvas_views` (`<state>/canvas-views.json`,
by workspace name, else `<output>/<number>`; centre + zoom), read on open, written in the
background; `Request::CanvasView` is answered while the map is closed, and `ashd canvas-view`
does the same locally without a shell.

**Edge hints** (`EdgeHintsPanel`, passive, id `canvas-edge-hints`): on a canvas, each group entirely
off screen gets a chip on the edge of the main area on the line from the centre towards it
(`hints::place`, stacked along the edge when they would overlap): rotated accent arrow, name, up
to four app glyphs, `windows · distance`; a click flies there. It follows the live view, steps
aside with the other canvas chrome (`common::suppressed`) and fades with `ModeFade`. The board's
"corner radar" is the existing minimap (bottom right, idle hide after 1.5 s), not a second panel.

## 12. Lock stack (no GPUI)

`ashd-gfx`: wgpu + vello renderer for sctk surfaces, `Text` (parley), icon parser for
`assets/icons/*.svg`. `ashd-lockui`: `LockUi` and the greeter UI (state machines + `Draw`),
glyphs from the icon set (lock, moon, reboot, power); offscreen renders via
`cargo run -p ashd-lockui --example render|render_greeter -- target-notes`. `ashd-lock`:
ext-session-lock-v1, one surface per output, PAM service `ashd-lock`, passwords only in
`Zeroizing` (debug builds refuse to run without `ASHD_NESTED=1`; `ASHD_LOCK_TEST_PASSWORD`
for the nested session). Authentication flow (`ashd-lock/src/flow.rs`, pure, unit-tested;
`pam.rs` runs it on a worker thread): the lock appearing starts no PAM transaction (an idle
or `ashd lock` lock usually finds the user still there, and an instant face match would
unlock it again); the hint line reads "Press any key to unlock". A transaction starts on the
first key (any key, still typed into the field), mouse button or tap off the footer buttons
(pointer motion, enter and scrolling never count), and on resume / lid opening (logind
`PrepareForSleep(false)`, the CLOCK_BOOTTIME − CLOCK_MONOTONIC gap for a resume signal
missed while the locker was starting, `LidClosed` polled; one report per resume, a wake
before `locked` is applied on `locked`), so password-less modules (pam_howdy, IR face)
run then. howdy's "Attempting face…" notice switches the UI to the face row ("Looking for
you…"); without it nothing changes (desktop: field, Enter, unlock). The first hidden prompt
blocks the worker until the field is submitted; a password submitted earlier is held and
answers it; an empty field is never sent; answers carry the transaction id. A face scan is
never repeated on its own: after a miss the prompt waits with the camera off; a click or
tap on the background, Escape on the empty field, a wake or the lid opening ask for one
more. A transaction that ends without prompting is restarted at most twice (1 s, 2 s), then
only on input; one that ran a face scan is not restarted. Wrong password: error path, then
a fresh transaction. The worker is detached (dies
with the process even while blocked); dropping its handle fails a blocked prompt.
`ASHD_LOCK_TEST_FACE=ok|fail|quick` (test-auth) fakes a face scan before the prompt.
`ashd-greeter`: greetd client with a look of its own (`ashd-lockui/src/greeter_draw.rs`,
boards `docs/design/pages/lumen-login*.html`; theme from `greeter.json`, not the system's).
Face sign-in (`greeter_face.rs`, `face` in `greeter.json`): `GreeterAction::Scan` opens a
conversation whose fields stay live while howdy looks, once after a boot, on a key after a
log out (`/run/ashd-greeter/signed-in`), for a new name, on a click on the avatar. greetd
runs PAM anew for every password attempt, so howdy only runs when the greeter left the user
name in `/run/ashd-greeter/scan` (a PAM rule consumes it). greetd cannot interrupt a scan:
events up to the worker's `Cancelled` belong to the cancelled conversation and are dropped,
a success included. `--demo-face ok|miss` plays a scan without greetd. The shell spawns `ashd-lock` through
niri on `Request::Lock` and on the power bridge's lock events.

## 13. Test harness and environment switches

`cargo xtask …` (`xtask/README.md`), Rust only:

- `nested start|env|run|stop|list|gc [--with-bus] [--niri-config F]`: headless sway → niri
  (`NIRI=<binary>`; the fork build for hidden workspaces / canvas) in `/tmp/ashd-nested.*`,
  environment scrubbed (no live Wayland/X11/niri/bus/pulse), `source "$root/env"`.
- `shot [--root]`, `shot-check --theme ash|…|all [--niri-config F]` (status geometry + exact
  token pixels per theme), `smoke [--niri-config F] [--include-lock]` (every CLI request incl.
  calendar, media, theme pick, screenshot, record toggle, overview / canvas map / canvas-view,
  scratch hide/show on a client window; asserts no panic in the shell log), `ci [--fast] [--niri-config F]` (check, clippy
  -D warnings, test, build, shot-check all themes, smoke; summary table).
- `dock-menu [--evidence DIR]`: right-click pin / unpin menu and `ashd dock` against a running shell, real pointer (virtual pointer on the parent) and keys, own state dir (`xtask/README.md`).
- `dock-preview [--evidence DIR]`: the dock's window groups (indicator, hover preview cards and list, cycling) with real pointer and keys (`xtask/README.md`).
- `motion [--scale 10] [--only NAME] [--reduce-motion]`: slow-motion burst screenshots of every
  modal and the scratchpad opening and closing (frames must exist between the end states, the
  settled pictures must be identical, open-close-open must settle open, close-open-close closed)
  and three idle seconds that must draw no frame (`ASHD_FRAME_LOG`).
- CI recipe (build the fork first: `nix build .#niri`): `NIRI=$PWD/../result/bin/niri cargo xtask ci
  --niri-config crates/panels/scratchpad/tests/assets/nested-niri-scratch.kdl`.

| variable | effect |
|---|---|
| `ASHD_NESTED=1` | nested session: debug `ashd-lock` may run, brightness/nightlight fakes allowed, polkit mock allowed |
| `ASHD_FAKE_POWER=1` | logind / power panels log instead of suspend/reboot/power-off/logout; theme reload off |
| `ASHD_NO_RELOAD=1` | theme changes never signal kitty / niri |
| `ASHD_STATE_DIR`, `ASHD_ETC_DIR`, `ASHD_SOCKET` | state dir, `/etc/ashd` replacement, IPC socket |
| `ASHD_NET_MOCK=<scenario>` | network service serves a canned state (`connected`, `nm`, `wifi`, `wifi-few`, `wifi-many`, `wifi-disconnected`, `wifi-off`, `limited`, …: `mock::SCENARIOS`); Disconnect/Connect raise link events |
| `ASHD_BT_MOCK=<scenario>` | canned Bluetooth state |
| `ASHD_FAKE_BRIGHTNESS=n`, `ASHD_FAKE_NIGHTLIGHT=1` | fake displays / gamma (with `ASHD_NESTED=1`) |
| `ASHD_POLKIT_AGENT=ashd`, `ASHD_POLKIT_BUS`, `ASHD_POLKIT_HELPER` | polkit agent on / mock bus + helper (`polkit_mock` example) |
| `ASHD_BAR_FIXTURE=worst\|worst-desktop\|worst-read\|calm\|volume` | the bar shows its widest value in every readout (`volume[:N]`: only a sink at 62 % or N %, the rest real; needs `ASHD_NESTED=1`) |
| `ASHD_POWER_SUPPLY_ROOT=<dir>`, `ASHD_POWER_RAPL=<file>` | sysinfo reads fake supplies (same files as `/sys/class/power_supply`) / a RAPL JSON instead of `/run/ashd-power/rapl.json` |
| `ASHD_SOUND_POWER_PLUG=<file>`, `ASHD_SOUND_POWER_UNPLUG=<file>` | the sounds played when the charger is plugged in / pulled out while the machine is awake (`ashd-shell-core/src/sounds.rs`), instead of the freedesktop theme's `power-plug.oga` / `power-unplug.oga` from `$XDG_DATA_DIRS`; empty or `off` plays nothing. Played with `pw-play` through niri; never in a nested session |
| `ASHD_POWER_PROFILES_MOCK=<active>[,held][,degraded][,two]` \| `absent` | canned power-profiles-daemon state, switching works in memory |
| `ASHD_QS_VIEW=battery\|wifi\|wifi-end` | quick settings opens at the Battery view / with the Wi-Fi list open / open and scrolled to its end (needs `ASHD_NESTED=1`; screenshots) |
| `ASHD_FM_BIN`, `ASHD_LOCK_BIN`, `ASHD_TERMINAL`, `ASHD_KEYBINDS`, `ASHD_ICON_THEME`, `ASHD_SEARCH_URL`, `ASHD_CLIPBOARD_PRIMARY` | binaries / config overrides |
| `ASHD_REDUCE_MOTION=1` | reduce motion (also `"reduceMotion": true` in `shell.json`; the variable wins) |
| `ASHD_MOTION_SCALE=N` | test aid: every tween / spring N× slower (`cargo xtask motion`) |
| `ASHD_FRAME_LOG=1` | log frames drawn per second per surface kind (`frames/s bar=0 rail=0 …`); a settled desktop reads zeros |
