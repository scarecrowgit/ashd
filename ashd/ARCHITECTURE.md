# ashd — architecture (as built)

ashd is a Linux desktop shell in Rust on [GPUI](https://github.com/zed-industries/zed)
(git, pinned), drawn as **wlr-layer-shell surfaces** on the ashd fork of niri (branch
`ashd`), deployed by the NixOS flake (`../flake.nix`, `../packages/ashd`). Visual reference:
the Lumen boards (their values live in `tokens/tokens.json` and `ashd-tokens`' `metrics`/`motion`;
Ash has the same layout with its own palette, its accent where Lumen has the spectrum, no glow).
The older mockups in `docs/design` (not part of the public repository) are history for the shell. GPUI specifics, the pinned rev and the gotchas that cost time (G1–G8):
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
| `crates/ashd-tokens` | ashd-tokens | tokens.json → `Tokens`; `metrics`, `motion`, `render` (generated theme files), `state` (theme persistence, `apply_selected`), `dock_pins` (the user's dock pins, `dock.json`), `canvas_views` (saved canvas views 1–5, `canvas-views.json`), `app_glyphs` (which app ids get which line glyph: one table for the dock, the launcher, notifications, and niri's switcher and overview) |
| `crates/ashd-ui` | ashd-ui | GPUI kit: `Theme` global + crossfade, components, `TextInput`, `icons`, `anim`, `Assets` |
| `crates/ashd-ipc` | ashd-ipc | CLI ↔ shell protocol (§7), `Client`, `Server` |
| `crates/ashd-niri` | ashd-niri | niri event-stream reducer `NiriState`, `NiriHandle`, strip / canvas helpers, live views, blocking helpers (§9) |
| `crates/ashd-theme` | ashd-theme | the one theme-apply sequence + "apply to" consumers + `ashd fm` argv (§8) |
| `crates/ashd-shell-core` | ashd-shell-core | `Shell`, `Panel`, surfaces, overlay host, named anchors, IPC dispatch, service bridges, notices, power bridge (§11) |
| `crates/ashd-shell` | ashd-shell | `main.rs` registers 32 panels (31 in each design); `examples/spike.rs` (M0 gate) |
| `crates/ashd-cli` | ashd-cli (bin `ashd`) | clap CLI (§7) |
| `crates/services/<x>` | ashd-svc-<x> | §10 |
| `crates/panels/<x>` | ashd-panel-<x> | rail, bar (+ now-playing), dock, launcher, toasts, osd, quick_settings, session, scratchpad, canvas_hud, empty_desk (Lumen only), strip_header (Classic only), minimap, calendar, media, clipboard, cheatsheet, notification_center, screenshot, polkit_dialog, battery, theme_switcher, overview (+ canvas edge hints) |
| `crates/ashd-gfx`, `ashd-lockui`, `ashd-lock`, `ashd-greeter` | | lock screen and greetd greeter (no GPUI: ext-session-lock surfaces cannot be GPUI windows) |
| `vendor/niri-ipc` | niri-ipc | vendored copy of the fork's IPC crate (§9) |
| `xtask` | xtask | the test harness (§13) |
| `tokens/tokens.json`, `assets/icons/**/*.svg` | | design tokens, icons (both embedded) |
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
pub struct Roles { strong, subtle, line_2, line_3, code, control_off, control_knob, now_muted: Rgba }
pub struct Tokens { name, colors, roles, fonts: Fonts { sans, mono }, radius: Radii { panel, window, control }, shape: Shape }
pub enum Design { Classic /* before Lumen: ash */, Lumen }   // ThemeName::design(); a required field of the theme's shape
pub struct Shape { design: Design, layout: LayoutVariant /* Attached|Floating */, gap, rail: RailVariant /* Num|Thumb|Pill */, rail_width,
                   dock_height, default_mode: WindowMode /* Scroll|Canvas */ }
pub fn tokens(ThemeName) -> &'static Tokens;  pub fn shared() -> &'static Shared;  pub const TOKENS_JSON: &str;
```

- `metrics`: px of the boards, by what they measure: `radius`, `text`, `popup` (`LEFT 76`, `GAP 12`,
  `LAUNCHER_W 680`, `OSD_W/H 300/56`, …), `bar` (`DOCK_BUTTON_W 42`, `WORKSPACE_H 44`, …), `control`,
  `light`; plus `RAIL_W 64`, `BAR_H 52`, `SCRATCH_W 340`, `STRIP_GAP 12` and the sizes of the older kit.
- `metrics::strict`, `metrics::radius`: how strict Lumen's small elements are, `strict::level()` 0 to 2, from
  `ASHD_STRICT` read once at start, 2 unless it says otherwise. 0 is the mock. The level picks the corner radii
  (`radius::popup()`, `control()`, `row()`, `key()`, `toggle()`, `round(d)`, `node(d)`, …; `radius::by([a, b, c])`
  for a number of a panel's own) and the drawings (`assets/icons/level-0/`, `level-1/`; `assets/icons/*.svg` is
  level 2; the owner's six app marks have one file for all). niri's keycaps, glyphs and their line ends in the
  switcher and the overview follow it through the theme fragment (`render::niri_app_icons`). Classic never asks
  for it.
- `metrics::classic`: what only the Classic design measures.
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
| a surface that is shown in one mode and not in the other (the minimap, edge hints) | `canvas_hud::common::ModeFade<T>`: 280 ms out-cubic; keeps the last model so the leaving surface draws from a snapshot and tells the host to drop the passive overlay when the exit is over |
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
    Bluetooth { op } /* quick settings on its Bluetooth page */, Cheatsheet { op }, ThemeSwitcher { op }, Media { op },
    NotificationCount,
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
pub enum Response { Ok, Pong { version, protocol, pid }, Theme(ThemeName), Status(ShellStatus), NotificationCount { count, dnd }, Error(String) }
pub struct ShellStatus { version, theme, niri_connected, modal: Option<String>, surfaces: Vec<SurfaceStatus { kind, output, width, height }> }
pub fn socket_path() -> PathBuf;  pub fn request(&Request) -> Result<Response, IpcError>;  Client, Server, Incoming
```

### CLI (`ashd`; exit 0 ok / 1 error / 2 shell not running)

| command | does |
|---|---|
| `ashd launcher [--mode calc\|files\|run\|emoji\|web] [--open\|--close]` | `Launcher` |
| `ashd clipboard \| notifications \| quick-settings \| bluetooth \| calendar \| session \| cheatsheet [--open\|--close]` | the panel's toggle |
| `ashd media [--open\|--close]` · `ashd media play-pause\|next\|previous\|stop` | `Media` · `MediaControl` |
| `ashd screenshot [--region\|--window\|--output] [--record]` · `ashd record stop\|toggle` | `Screenshot` · `Record` |
| `ashd osd volume <+N\|-N\|mute>` · `osd mic-mute` · `osd brightness <±N>` | `Osd` (wpctl fallback without a shell) |
| `ashd caffeine on\|off\|toggle\|status [--lid]` | `Caffeine`: "Stay awake", logind's inhibitors held by the shell (`services/logind/awake.rs`); `--lid` also with the lid closed |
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

**Stay awake** (the pick `Off | On | Lid` in its row of quick settings, `ashd caffeine`): while it is on the shell holds logind's `sleep:idle`
inhibitor and its own idle steps (dim, lock, sleep) stand still. "Lid" holds
`handle-lid-switch` besides, so closing the lid changes nothing, on battery and docked too. The user's own
Suspend still works: the locks are let go for it and taken again after. The choice lasts until the next boot
or login; a shell that starts again in the same boot takes all of it again or, refused, is off with the
reason in the row, never something in between. The locks live through a restart of the shell in systemd's fd store (`FileDescriptorStoreMax`,
`services/logind/fdstore.rs`). Two limits: the very first switch to a build with this is not covered, since
the shell running then has no store yet; and with the lid closed in this mode the session stays unlocked.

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
shell, `Request::Theme(Set)` from the CLI. A theme that is only tried on (the theme switcher) goes to
niri alone: `preview(name, Turn::take())` writes `generated/niri.kdl` and reloads niri, nothing else; the
shell calls `restore_kept` at its start, for the case that the last one ended meanwhile. `<state>` = `$ASHD_STATE_DIR`, else
`$XDG_STATE_HOME/ashd` (`~/.local/state/ashd`):

| file | consumer | the NixOS side must |
|---|---|---|
| `theme` | ashd-shell | — (`/etc/ashd/theme` is the default before the first switch) |
| `generated/kitty.conf` | kitty | `include ~/.local/state/ashd/generated/kitty.conf` (colours, cursor, selection, borders, flat tab bar on top, `color0..15`: board det-14; kitty.nix keeps no colours of its own) |
| `generated/starship-palette.toml` | starship | palette table only (if you assemble the config yourself) |
| `generated/starship.toml` | starship | `STARSHIP_CONFIG=~/.local/state/ashd/generated/starship.toml` (= `/etc/ashd/starship-base.toml` + `palette = "ashd"` + the table) |
| `generated/nvim.lua` | nvim | nothing to wire: `modules/apps/neovim/config` (`lua/ashd`, `colors/ashd-*.lua`, `lua/lualine/themes/ashd.lua`) `dofile`s it. Data only: `return { current = "ash", themes = { ash = { bg = …, ansi = { … } }, … } }` with the palette of every theme; a running nvim watches the file and recolours itself (`require("ashd").watch()`) |
| `generated/gtk.css` | GTK 3/4 | `@import url("file://…/generated/gtk.css");` in `gtk-3.0/gtk.css`, `gtk-4.0/gtk.css` |
| `generated/niri.kdl` | niri | `include "~/.local/state/ashd/generated/niri.kdl"` (the light on the focused window: `focus-frame` with its glow, `focus-beam` always `off`; gaps, radius, canvas look, the switcher's `band`, `overview { rows }`, the cursor theme). `render::NIRI_FOCUS_LIGHT` is the switch for the blocks that only the fork's current niri knows: an older one rejects the whole file and keeps the config it has, so after an update that crosses this line log out and in |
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
                  refresh_outputs();                               // a changed mode or scale has no event in niri: the shell asks when GPUI's display list changes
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
moves), `desk(id)` / `desk_number(id)` give a fullscreen workspace's origin (what the bar and
the launcher rows show), `fullscreen_window(id)`, `is_fullscreen_workspace`.
Empty workspaces in the middle of the list (`create-workspaces-by-index`) are ordinary desks.
The rail draws a fullscreen workspace as a compact **app entry** under its origin desk
(`RailKind::Fullscreen`, `geom::FS_H`: the window's app icon, a 1 px elbow to the desk above,
the active marker shorter), never as a numbered desk; its flyout shows the window and one action,
*Leave fullscreen*. **The shell never reacts to fullscreen with the bar or the rail**: they are
Top-layer surfaces, the compositor covers them over a fullscreen window and slides them in on an
edge dwell (`edge-reveal`), so they always render their real content. Only the passive overlay
chrome that lives on the *overlay* layer and would sit on top of the window (minimap,
edge hints: `canvas_hud::common::suppressed`, via `frame::is_fullscreen`) steps aside, with
the usual `ModeFade`; the OSD and toasts stay (an OSD over a video is wanted). The same
chrome is away while niri's overview is open, and does not come back over a modal opened from there
(the canvas map, the launcher): its new surface would lie on top of the modal's. Under a modal that
stays open when the theme changes the design there is room for it (`ShellHandle::room_below_modal`).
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
| bar | `ashd-bar` | Top | L\|R\|B, h = `t.bar_h` | `bar_h + gap` | 0 / gap / gap / gap (t r b l); attached: left `-rail_w`, back over the rail's zone | None | always, created **after the rail** (floating: before it) |
| rail | `ashd-rail` | Top | T\|B\|L, w = `t.rail_w` | `rail_w + gap` | gap top/left, 0 bottom | None | always; attached: as high as the output, the bar lies over its lower end, so it is whole when it comes up alone over a fullscreen window |
| scratchpad (attached) | `ashd-scratchpad` | **Overlay** (above a fullscreen window) | T\|B\|R, w = `SCRATCH_W` | `SCRATCH_W` | — | OnDemand | while `scratch_visible` |
| scratchpad (floating) | `ashd-scratchpad` | **Overlay** | T\|B\|R | **-1** (full height, ignores the bar) | gap t/r/b | OnDemand | while `scratch_visible` |
| scratchpad-zone (floating) | `ashd-scratchpad-zone` | Top | T\|B\|R, 1 px, empty input region | `SCRATCH_W + 2·gap` | — | None | with the floating scratchpad |
| desk | `ashd-desk` | **Bottom** (under the windows) | all | -1 | — | None | while a `Placement::Desk` panel `is_live` |
| overlay-passive | `ashd-overlay-passive` | Overlay | all | -1 | — | None | while a passive panel `is_live` |
| overlay-modal | `ashd-overlay-modal` | Overlay | all | -1 | — | Exclusive | while a modal is open (+ linger, below) |

Zones as niri applies them: the reserved strip is `exclusive_zone + margin` on the anchored
edge; surfaces created later lay out inside what is left, hence the creation order. Attached
themes (Ash, Lumen: the same shape) have no margins. A theme switch that changes the frame
`ShapeKey` (layout, gap, rail width, bar height; not between the built-in themes) recreates
bar/rail/scratchpad; everything else is a re-render (300 ms crossfade). The bar
(`frame::bar_row`) has three groups at their natural width: the status block at the left edge, the dock in
the middle of the output, the end group at the right edge. Where the centred dock would reach into the
status block it starts 24 px after it (`frame::dock_left`); `frame::bar_fit(display).room()` tells the
status block how wide it may be before that happens. Every surface root also carries
`pointer_exit_reset()` (sticky-hover fix, GPUI-NOTES G8). `layer_options(kind, &DisplayInfo,
&Theme)` is public. Displays map to niri outputs by `output_uuid(name)` (GPUI's v5 uuid).

### Panel contract

```rust
pub struct PanelId(pub &'static str);
pub enum Slot { Rail, BarStart, BarCenter, BarEnd, Scratchpad }
pub enum Placement { Frame(Slot), Passive, Desk /* under the windows */, Modal(ModalStyle) }
pub struct ModalStyle { scrim: bool, input: ModalInput }                 // consts SCRIM, PLAIN: input Full
pub enum ModalInput { Full, Hits }                                       // Hits: input only inside hit_area(..)
pub type ModalAnchor = Bounds<Pixels>;                                   // output-local px
pub trait Panel: Render + Sized + 'static {
    const ID: PanelId;  const PLACEMENT: Placement;
    const ANCHORS: &'static [&'static str] = &[];                        // named anchors a popup grows from
    const RANK: ModalRank = ModalRank::Popup;                            // Popup, Request, Alarm: who waits for whom
    const DESIGNS: &'static [Design] = &Design::ALL;                      // one of the two: built and dropped with it
    const CLASSIC_STYLE: Option<ModalStyle> = None;                      // modal: another scrim in Classic
    const KEEPS_DESIGN: bool = false;                                    // modal: open through a switch, unchanged
    fn on_design(&mut self, Design, Option<&mut Window>, &mut Context<Self>) {}  // the shell is in another design now
    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self;
    fn on_request(&mut self, &Request, &mut Context<Self>) -> Option<Response> { None }
    fn is_live(&self, &App) -> bool { false }                            // passive panels
    fn on_open(&mut self, &mut Window, &mut Context<Self>) {}            // modal: focus inputs
    fn still_wanted(&self, &App) -> bool { true }                        // ranked modals: asked before it comes back
    fn on_escape(&mut self, &mut Window, &mut Context<Self>) -> bool { false }   // modal: true = used up, stay open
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

### Two designs

A theme says in which layout the shell is drawn: `shape.design` in `tokens.json`, `Design::Classic` (the
shell before Lumen: `ash`) or `Design::Lumen`. Nothing asks for a theme's name.

- **One panel, two faces.** The panel entity, its model, services, requests and timers exist once.
  `render` branches on `ashd_ui::design(cx)`: `render_classic` in the crate's `src/classic/`,
  `render_lumen` beside the panel. A behaviour is fixed in the shared part; a fix of a view says in its
  commit whether the other face has the same fault.
- A panel that exists in one design only says so in `Panel::DESIGNS` (`strip-header`: Classic,
  `empty-desk`: Lumen). It is built when its design comes on and dropped when it goes.
- `Panel::CLASSIC_STYLE`: a scrim or none where Classic differs (launcher, session menu).
- **The switch** (`surfaces::sync_design`) happens once, in the middle of the crossfade. No layer
  surface is recreated. Colours and the fill of rail and bar (`Theme::ground`, `Theme::edge`) glide; the
  contents of the panels go out in 150 ms and come back in 150 ms (`Theme::content`, applied by the
  surfaces with `ashd_ui::faced`), so the layout changes while it cannot be seen.
- What is open: a popup closes; a request or an alarm changes its face (`on_design`, then `on_open`); the
  theme switcher and quick settings, where a theme is picked, keep the design they were opened in
  (`KEEPS_DESIGN`); toasts, the OSD and the scratchpad
  go on. While the capture overlay is open the theme waits (`ashd_ui::theme::hold_theme`).
- Classic has its own measures (`metrics::classic`) and drawings (`assets/icons/classic/`): changing
  Lumen's does not touch it.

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
  its scrim (180 ms and an 8 px rise for every popup and dialog; it leaves by fading, 120 ms) and **stays alive while it leaves**: dismissing it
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

- **Passive** (toasts, OSD, rail flyout, minimap, canvas edge hints, screenshot HUD):
  each passive panel draws over the whole output; pointer input only inside
  `hit_area(..)`s (union applied every frame with `set_input_region`), click-through
  elsewhere. The surface exists while any passive panel of the display is live; call
  `refresh_overlays` when that flips outside an IPC request (the surface goes after the frame being
  drawn: GPUI still looks for the window at its end). Both overlays are on the Overlay
  layer, stacked in creation order, so a passive surface created before a modal sits under
  it. Quick settings, the theme switcher, requests and alarms stay open through a change of design, so
  they get one, empty if need be, before their own (`overlay::holds_passive`). Toasts stand aside while a popup is open (their time stands still, except under the
  notification centre, which lists them) and come back when it closes; they stay over the overview; network/link notices are compact 340 px toasts (`network.*`).
  At most `MAX_CARDS` (2) ordinary cards are up; a newer one folds the oldest into the
  **tail** row above them ("15 more"), so nothing waits
  for a slot and a burst (resume, unlock) is one row instead of minutes of cards. Critical
  cards are outside the limit. The tail waits while timed cards are up, then lingers 6 s
  (hover pauses); when it goes, or is closed, what it summed up is expired like timed-out
  cards (still in the centre). Clicking it opens the centre. The capture's "saved" card and the
  toasts share one stack (`corner::{seat, lift}`). Over a fullscreen window the bar and the rail are out of
  sight: the stack then stands 12 px from the corner of the screen, the OSD and the capture's countdown at
  its lower edge, and they make room when a panel slides in (`edges.rs`: niri does not report a reveal,
  the pointer entering a covered panel is one; `edges::sight`, `ShellHandle::passive_place`).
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
- **The keyboard stays in the modal** (`keyboard.rs`): after every frame the host checks that what has the
  focus was drawn. A control that took itself off the screen ("Disconnect", "Forget") would take the
  keyboard with it, and Escape would be dead; the focus goes back to what the panel focused first, else
  to the surface. Panels need no guard of their own; `cargo xtask keyboard` checks them all.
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
  `session`). `open_modal(id, None, …)` resolves, in order: the
  explicit anchor, the anchor of the `ShellHandle::request` being dispatched (a click), then
  the panel's `ANCHORS` on the target display (keybind / CLI).
  `ShellHandle::popup_place(Spot, width)` says where a popup stands: left 76 or right 12, 12 px
  above the bar, or centred over a button (dock). The scrim is 62 %.
- **Lost connection**: after a fatal Wayland error GPUI calls the dead connection again for ever.
  `ashd-shell/src/lost.rs` sees the burst of errors in the shell's own log and exits with 1; the
  service starts it again.

### Bar and rail

Two panels stand around the dock. **The status block** measures its texts and picks the fullest form
that fits `frame::bar_fit().room()` (`geom::fit`): time, date, cpu, mem, network, volume, battery,
headphones, layout, what is playing, unread count. Its controls have no plate: they turn white over
180 ms, and an open popup puts a 1 px line of light on the bar's top edge. **The end group** holds one
model of the active workspace (strip with its column map, `colmap`; canvas; fullscreen) and redraws only
when that changes; it also has the running recording (shell-core `recording`; a click stops it), the
number of hidden windows and the session button. **The rail** lists every workspace including the spare
one and scrolls when there are more than fit; one 2×20 tick on its hairline marks the current one.

There is no system tray: the shell owns no `org.kde.StatusNotifierWatcher` or host name, so applications
keep their windows instead of hiding them "to the tray".

### Panels, in short

- **Launcher**: one column of rows of three kinds: line, answer, output. The calculator's answer and a
  command's output are row 0, so selection, scrolling and the lit thread (`model::thread_to`) treat them
  alike. The output shows its last 5 lines; "Stop" ends the process group and keeps the output, closing
  the launcher or editing the line also ends it.
- **Quick settings**: a list and six pages (`Page`). Leaving a page stops its fast sampling and device
  search. The network service keeps ten minutes of throughput at all times.
- **Notifications**: the service owns do-not-disturb and its schedule (weekdays, from, to;
  `NotificationsState::dnd_line` is its sentence). It checks the clock once a minute, only while the
  schedule is on. A window over midnight belongs to its start day; a manual switch is left alone until the
  next window opens. The centre's crate stores `dnd-schedule.json` (old files without days mean every
  day). `needs_you_now()` is critical urgency or a `*.critical` category: a white card without timeout,
  shown despite do-not-disturb. "Reply" on a toast opens the centre on that note (`notes::open_on`).
- **Scratchpad**: its own focus handle and key handler. Arrows walk the items, Tab the links and the
  command row, a typed character starts a command; Escape takes back one thing at a time, then closes. It
  rescans screenshots when a new image reaches the clipboard, because niri's event comes before the file
  exists.
- **Capture** writes shell-core's `recording` state; its own `Hud` holds only the countdown and the card.
- **Calendar**: the picked day and the shown month are separate; it redraws once a minute while open;
  `ics` reads `LOCATION`. **Media**: `Player.shuffle` / `repeat` are `None` where the player has no such
  property.
- **Theme switcher**: trying a theme calls `set_theme` only, keeping it runs `ashd_theme::apply`.
- **Battery**: `low.rs` posts one notice at 10 % and one at 3 % per discharge; the countdown card opens
  at 5 % (rank `Alarm`, above).
- **Empty desk**: the first `Placement::Desk` panel, live on an empty strip while the overview is closed.
- **Switcher** (Super+Tab): niri's own, a band across the screen. Its look, icons and key hints come from the generated `niri.kdl`,
  its binds from `binds.nix`; the hints are text and must be changed together with the binds.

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
"New window", "Pin to the dock" or "Unpin from the dock", "Close N windows", centred above the button.
Unpinning a running app leaves it in the dock as a running app (`dock_items` order). There
is no launcher button (its key opens it). Apps that do not fit stand behind a last "…" button with a list
(`overflow.rs`), which carries the mark of a hidden running or focused app.

### Dock window groups

One row of 42 px buttons without plates (boards DockStates, DockPeek). `model.rs` holds the marks, the age
groups and a snapshot of the window order taken when the popup opens, so nothing moves while it is open;
`preview.rs` draws cards (2 to 5 windows) or the list (6 and more), `menu.rs` the button's menu and the row
style it shares with the list's row menu, `binds.rs` the tooltip's key, `cycle` click and wheel over an
MRU snapshot (plain MRU would flip between two). A glyph's brightness is the state: subtle idle, code
running, strong focused, hovered or open. One mark per window up to four, the focused one 16 px in the
spectrum (Ash: the accent); from five windows one mark and the total; hidden scratchpad windows are not
counted (`DockItem::hidden`). Hovering a button 300 ms opens `DockWindowsPanel` (`Modal`, no scrim, id
`dock-windows`) for two or more windows, else the `DockTooltipPanel` (passive). It opens on the previously
used window, so hover and Enter switch like Alt+Tab. Pictures come from niri's `ScreenshotWindow { id }`
with the fork's `copy_to_clipboard: false, notify: false`, written under `$XDG_RUNTIME_DIR/ashd/`, decoded
and deleted. The modal covers the bar, so it draws a transparent stand-in over the button (click, middle
click, wheel, right click keep working); leaving button and popup closes it after 200 ms; closed under the
resting pointer it does not reopen until the pointer leaves the button.

### Overview and canvas map

The overview is **niri's own** (the fork's: live windows, swipe, drag and drop), drawn in rows: all strips
of all workspaces at one scale on the plain background, with captions, numbers and the light on the aimed
window (`ASHD-FORK.md`, "Overview in rows"; the generated `overview { rows { … } }`). `ashd-panel-overview` puts a search surface over it and has the canvas
map; `follow`, `keys`, `search` and `model` are plain data, tested.

**Search surface** (`OverviewPanel`, `Modal` with `ModalInput::Hits`, id `overview`): one search line
along the top with the keyboard (`view::ask`, the map has the same), and the key hints above the bar, which
step aside while a toast stands in their corner (`aside`). Everything outside it goes to niri. (Under a niri
that does not draw rows, `NiriState::overview_rows` false, up to six matches are listed under the line.) niri decides when it is there: `follow::Follow` is fed a snapshot (`overview_open`,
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

Keys are `keys::command`, then `keys::in_rows`: niri keeps the choice, its **aim** (`NiriState::overview_aim`,
event `OverviewAimChanged`): the first match in reading order while searching, moved by the arrows
(`MoveOverviewAim`) and by the pointer. What is lit is what Enter goes to (`ConfirmOverview`) and Delete closes;
with a query and no match there is no aim, and those keys do nothing.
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
| ←→ ↑↓ | the aim, with a query and without |
| Shift+←→ · Shift+↑↓ | move the column · the window to the workspace above / below |
| Ctrl+←→ | the window to the monitor on that side |
| 1–9 · Shift+1–9 | focus workspace N · send the window there (not while fresh) |
| `x` (not while fresh), Delete | close the window |
| other characters, Backspace | the query: title, app or workspace name (`search::matches`) |
| Enter | the aimed window: `ConfirmOverview` (+ `CanvasFlyToWindow` after a search); a click on a window is niri's |
| Escape | clear the query, then close |
| Tab | the canvas map |

Each change of the matches (typing, or windows that come, go and change their title) sends
`SetOverviewHighlight` with the query, which dims the other windows and underlines the match in the captions;
after a change that was not typed the aim is put back (`search::kept_aim`). niri drops it when the overview closes.

`ashd overview` and `--find` send `ToggleOverview` / `OpenOverview` / `CloseOverview`; the surface follows.

**Canvas map** (`CanvasMapPanel`, a `ModalInput::Hits` modal over the main area, id `canvas-map`; Tab in the
search surface, `ashd overview --map`; both close niri's overview first): the plane of one canvas fitted to
the page, with groups (fly targets: fit; the canvas regions plus automatic clusters of the windows in no
region, `model::groups`, 600 px), windows as tiles (icon and title, no pictures), the viewport and the
dotted jump trail; at the right the saved views 1–5. It follows the focused workspace, or closes when that is
not a canvas. Keys are in `map_keys.rs`: letters search, digits and `+ - [ ] p` are commands only while the
query is empty. On outputs narrower than 1920 the space right of the views shrinks first. `canvas-hud` only
answers `Request::Canvas` and has no surface; the minimap (224×126) shows
the whole canvas, windows, regions and the view, with the middle of the view and the zoom in a line under it.
Flying (`nav::fly`): focus the canvas if it is not focused (niri's canvas actions act on the
focused workspace), `CanvasSetZoom`, read the view back (`Request::CanvasViews`), then
`CanvasPanTo` for the zoom niri took. Jumps (fly, group, view, fit) go into a 30-entry history
walked with `[` `]`. **Saved views** are `ashd_tokens::canvas_views` (`<state>/canvas-views.json`,
by workspace name, else `<output>/<number>`; centre + zoom), read on open, written in the
background; `Request::CanvasView` is answered while the map is closed, and `ashd canvas-view`
does the same locally without a shell.

**Edge hints** (`EdgeHintsPanel`, passive, id `canvas-edge-hints`): on a canvas, each group entirely
off screen gets a chip on the edge of the main area on the line from the centre towards it
(`hints::place`, stacked along the edge when they would overlap): rotated arrow, name, up
to four app glyphs, `windows · distance`; a click flies there. It follows the live view, steps
aside with the other canvas chrome (`common::suppressed`) and fades with `ModeFade`. The board's
"corner radar" is the existing minimap (bottom right, idle hide after 1.5 s), not a second panel.

## 12. Lock stack (no GPUI)

`ashd-gfx`: wgpu + vello renderer for sctk surfaces, `Text` (parley), icon parser for
`assets/icons/*.svg`. `ashd-lockui`: `LockUi` and the greeter UI (state machines + `Draw`),
both screens from shared pieces: `gate` (field, line, status text), `foot`, `motion` (all clocks,
compared frame by frame) and `layout` (board numbers). `Spot` names everything clickable. Whether the gate
is visible is display state on top of `Phase` and never affects authentication. The foot row's
notification count is asked from the shell every 5 s (`Request::NotificationCount`, never a text).
Offscreen renders via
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
run then. howdy's "Attempting face…" notice changes the status line ("Looking for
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
- `keyboard`: Escape works in every popup after each of its controls was pressed, real keys.
- `design-switch [--only PART]`: the theme switches a running shell between the two designs and back, against freshly started shells (`xtask/README.md`).
- `dock-menu [--evidence DIR]`: right-click pin / unpin menu and `ashd dock` against a running shell, real pointer (virtual pointer on the parent) and keys, own state dir (`xtask/README.md`).
- `dock-preview [--evidence DIR]`: the dock's window groups (indicator, hover preview cards and list, cycling) with real pointer and keys (`xtask/README.md`).
- `motion [--scale 10] [--only NAME] [--reduce-motion]`: slow-motion burst screenshots of every
  modal and the scratchpad opening and closing (frames must exist between the end states, the
  settled pictures must be identical, open-close-open must settle open, close-open-close closed),
  the bar, the rail, the dock, toasts, the OSD and the canvas switch,
  and three idle seconds that must draw no frame (`ASHD_FRAME_LOG`).
- Test windows are kitty running nothing (`util::STAND_IN`), never the user's shell: keys meant for
  ashd-shell must not land on a prompt.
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
| `ASHD_BAR_FIXTURE=worst\|worst-desktop\|worst-read\|calm\|volume\|board\|board-laptop\|board-low` | the bar shows its widest value in every readout (`volume[:N]`: only a sink at 62 % or N %, the rest real; `board*`: the figures of the boards; needs `ASHD_NESTED=1`) |
| `ASHD_POWER_SUPPLY_ROOT=<dir>`, `ASHD_POWER_RAPL=<file>` | sysinfo reads fake supplies (same files as `/sys/class/power_supply`) / a RAPL JSON instead of `/run/ashd-power/rapl.json` |
| `ASHD_SOUND_POWER_PLUG=<file>`, `ASHD_SOUND_POWER_UNPLUG=<file>` | the sounds played when the charger is plugged in / pulled out while the machine is awake (`ashd-shell-core/src/sounds.rs`), instead of the freedesktop theme's `power-plug.oga` / `power-unplug.oga` from `$XDG_DATA_DIRS`; empty or `off` plays nothing. Played with `pw-play` through niri; never in a nested session |
| `ASHD_POWER_PROFILES_MOCK=<active>[,held][,degraded][,two]` \| `absent` | canned power-profiles-daemon state, switching works in memory |
| `ASHD_QS_VIEW=ethernet[-new]\|wifi[-end\|-password\|-hidden]\|bluetooth[-open]\|night\|sound\|battery` | quick settings opens on that page (needs `ASHD_NESTED=1`; screenshots) |
| `ASHD_RECORDING_FIXTURE="name@x,y,w,h+seconds"`, `ASHD_DOCK_AGES="0,120,1860,-"` | a running recording in the bar / the ages of the dock's windows (needs `ASHD_NESTED=1`) |
| `ASHD_FM_BIN`, `ASHD_LOCK_BIN`, `ASHD_TERMINAL`, `ASHD_KEYBINDS`, `ASHD_ICON_THEME`, `ASHD_SEARCH_URL`, `ASHD_CLIPBOARD_PRIMARY` | binaries / config overrides |
| `ASHD_STRICT=0\|1\|2` | corners and icons of the Lumen design: 0 as the mock draws them, 1 tighter, 2 strict (default); read once at start by the shell, the CLI (niri's glyphs and keycaps), lock and login |
| `ASHD_REDUCE_MOTION=1` | reduce motion (also `"reduceMotion": true` in `shell.json`; the variable wins) |
| `ASHD_MOTION_SCALE=N` | test aid: every tween / spring N× slower (`cargo xtask motion`) |
| `ASHD_FRAME_LOG=1` | log frames drawn per second per surface kind (`frames/s bar=0 rail=0 …`); a settled desktop reads zeros |
