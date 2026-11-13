# rice — architecture & working rules (the contract)

rice is a Linux desktop shell in Rust on [GPUI](https://github.com/zed-industries/zed)
(git, pinned), drawn as **wlr-layer-shell surfaces** on the niri fork
(`../../niri`, branch `rice`), deployed by the NixOS flake (`../flake.nix`,
`../packages/rice`). Visual reference: `../docs/design/INDEX.md` (+ `TOKENS.md`,
`pages/*.html`; Ash `desk-05` is the reference board). GPUI specifics, the pinned rev,
spike results and gotchas: `../docs/GPUI-NOTES.md` — read it before writing GPUI code.

This file is the contract ~10 agents build against. Signatures quoted here are the public
API: **keep them, fill in bodies**. Changing one is an integrator decision.

## 1. Build

NixOS, no global Rust: everything runs through the dev shell (nixpkgs from the repo's
`flake.lock` → same rustc 1.97.1 as the flake build).

    nix-shell rice/shell.nix --run 'cd rice && cargo check -p <your-crate>'
    nix-shell rice/shell.nix --run 'cd rice && cargo clippy -p <your-crate> --all-targets'
    nix-shell rice/shell.nix --run 'cd rice && cargo test -p <your-crate>'
    # integrator / CI only:
    nix-shell rice/shell.nix --run 'cd rice && cargo check --workspace --all-targets && cargo clippy --workspace --all-targets && cargo test --workspace'

- `CARGO_TARGET_DIR=/mnt/storage/projects/rice/.cargo-target` is **shared by all agents**
  (set by the shell). Cargo serialises on its lock, so concurrent invocations queue —
  prefer `-p <crate>` to keep your turn short; never `cargo clean`; never a second target
  dir. `CARGO_BUILD_JOBS=8` (12 cores, ~16 GB free RAM).
- Must stay **warning-free** (`check` and `clippy --all-targets`) in the crates you own.
- Binaries: `rice` (crates/rice-cli), `rice-shell`, `rice-lock` (+ `rice-greeter`, later).
  `cargo build -p rice-shell -p rice-cli` → `$CARGO_TARGET_DIR/debug/{rice-shell,rice}`.
- Running anything with a window: **only** in the headless nested session
  (`xtask/scripts/nested-session.sh`, recipe in GPUI-NOTES §7). Never with the inherited
  `WAYLAND_DISPLAY`/`DISPLAY` — that is the user's live desktop.

## 2. Crates and dependency direction

```
rice-shell (bin: wiring only) ──► panels/* ──► rice-shell-core ──► rice-ui ──► rice-tokens
                                      │              │  ├────────► rice-ipc ──► rice-tokens
                                      │              │  ├────────► rice-niri ──► vendor/niri-ipc
                                      │              │  └────────► services/* (M1: apps, notifications, audio, logind, sysinfo)
                                      └──► (services/*, rice-niri, rice-tokens directly, for their types)
rice-cli  (bin `rice`) ──► rice-ipc, rice-tokens, rice-niri          (no GPUI)
rice-lock / rice-greeter ──► rice-lockui ──► rice-gfx (sctk + wgpu + vello + parley) ──► rice-tokens   (no GPUI)
xtask ──► rice-ipc
```

Rules: **services never depend on GPUI** (plain data + channels; testable without a
display). Panels never depend on each other — they refer to each other by `PanelId`
(`PanelId("launcher")`). Only `rice-shell` knows every panel crate. Only shell-core opens
windows.

| path | package | what |
|---|---|---|
| `crates/rice-tokens` | rice-tokens | tokens.json → `Tokens`; `metrics`, `motion`, `render` (kitty/starship/nvim/GTK/niri files), `state` (current theme, `theme apply`) |
| `crates/rice-ui` | rice-ui | GPUI kit: `Theme` global, components, `TextInput`, `icons`, `anim` |
| `crates/rice-ipc` | rice-ipc | CLI↔shell protocol, `Client`, `Server` |
| `crates/rice-niri` | rice-niri | niri event-stream reducer `NiriState`, `NiriHandle`, strip columns, blocking helpers |
| `crates/rice-shell-core` | rice-shell-core | `Shell`, `Panel`, surfaces, overlay host, IPC dispatch, service bridges |
| `crates/rice-shell` | rice-shell | `main.rs` registers panels; `examples/spike.rs` (M0 gate) |
| `crates/rice-cli` | rice-cli (bin `rice`) | clap CLI |
| `crates/services/<x>` | rice-svc-<x> | apps, notifications, audio, logind, sysinfo (M1); mpris, upower, network, bluetooth, clipboard, idle, nightlight, brightness, polkit, tray (later, doc-only stubs) |
| `crates/panels/<x>` | rice-panel-<x> | rail, bar, dock, launcher, toasts, osd, quick_settings, session (M1); scratchpad, strip_header, canvas_hud, minimap, calendar, media, clipboard, cheatsheet, notification_center, screenshot, polkit_dialog, battery, theme_switcher (later) |
| `crates/rice-gfx`, `rice-lockui`, `rice-lock`, `rice-greeter` | | lock screen stack (no GPUI: ext-session-lock surfaces cannot be GPUI windows) |
| `vendor/niri-ipc` | niri-ipc | vendored copy of the fork's IPC crate (§9) |
| `xtask` | xtask | `cargo xtask nested|shot-check` (verification), `xtask/scripts/` |
| `tokens/tokens.json`, `assets/icons/*.svg` | | design tokens (embedded), icons (embedded) |
| `target-notes/` | | screenshots / logs from verification runs |

## 3. Ownership (M1)

| agent | owns (edit freely) |
|---|---|
| **kit** | `crates/rice-tokens`, `crates/rice-ui`, `assets/`, `tokens/` |
| **plumbing** | `crates/rice-ipc`, `crates/rice-niri`, `crates/rice-cli`, `vendor/niri-ipc` (re-sync only) |
| **shell frame** | `crates/rice-shell-core`, `crates/rice-shell`, `crates/panels/{rail,bar,dock}`, `crates/services/sysinfo` |
| **launcher** | `crates/panels/launcher`, `crates/services/apps` |
| **notifications** | `crates/services/notifications`, `crates/panels/{toasts,osd}` |
| **quick settings** | `crates/services/{audio,logind}`, `crates/panels/{quick_settings,session}` |
| **lock** | `crates/rice-gfx`, `crates/rice-lockui`, `crates/rice-lock` (and `rice-greeter`) |
| **verification** | `xtask/` (incl. `xtask/scripts/`), `target-notes/` |
| **integrator** | `Cargo.toml`, `Cargo.lock`, `shell.nix`, `ARCHITECTURE.md`, `.cargo/`, `../docs/GPUI-NOTES.md`, later-milestone stub crates |

## 4. Rules for parallel work

1. Edit **only the crates you own**. Split your crate into as many modules as you like.
2. Shared crates (anything owned by someone else): **additive edits only**, only when there
   is no way around it — a new icon (`assets/icons/x.svg` + one line in `rice_ui::icons`),
   a new `metrics` const, a new `Request` variant, a new `ShellHandle` helper. Never
   rename, re-sign or reformat what is there. **List every shared edit in your final report.**
3. **No edits to the root `Cargo.toml` / `Cargo.lock`.** In your crate's `Cargo.toml` you may
   add any dependency already in `[workspace.dependencies]` (`foo.workspace = true`).
   Need something new? Ask the integrator.
4. **Never block the main thread** (disk, D-Bus, subprocess, socket, sleep):
   `let task = cx.background_spawn(async move { … }); cx.spawn(async move |this, cx| { let r = task.await; this.update(cx, |this, cx| { …; cx.notify() }).ok(); }).detach();`
   Services run on their own threads and talk through channels.
5. **Never hard-code a colour, font or radius**: `let t = rice_ui::theme(cx).clone();` then
   `t.accent`, `t.font_mono.clone()`, `t.radius_control` …; sizes from
   `rice_tokens::metrics` / `t.rail_w` / `t.bar_h`; durations & curves from
   `rice_tokens::motion` (`rice_ui::anim`).
6. **Never launch on the live desktop**; use the nested session. Never touch the real
   session bus from tests (the nested session has its own), never change real volume /
   power state from automated tests.
7. **No git index/history commands** (`add`, `commit`, `stash`, `checkout`, `reset` …);
   read-only git is fine. The integrator commits.
8. One shared `CARGO_TARGET_DIR`; prefer `cargo check -p` / `cargo clippy -p`; no
   `cargo clean`, no `cargo update`.
9. **Apps are launched through niri** (`ctx.shell.spawn(argv, cx)` → `Action::Spawn`), never
   `std::process::Command` from the shell: niri's environment, not the shell's (the dev
   shell's `LD_LIBRARY_PATH` must never leak into user apps). Binaries must not rely on
   `LD_LIBRARY_PATH` at all (the flake build sets RUNPATH).
10. fm's rule: one module per region — a panel's state lives in its `XxxState`, its view in
    `render`, its reactions in `on_request` / listeners. Don't reach into another panel's
    state; use `PanelId`s and `ShellHandle`.

## 5. rice-tokens (no GPUI)

```rust
pub enum ThemeName { Ash, Ink, Midnight, Moss, Dusk }           // serde/FromStr/Display: "ash" …; Default = Ash
impl ThemeName { pub const ALL: [ThemeName; 5]; pub fn label(self) -> &'static str; pub fn title(self) -> &'static str;
                 pub fn next(self) -> Self; pub fn from_label(&str) -> Option<Self> }
pub struct Rgba { pub r: u8, pub g: u8, pub b: u8, pub a: u8 }    // rgb(0xRRGGBB), from_rgba_hex, hex(), to_rgba_u32(), alpha(), with_alpha(), contrast()
pub struct Colors { bg, surface, surface_2, line, frame, fg, fg_muted, accent, on_accent, ok, warn, err, info,
                    syn_keyword, syn_string, syn_number, syn_comment: Rgba }   // the 17 tokens; NAMES, iter(), get("fg-muted")
pub struct Fonts { pub sans: String, pub mono: String }
pub struct Radii { pub panel: f32, pub window: f32, pub control: f32 }
pub enum LayoutVariant { Attached, Floating }    pub enum RailVariant { Num, Thumb, Pill }
pub enum DockVariant { Bar, Split, Pill }        pub enum ScratchpadVariant { Stack, Tabs }   pub enum WindowMode { Scroll, Canvas }
pub struct Shape { pub layout, pub gap: f32, pub rail: RailVariant, pub rail_width: f32, pub dock: DockVariant,
                   pub dock_height: f32, pub scratchpad: ScratchpadVariant, pub default_mode: WindowMode }
pub struct Tokens { pub name: ThemeName, pub colors: Colors, pub fonts: Fonts, pub radius: Radii, pub shape: Shape }
pub struct Shared { pub space: Vec<f32>, pub font_size: FontSizes, pub font_weight: FontWeights, pub border_width: f32,
                    pub shadow: Shadows, pub scrim: Scrims, pub duration: Durations, pub easing: Easings, pub spring: Springs }
pub struct TokenSet { pub default: ThemeName, pub shared: Shared, pub themes: [Tokens; 5] }
impl TokenSet { pub fn from_json(&str) -> Result<Self, TokenError>; pub fn builtin() -> &'static TokenSet; pub fn get(&self, ThemeName) -> &Tokens }
pub fn tokens(name: ThemeName) -> &'static Tokens;   pub fn shared() -> &'static Shared;
pub const TOKENS_JSON: &str;                          // rice/tokens/tokens.json, embedded
```

- `tokens.json` = fm's file + per-theme `shape.{rail,dock,scratchpad,default-mode}` (TOKENS.md
  §6) + the full spring table and `out-cubic` easing (TOKENS.md §9).
- `metrics`: Ash reference px — `RAIL_W 64`, `RAIL_HEADER_H 52`, `RAIL_BUTTON 52`,
  `RAIL_BUTTON_GAP 6`, `BAR_H 46`, `STATUS_W 560`, `DOCK_CENTER_X 822`, `DOCK_BUTTON 36`,
  `SCRATCH_W 340`, `STRIP_GAP 12`, `POPUP_GAP 8`, `QUICK_SETTINGS_W 400`,
  `NOTIFICATION_CENTER_W 400`, `LAUNCHER_W 620`, `LAUNCHER_TOP 180`, `TOAST_W 380`,
  `OSD_W 260`, `OSD_H 48`, `OSD_BOTTOM`, `CLIPBOARD_W/H 980/620`, `SESSION_BUTTON 40`,
  `CONTROL_H 30`, `INPUT_H 34`, `ROW_H 30`, `type_scale::{DISPLAY..NUMERIC}: (size, line)`,
  `icon_size::{DENSE 14, STATUS 16, DOCK 18, EMPTY 22}`. Theme-dependent sizes come from
  `Shape` (`t.rail_w`, `t.bar_h`, `t.gap` in rice-ui).
- `motion`: `DUR_INSTANT 80`, `DUR_FAST 120`, `DUR_FLYOUT 160`, `DUR_BASE 220`, `DUR_SLOW 300`;
  `timing::{SUBMENU_IN 120, SUBMENU_OUT 100, TOAST_IN 180, OSD_IN 100, OSD_HOLD 1200,
  OSD_OUT 200, DOCK_INDICATOR 160, LAUNCHER_IN 140, LAUNCHER_SCALE_FROM .98, MODE_SWITCH 280,
  THEME_CROSSFADE 300, SCRIM 160, REDUCED_FADE 80}`; `Bezier(x1,y1,x2,y2).eval(t)` with
  `EASE_STANDARD (.2,.8,.2,1)`, `EASE_OUT_EXPO (.16,1,.3,1)`, `EASE_OUT_QUAD (.5,1,.89,1)`,
  `EASE_OUT_CUBIC (.33,1,.68,1)`; `Spring { damping, stiffness }` with `SPRING_VIEW 1/800`,
  `SPRING_WORKSPACE 1/1000`, `SPRING_CANVAS_ZOOM 1/600`, `SPRING_CANVAS_PAN 1/500`,
  `SPRING_SCRATCHPAD 1/700`, `SPRING_SHAKE 0.4/900`; `Spring::value(t, v0)`, `settle_time()`.
- `render`: `enum Target { Kitty, Starship, Nvim, Gtk, Niri }` with `ALL`, `file_name()`,
  `render(&Tokens) -> String`; free fns `kitty`, `starship`, `nvim_lua`, `gtk_css`, `niri_kdl`,
  `ansi(&Colors) -> [Rgba; 16]`, `mix`.
- `state` (see §8): `state_dir()`, `theme_file()`, `generated_dir()`, `generated_path(Target)`,
  `current_theme()`, `set_current_theme(ThemeName)`, `apply(ThemeName) -> io::Result<Vec<PathBuf>>`,
  `apply_to(name, dir)`, `write_atomic(path, bytes)`.

## 6. rice-ui (GPUI kit)

```rust
pub fn init(theme: ThemeName, cx: &mut App);          // Theme global (resolved fonts) + TextInput key bindings
pub fn theme(cx: &App) -> &Theme;                     // cx.global::<Theme>()
pub fn set_theme(name: ThemeName, animate: bool, cx: &mut App);   // 300 ms crossfade of every surface (colour lerp; fonts/radii/shape at midpoint)
pub fn current_theme_name(cx: &App) -> ThemeName;     // target of a running crossfade
pub fn color(c: rice_tokens::Rgba) -> Hsla;
pub struct Assets;                                    // rust-embed rice/assets/**; .with_assets(rice_ui::Assets)

#[derive(Clone, PartialEq)] pub struct Theme {        // fm's field names + shape
    pub name: ThemeName,
    pub bg, surface, surface_2, line, frame, fg, fg_muted, accent, on_accent, ok, warn, err, info,
        syn_keyword, syn_string, syn_number, syn_comment: Hsla,
    pub font_sans: SharedString, pub font_mono: SharedString,
    pub radius_panel: Pixels, pub radius_window: Pixels, pub radius_control: Pixels,
    pub layout: LayoutVariant, pub gap: Pixels, pub rail: RailVariant, pub rail_w: Pixels,
    pub dock: DockVariant, pub bar_h: Pixels, pub scratchpad: ScratchpadVariant, pub default_mode: WindowMode,
}
impl Theme { pub fn from_tokens(&Tokens) -> Self; pub fn get(ThemeName) -> Self; pub fn resolved(ThemeName, &App) -> Self;
             pub fn shadow_overlay(&self) -> Vec<BoxShadow>; pub fn shadow_quicklook(&self); pub fn shadow_flyout(&self);
             pub fn scrim(&self) -> Hsla /* 55 % */; pub fn scrim_power(&self) -> Hsla /* 60 % */; pub fn lerp(&self, &Theme, f32) -> Theme }

// components (rice_ui::*; all read the theme, none owns state except slider's drag state)
pub fn label(text, cx: &App) -> Div;            // mono 10.5 UPPERCASE fg-muted
pub fn mono(text, cx) -> Div;  pub fn numeric(text, cx) -> Div;  pub fn title(text, cx) -> Div;
pub fn keycap(text, cx) -> Div;
pub fn icon_button(id, Icon, cx) -> Stateful<Div>;                     // 30×30 ghost
pub fn icon_button_sized(id, Icon, box: f32, icon: f32, cx) -> Stateful<Div>;
pub enum ButtonKind { Primary, Secondary, Ghost, Danger }
pub fn button(id, text, ButtonKind, cx) -> Stateful<Div>;             // 30 high; add .on_click
pub fn segmented(id, items, selected: usize, on_select: impl Fn(&usize, &mut Window, &mut App) + 'static, cx) -> Stateful<Div>;
pub fn toggle(id, on: bool, on_toggle: impl Fn(&bool, &mut Window, &mut App) + 'static, cx) -> Stateful<Div>;
pub fn slider(id, value: f32, on_change: impl Fn(&f32, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> Stateful<Div>;
pub fn meter(value: f32, width: f32, cx) -> Div;
pub fn list_row(id, selected: bool, cx) -> Stateful<Div>;
pub fn panel(cx) -> Div;  pub fn overlay_panel(cx) -> Div /* + overlay shadow */;
pub fn hline(cx) -> Div;  pub fn vline(cx) -> Div;  pub fn alpha(Hsla, f32) -> Hsla;  pub fn empty() -> AnyElement;
// callbacks are cx.listener-compatible: toggle("wifi", on, cx.listener(|this, on: &bool, _, cx| …), cx)

pub struct TextInput;   // Entity; TextInput::new(placeholder, cx); text(); set_text(); select_range(); select_all_text();
                        // set_protected_suffix(); set_placeholder(); is_focused(window); focus: input.focus_handle(cx).focus(window, cx)
pub enum TextInputEvent { Changed, Submit, Cancel, Tab, Up, Down, Blur }   // cx.subscribe(&input, …)
pub enum Icon { … }  pub fn icon(Icon, size: f32) -> Svg;  Icon::ALL, Icon::path()
pub mod anim { tween(ms, Bezier) -> Animation; ease_standard/out_expo/out_quad/out_cubic(t);
               SpringValue::{new(v, Spring), set_target(to), snap(v), value_now(), is_settled_now(), target()} }
```

## 7. rice-ipc — CLI ↔ shell protocol

Socket: `$RICE_SOCKET`, else `$XDG_RUNTIME_DIR/rice/shell.sock` (dir mode 0700). Newline-
delimited JSON; one `Response` line per `Request` line, in order; a connection may carry
many requests. Serde: externally tagged, kebab-case. `PROTOCOL_VERSION = 1`.

```rust
pub enum Request {
    Ping, Status, Dismiss, Quit,
    Launcher { #[serde(default)] op: PanelOp, mode: Option<LauncherMode> },
    Clipboard { op: PanelOp }, Notifications { op: PanelOp }, QuickSettings { op: PanelOp },
    Session { op: PanelOp }, Cheatsheet { op: PanelOp },
    Osd(OsdRequest), Scratch(ScratchOp), Canvas(CanvasOp), Theme(ThemeRequest), Lock,
}
pub enum PanelOp { Toggle /* default */, Open, Close }
pub enum LauncherMode { Calc, Files, Run, Emoji, Web }          // .prefix(): = / > : !
pub enum OsdRequest { Volume(VolumeChange), MicMute, Brightness(i32) }
pub enum VolumeChange { Step(i32), Mute }
pub enum ScratchOp { Hide, Show, Toggle }
pub enum CanvasOp { Toggle, ZoomIn, ZoomOut, Fit, Home }
pub enum ThemeRequest { Get, Set(ThemeName), Cycle }
pub enum Response { Ok, Pong { version: String, protocol: u32, pid: u32 }, Theme(ThemeName), Status(ShellStatus), Error(String) }
pub struct ShellStatus { pub version: String, pub theme: ThemeName, pub niri_connected: bool, pub modal: Option<String>, pub surfaces: Vec<SurfaceStatus> }
pub struct SurfaceStatus { pub kind: String, pub output: String, pub width: f32, pub height: f32 }

pub fn socket_path() -> PathBuf;
pub struct Client;  impl Client { pub fn connect() -> Result<Client, IpcError>; pub fn connect_to(path); pub fn request(&mut self, &Request) -> Result<Response, IpcError> }
pub fn request(&Request) -> Result<Response, IpcError>;          // one-shot
pub enum IpcError { NotRunning(PathBuf), Io, Protocol, Closed, Remote(String) }
pub struct Server;  impl Server { pub fn bind(path) -> io::Result<Server> /* AddrInUse if a shell is live */; pub fn bind_default(); pub async fn run(self, tx: async_channel::Sender<Incoming>) }
pub struct Incoming { pub request: Request }  impl Incoming { pub fn respond(self, Response) }   // dropped = Error("request dropped")
```

Wire examples: `"ping"`, `{"osd":{"volume":{"step":5}}}`, `{"launcher":{"op":"toggle","mode":"calc"}}`,
`{"theme":{"set":"moss"}}`, `{"scratch":"toggle"}`; responses `"ok"`, `{"error":"…"}`.
Adding a variant = additive shared edit (plumbing owns the crate; the panel that handles it
lists the edit).

### CLI → request map (`rice`, owner plumbing; exit 0 ok / 1 error / 2 shell not running)

| command | does |
|---|---|
| `rice launcher [--mode calc\|files\|run\|emoji\|web] [--open\|--close]` | `Launcher` |
| `rice clipboard \| notifications \| quick-settings \| session \| cheatsheet [--open\|--close]` | corresponding toggle |
| `rice osd volume <+N\|-N\|mute>` · `osd mic-mute` · `osd brightness <±N>` | `Osd(..)` (the OSD panel changes the value through the audio/brightness service and shows it) |
| `rice scratch hide\|show\|toggle` | `Scratch` |
| `rice canvas toggle\|zoom-in\|zoom-out\|fit\|home` | `Canvas` |
| `rice lock` | `Lock` (shell spawns `rice-lock` via niri); without a shell runs `rice-lock` |
| `rice theme get` | shell's theme, else persisted |
| `rice theme set <name>` / `cycle` | persist → write theme files → reload consumers (kitty SIGUSR1, niri `LoadConfigFile`) → `Theme(Set)` to the shell if running |
| `rice theme apply [--quiet]` | rewrite files of the persisted theme + reload; no shell |
| `rice app quit` | niri: close every window with the focused window's app id (local, no shell) |
| `rice status` / `ping` / `dismiss` / `quit-shell` | introspection & control |
| `rice sys generate-hardware-config <host>`, `rice sys flclashx-sync`, `rice claude-rc` | stubs (plumbing): today `nix run .#generate-hardware-config`, `packages/flclashx`, `modules/base/tmux.nix` |

## 8. Theme files (contract with the NixOS config)

`rice theme set|apply` writes, atomically, `$XDG_STATE_HOME/rice/` (default
`~/.local/state/rice/`; `$RICE_STATE_DIR` overrides the whole directory):

| file | consumer must |
|---|---|
| `theme` | — (current theme name; read by `rice-shell` at startup) |
| `generated/kitty.conf` | kitty.conf: `include ~/.local/state/rice/generated/kitty.conf` |
| `generated/starship-palette.toml` | starship config: `palette = "rice"` + this table (concatenate or `STARSHIP_CONFIG` to a combined file) |
| `generated/nvim.lua` | nvim: `dofile(vim.fn.expand("~/.local/state/rice/generated/nvim.lua")).apply()` |
| `generated/gtk.css` | gtk-3.0/gtk-4.0 `gtk.css`: `@import url("file://…/generated/gtk.css");` |
| `generated/niri.kdl` | niri config: `include "~/.local/state/rice/generated/niri.kdl"` (focus ring, gaps 12, corner radius, backdrop) |

Fonts the themes name (Inter, JetBrains Mono, IBM Plex Sans/Mono, Inter Tight, Geist,
Geist Mono, Manrope) must be in `fonts.packages`; missing ones fall back (§GPUI-NOTES 4).

## 9. rice-niri (no GPUI)

```rust
pub use niri_ipc;                                   // the vendored crate: use rice_niri::niri_ipc::{Action, Window, …}
pub fn start() -> (NiriHandle, async_channel::Receiver<NiriState>);   // thread `rice-niri`; never fails; reconnects with backoff
#[derive(Clone)] pub struct NiriHandle;
impl NiriHandle { pub fn send_action(&self, Action);                  // fire-and-forget, errors logged
                  pub async fn action(&self, Action) -> Result<(), NiriError>;
                  pub async fn request(&self, niri_ipc::Request) -> Result<niri_ipc::Response, NiriError>;
                  pub fn disconnected() -> Self }
#[derive(Clone, Default)] pub struct NiriState {
    pub connected: bool, pub workspaces: HashMap<u64, Workspace>, pub windows: HashMap<u64, Window>,
    pub keyboard_layouts: Option<KeyboardLayouts>, pub overview_open: bool, pub config_failed: bool,
    pub casts: HashMap<u64, Cast>, pub touchpad_on: bool, pub outputs: HashMap<String, Output>,
    pub last_screenshot: Option<String>,
}
impl NiriState { pub fn apply(&mut self, Event) -> bool;   // niri-ipc's own reducers
    pub fn workspaces_on(&self, output: &str) -> Vec<&Workspace>; pub fn workspaces_sorted(&self) -> Vec<&Workspace>;
    pub fn focused_workspace(&self) -> Option<&Workspace>; pub fn active_workspace(&self, output: &str) -> Option<&Workspace>;
    pub fn focused_output(&self) -> Option<&str>; pub fn focused_window(&self) -> Option<&Window>;
    pub fn windows_on(&self, ws: u64) -> Vec<&Window>; pub fn windows_of_app(&self, app_id: &str) -> Vec<&Window>;
    pub fn strip(&self, ws: u64) -> Strip; pub fn current_layout(&self) -> Option<&str> }
pub struct Strip { pub columns: Vec<StripColumn>, pub floating: Vec<u64> }   // total_width(gap), focused_column()
pub struct StripColumn { pub index: usize /* 1-based */, pub windows: Vec<u64>, pub width: f64, pub x: f64 /* no gaps */, pub view_x: Option<f64>, pub focused: bool }
pub fn spawn_action(argv) -> Action;  pub fn spawn_sh_action(cmd) -> Action;
pub mod blocking { pub fn request(Request) -> Result<Response, NiriError>; pub fn action(Action) -> Result<(), NiriError>;
                   pub fn close_focused_app_windows() -> Result<usize, NiriError> }
```

**Vendored niri-ipc** (`vendor/niri-ipc`, GPL-3.0-or-later, licence file kept): `src/` is a
byte copy of the fork's `niri-ipc/src` at commit `73a04441`; only the manifest differs (no
workspace inheritance). Neither a `path` dep across repos nor a `git+file://` dep works in
the flake build, hence the copy. **Re-sync whenever the fork's IPC changes**
(`rsync -a --delete ../../niri/niri-ipc/src/ vendor/niri-ipc/src/`, bump the commit in its
`Cargo.toml`); unknown events from a newer niri are skipped, not fatal. Because niri-ipc is
GPL, the workspace licence is GPL-3.0-or-later.

## 10. Services (no GPUI)

Every service crate has the same shape:

```rust
#[derive(Clone, Debug, Default, PartialEq)] pub struct XxxState { … }   // plain data, full snapshot
#[derive(Clone)] pub struct Handle { tx: async_channel::Sender<Command> }
impl Handle { /* command methods, fire-and-forget, never block */ pub fn disconnected() -> Self }
pub fn start() -> (Handle, async_channel::Receiver<XxxState>);
```

- `start()` spawns a named thread (`rice-svc-xxx`) running `smol::block_on(run(commands, state_tx))`;
  it never fails — unavailability is part of the state (`available: false`).
- State channel: `async_channel::bounded(1)` + `state_tx.force_send(snapshot)`: the consumer
  always gets the newest snapshot. Publish after every change.
- Commands come back as a new state (no reply channels). One-shot signals are counters in
  the state (`logind.lock_seq`), compared by the consumer.
- D-Bus via zbus 5 (`default-features = false, features = ["async-io"]`), pulse via
  libpulse-binding, sysinfo via `sysinfo`, apps via freedesktop-desktop-entry +
  freedesktop-icons + nucleo-matcher, launch history in redb under `$XDG_STATE_HOME/rice/`.

| crate | State (key fields) | Handle |
|---|---|---|
| `rice-svc-sysinfo` | `SysinfoState { ready, cpu, cpu_per_core, mem_used, mem_total, swap_used, swap_total, temp_c, load_avg, uptime }`, `mem_fraction()` | `set_interval(Duration)`, `refresh_now()`; `DEFAULT_INTERVAL` 2 s |
| `rice-svc-audio` | `AudioState { available, sinks, sources }` (`Device { index, name, description, volume, muted, is_default, kind }`), `default_sink()`, `default_source()` | `set_volume(Target, f32)`, `step_volume(Target, i32)`, `set_mute`, `toggle_mute`, `set_default`, `send(Command)`; `Target::{DefaultSink, DefaultSource, Sink(name), Source(name)}`, `MAX_VOLUME` 1.5 |
| `rice-svc-apps` | `AppsState { loaded, apps: Arc<Vec<App>> }` (`App { id, name, generic_name, comment, exec, icon_name, icon_path, terminal, keywords, categories, startup_wm_class, desktop_file, launch_count }`, `launch_argv(terminal)`, `window_app_id()`) | `reload()`, `record_launch(id)`; free fn `search(&[App], query, limit) -> Vec<Match { index, score, name_indices }>` |
| `rice-svc-notifications` | `NotificationsState { available, notifications: Vec<Notification>, dnd, last_seq }` (`Notification { id, seq, app_name, summary, body, actions, urgency, image, category, desktop_entry, expire_timeout_ms, resident, transient, received }`) | `dismiss(id)`, `expire(id)`, `dismiss_all()`, `invoke_action(id, key)`, `set_dnd(bool)` |
| `rice-svc-logind` | `LogindState { available, session_id, locked, idle_hint, preparing_for_sleep, lock_seq, unlock_seq, can_suspend, can_hibernate, can_reboot, can_power_off }` | `lock_session()`, `suspend()`, `hibernate()`, `reboot()`, `power_off()`, `logout()`, `send(Command::SetLockedHint(bool))` |
| later: mpris, upower, network, bluetooth, clipboard, idle, nightlight, brightness, polkit, tray | doc-comment stubs — follow the same shape when implemented | |

## 11. rice-shell-core (GPUI) — Shell, surfaces, Panel

### Surfaces (per display; created by shell-core only)

| kind | namespace | layer | anchor | size | exclusive zone | keyboard | lifetime |
|---|---|---|---|---|---|---|---|
| bar | `rice-bar` | Top | L\|R\|B | 0 × `t.bar_h` | `bar_h (+gap)` | None | always (created **first**) |
| rail | `rice-rail` | Top | T\|B\|L | `t.rail_w` × 0 | `rail_w (+gap)` | None | always |
| scratchpad | `rice-scratchpad` | Top | T\|B\|R | `SCRATCH_W` × 0 | `SCRATCH_W (+gap)` | OnDemand | while `Shell::scratch_visible` |
| overlay-passive | `rice-overlay-passive` | Overlay | all | full output | -1 | None | while a passive panel `is_live` |
| overlay-modal | `rice-overlay-modal` | Overlay | all | full output | -1 | Exclusive | while a modal is open |

Floating themes add margin `t.gap` on the anchored edges and draw rounded/bordered frames.
All shell windows set the three frame intervals to `None` (GPUI-NOTES §4). Root view:
`SurfaceRoot` — the bar is `[BarStart: STATUS_W, border-right][BarCenter: flex-1, relative][BarEnd]`,
the rail and scratchpad are flex columns of their slot panels, the passive overlay stacks
its panels absolutely (each gets the whole output), the modal overlay draws the backdrop
(scrim if `ModalStyle::scrim`; mouse-down dismisses) under the open modal panel.
`pub fn layer_options(SurfaceKind, &DisplayInfo, &Theme) -> WindowOptions` is public: tests
and xtask can assert geometry.

Displays: `cx.observe_displays` (hotplug) and niri output names (GPUI display uuid ==
`output_uuid(name)` = `Uuid::new_v5(NAMESPACE_DNS, name)`). The focused display = niri's
focused output, else the first display.

### Panel contract

```rust
pub struct PanelId(pub &'static str);
pub enum Slot { Rail, BarStart, BarCenter, BarEnd, Scratchpad }
pub struct ModalStyle { pub scrim: bool }
pub enum Placement { Frame(Slot), Passive, Modal(ModalStyle) }
pub type ModalAnchor = Bounds<Pixels>;                       // output-local px

pub trait Panel: Render + Sized + 'static {
    const ID: PanelId;
    const PLACEMENT: Placement;
    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self;                          // no Window here
    fn on_request(&mut self, _request: &Request, _cx: &mut Context<Self>) -> Option<Response> { None }
    fn is_live(&self, _cx: &App) -> bool { false }                                      // passive panels
    fn on_open(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}             // modal: focus inputs here
    fn on_close(&mut self, _cx: &mut Context<Self>) {}                                  // modal: reset transient state
}

#[derive(Clone)] pub struct PanelContext {
    pub shell: ShellHandle,
    pub services: Services,
    pub niri: Entity<NiriState>,          // == services.niri.state
    pub niri_handle: NiriHandle,          // == services.niri.handle
    pub display: Option<DisplayInfo>,     // snapshot; None for modal panels. Live: ctx.shell.display(id, cx)
}
pub struct DisplayInfo { pub id: DisplayId, pub output: Option<String>, pub bounds: Bounds<Pixels> }
impl DisplayInfo { pub fn output_label(&self) -> String; pub fn size(&self) -> Size<Pixels>;
                   pub fn bar_to_output(&self, Bounds<Pixels>, &Theme) -> Bounds<Pixels>; pub fn rail_to_output(&self, …) }
```

Instances: `Frame` and `Passive` panels — **one per display**; `Modal` panels — **one per
app**, shown in the modal overlay of the focused display only while open. A crate may export
several panels (bar: `BarPanel` + `BarEndPanel`).

**Registering** (`crates/rice-shell/src/main.rs`, the only place):
`reg.register::<rice_panel_launcher::LauncherPanel>()` — one line per panel, registration
order = order within a slot and request-offer order.

**Reacting to a request**: shell-core answers `Ping`, `Status`, `Quit`, `Dismiss`, `Theme(..)`
and `Lock` itself; every other request is offered to the modal panels, then to the panels on
the focused display, in registration order; the first `Some(response)` wins; nothing →
`Response::Error("no panel handles `x` yet")` (except `Scratch`, which falls back to toggling
the scratchpad surface). After every request the passive overlays are re-evaluated.

```rust
fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
    let Request::QuickSettings { op } = request else { return None };
    let open = self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID);
    match (op, open) {
        (PanelOp::Open, _) | (PanelOp::Toggle, false) => self.ctx.shell.open_modal(Self::ID, anchor, cx),
        (PanelOp::Close, _) | (PanelOp::Toggle, true) => self.ctx.shell.close_modal(cx),
    }
    Some(Response::Ok)
}
```

**Reading service state / sending commands**:

```rust
fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
    cx.observe(&ctx.services.audio.state, |_, _, cx| cx.notify()).detach();   // re-render on change
    Self { ctx, state: Default::default() }
}
// render:   let audio = self.ctx.services.audio.state.read(cx);   audio.default_sink() …
// command:  self.ctx.services.audio.handle.step_volume(Target::DefaultSink, 5);
// niri:     self.ctx.shell.niri_action(Action::FocusWorkspace { reference }, cx);  self.ctx.shell.spawn(argv, cx);
```

### Shell / ShellHandle / Services

```rust
pub struct Service<S, H> { pub state: Entity<S>, pub handle: H }       // Clone
#[derive(Clone)] pub struct Services {
    pub niri: Service<NiriState, NiriHandle>,
    pub sysinfo: Service<SysinfoState, rice_svc_sysinfo::Handle>,
    pub audio: Service<AudioState, rice_svc_audio::Handle>,
    pub apps: Service<AppsState, rice_svc_apps::Handle>,
    pub notifications: Service<NotificationsState, rice_svc_notifications::Handle>,
    pub logind: Service<LogindState, rice_svc_logind::Handle>,
}   // later services: added here by the integrator (additive)
pub struct Shell { pub services: Services, pub scratch_visible: bool, /* registry, displays, modal: private */ }
impl Shell { pub fn handle(cx: &Context<Self>) -> ShellHandle; pub fn displays(&self) -> Vec<&DisplayInfo>;
             pub fn focused_display(&self, cx: &App) -> Option<DisplayId>; pub fn panels(&self) -> impl Iterator<Item = &PanelInstance>;
             pub fn modal(&self) -> Option<&ModalState> }
pub struct ModalState { pub panel: PanelId, pub display: DisplayId, pub anchor: Option<ModalAnchor> }
pub struct ShellGlobal(pub Entity<Shell>);                                    // cx.global::<ShellGlobal>()

#[derive(Clone)] pub struct ShellHandle;                                      // weak; no-ops once the shell is gone
impl ShellHandle {
    // deferred to the end of the effect cycle → safe inside your own update (GPUI-NOTES G3):
    pub fn open_modal(&self, PanelId, Option<ModalAnchor>, &mut App);
    pub fn close_modal(&self, &mut App);
    pub fn toggle_modal(&self, PanelId, Option<ModalAnchor>, &mut App);
    pub fn refresh_overlays(&self, &mut App);                               // after flipping Panel::is_live
    pub fn set_scratch_visible(&self, bool, &mut App);
    // immediate:
    pub fn modal(&self, &App) -> Option<ModalState>;
    pub fn modal_anchor(&self, PanelId, &App) -> Option<ModalAnchor>;
    pub fn modal_display(&self, &App) -> Option<DisplayInfo>;
    pub fn display(&self, DisplayId, &App) -> Option<DisplayInfo>;
    pub fn niri_action(&self, niri_ipc::Action, &App);
    pub fn spawn(&self, argv: impl IntoIterator<Item = impl Into<String>>, &App);   // via niri
    pub fn status(&self, &App) -> Response;
    pub fn entity(&self) -> Option<Entity<Shell>>;
}

pub struct ShellOptions { pub theme: Option<ThemeName>, pub socket: Option<PathBuf>, pub ipc: bool, pub services: bool, pub scratch_visible: bool }
pub fn run(ShellOptions, register: impl FnOnce(&mut PanelRegistry)) -> anyhow::Result<()>;   // fails fast if another shell owns the socket
pub fn dispatch(&WeakEntity<Shell>, &Request, &mut App) -> Response;
pub fn bridge<S: 'static>(Receiver<S>, Entity<S>, &mut App);
pub fn start_service<S: Default + 'static, H>(start: impl FnOnce() -> (H, Receiver<S>), &mut App) -> Service<S, H>;
pub fn hit_area(element: impl IntoElement) -> Div;                           // passive overlay input region
pub struct ModalDismiss;                                                     // action, key context "RiceModal", bound to escape
```

### Overlay host behaviour

- **Passive** (toasts, OSD, flyouts, strip header/HUD/minimap): each passive panel renders
  over the whole output (absolutely positioned content). Keyboard: none. Pointer input
  only inside elements wrapped in `hit_area(..)` (union of their bounds, applied every
  frame with `set_input_region`); everything else is click-through. The surface exists
  while any passive panel on that display returns `is_live() == true`; call
  `ctx.shell.refresh_overlays(cx)` when that flips outside an IPC request (timers).
- **Modal** (launcher, quick settings, session, popups, dialogs): one at a time, on the
  focused display, keyboard Exclusive. Opening another modal closes the current one
  (`on_close`). Dismissed by: mouse-down outside the panel's `.occlude()`d content,
  Escape (`ModalDismiss` — but a focused `TextInput` eats Escape as `TextInputEvent::Cancel`:
  close yourself), `Request::Dismiss`, `PanelOp::Close`. The surface is created on open and
  destroyed on close (~50 ms; keyboard interactivity is immutable). Popups growing from the
  bar get `anchor = info.bar_to_output(button_bounds, &t)` and position themselves at
  `bottom: t.bar_h + POPUP_GAP`. Modal dim = `t.scrim_power()` (60 %).
- Theme switch: `rice_ui::set_theme(name, true, cx)` crossfades every surface (300 ms). A
  shape change (rail width, dock height, floating gap) needs frame surfaces recreated —
  shell-frame agent: implement `Shell` re-creation on `Theme(Set)` when `Shape` differs.

## 12. Lock stack (no GPUI)

`rice-gfx`: `Gfx { instance, adapter, device, queue, renderer: vello::Renderer }::new()`,
`SurfaceTarget::from_wayland(&Gfx, wl_display*, wl_surface*, w, h, scale)` (unsafe),
`resize`, `Gfx::render(&mut SurfaceTarget, &mut Text, &mut dyn Draw)`, `trait Draw { draw(scene, text, size, scale, now); animating() }`,
`Text { fonts: parley::FontContext, layouts: parley::LayoutContext }`, `color(Rgba) -> peniko::Color`.
`rice-lockui`: `LockUi::new(theme, user)`, `input(LockInput) -> LockAction` (`Authenticate(Zeroizing<String>)`),
`auth_result(ok, message)`, `password_len()`, `Phase { Idle, Checking, Failed, Unlocked }`; implements `Draw`.
`rice-lock`: sctk `ext-session-lock-v1`, one lock surface per output, PAM service
`rice-lock` (`pam-client`), passwords only in `Zeroizing`. M0 binary refuses to run.
The shell spawns `rice-lock` through niri on `Request::Lock` and on a new `logind.lock_seq`.

## 13. GPUI cheat sheet (pinned rev)

Read `~/.cargo/git/checkouts/zed-*/69239eb/crates/gpui/{src,examples}` — notably
`examples/{layer_shell,input,uniform_list,animation,popover,text,scrollable}.rs`,
`src/elements/{div,uniform_list,list,img,svg,text,anchored,deferred,animation,canvas}.rs`.
fm's ARCHITECTURE.md cheat sheet applies, with the differences in GPUI-NOTES §3:

- Listeners: `cx.listener(|this: &mut P, ev: &ClickEvent, window, cx| …)`; stateful
  elements need `.id(..)` (`("row", ix as u32)`).
- Animation: `el.with_animation(id, rice_ui::anim::tween(ms, EASE_STANDARD), |el, t| el.opacity(t))`
  (new id restarts it); springs: `SpringValue` + `window.request_animation_frame()` from render.
- Overlays inside a surface: `div().absolute()…`, `.occlude()` to stop clicks reaching what is
  underneath, `deferred(anchored().position(p).child(menu))` to escape clipping.
- Timers: `cx.background_executor().timer(Duration)` inside `cx.spawn`.
- After mutating state: `cx.notify()`.

## 14. Packaging

`../packages/rice` (crane) builds `rice`, `rice-shell`, `rice-lock` from this workspace;
build inputs = `shell.nix` libs; dlopen'ed libs (wayland, xkbcommon, vulkan-loader,
fontconfig) go into the binaries' RUNPATH, not a wrapper `LD_LIBRARY_PATH`. The source
filter must keep `tokens/`, `assets/`, `vendor/` (they are embedded / path deps). Git
deps (Zed, zed forks, wgpu) are vendored from `Cargo.lock` by crane.
