//! Pieces shared by the canvas panels and the empty desk: the main-area rectangle, the shared
//! live-view entity, the real keys from `keybinds.json`, the fades, and running niri actions on
//! a specific workspace.

use std::{path::PathBuf, sync::Arc, time::Instant};

use gpui::{App, AppContext as _, Bounds, Context, Entity, Global, Pixels, Task, Window, point, px, size};
use ashd_niri::{
    LiveViews, NiriHandle, NiriState,
    niri_ipc::{Action, Workspace, WorkspaceReferenceArg},
};
use ashd_shell_core::{PanelContext, frame};
use ashd_tokens::metrics;
use ashd_ui::{
    Theme,
    anim::{EASE_OUT_CUBIC, motion::timing},
    presence::{Presence, Timing},
};
use serde::Deserialize;

use crate::visibility::{Frame, Timings, Visibility};

// ── geometry ──────────────────────────────────────────────────────────────────

/// The main area (where windows are) of an output of `size`, output-local: between the
/// rail, the bottom row and (while shown) the scratchpad; floating themes keep `gap` from
/// each and from the output edges (desk-05: `64,0 1516×1034`; desk-06: `112,10 1448×998`).
pub fn main_area(output: gpui::Size<Pixels>, t: &Theme, scratch_visible: bool) -> Bounds<Pixels> {
    let inset = frame::inset(t);
    let left = inset * 2. + t.rail_w;
    let top = inset;
    let right = if scratch_visible { px(metrics::SCRATCH_W) + inset * 2. } else { inset };
    let bottom = t.bar_h + inset * 2.;
    Bounds {
        origin: point(left, top),
        size: size((output.width - left - right).max(px(0.)), (output.height - top - bottom).max(px(0.))),
    }
}

/// What a per-display passive panel needs from the shell each render.
pub struct DisplayCtx {
    pub output: Option<String>,
    pub area: Bounds<Pixels>,
}

/// Output name and main area of the panel's display.
pub fn display_ctx(ctx: &PanelContext, t: &Theme, cx: &App) -> Option<DisplayCtx> {
    let info = ctx.shell.display(ctx.display.as_ref()?.id, cx)?;
    let scratch = ctx.shell.entity().is_some_and(|s| s.read(cx).scratch_visible);
    Some(DisplayCtx { area: main_area(info.size(), t, scratch), output: info.output })
}

/// The active workspace of `output` (the focused one when the output is unknown).
pub fn active_workspace<'a>(niri: &'a NiriState, output: Option<&str>) -> Option<&'a Workspace> {
    match output {
        Some(o) => niri.active_workspace(o),
        None => niri.focused_workspace(),
    }
}

/// Whether passive chrome should stay off `output` right now: overview open or a fullscreen
/// window (the overlay would cover it and block direct scanout). Chrome that is `away` also
/// does not come back while a modal is open there whose surface is older: the chrome's would lie on
/// top of it (the canvas map or the launcher opened from the overview). A modal that stays open when
/// the theme changes the design has room below it (`ShellHandle::room_below_modal`).
pub fn suppressed(ctx: &PanelContext, output: Option<&str>, away: bool, cx: &App) -> bool {
    let niri = ctx.niri.read(cx);
    let under_modal = || {
        let here = |m: ashd_shell_core::ModalState| ctx.display.as_ref().is_some_and(|d| d.id == m.display && !ctx.shell.room_below_modal(d.id, cx));
        ctx.shell.modal(cx).is_some_and(here)
    };
    niri.overview_open || !niri.connected || output.is_some_and(|o| frame::is_fullscreen(niri, o)) || (away && under_modal())
}

// ── niri actions on a workspace ───────────────────────────────────────────────

/// Run `actions` in order (each awaited), focusing workspace `focus_first` before them when
/// given: niri's canvas and column actions act on the focused workspace.
pub fn run_actions(handle: &NiriHandle, focus_first: Option<u64>, actions: Vec<Action>, cx: &mut App) {
    let handle = handle.clone();
    cx.spawn(async move |_| {
        if let Some(ws) = focus_first
            && let Err(e) = handle.action(Action::FocusWorkspace { reference: WorkspaceReferenceArg::Id(ws) }).await
        {
            tracing::warn!("niri focus workspace {ws}: {e}");
            return;
        }
        for a in actions {
            let name = format!("{a:?}");
            if let Err(e) = handle.action(a).await {
                tracing::warn!("niri {name}: {e}");
                return;
            }
        }
    })
    .detach();
}

// ── live views (one subscription for the whole shell) ─────────────────────────

struct LiveViewsGlobal(Entity<Arc<LiveViews>>);

impl Global for LiveViewsGlobal {}

/// The shared live canvas/strip view entity. Created (and subscribed to ashd-niri) by
/// the first caller; notified at most once per `ashd_niri::VIEWS_MIN_INTERVAL` while a
/// view moves. Observe it and compare the part you draw before `cx.notify()`.
pub fn live_views(handle: &NiriHandle, cx: &mut App) -> Entity<Arc<LiveViews>> {
    if let Some(g) = cx.try_global::<LiveViewsGlobal>() {
        return g.0.clone();
    }
    let entity = cx.new(|_| Arc::<LiveViews>::default());
    ashd_shell_core::bridge(handle.subscribe_views(), entity.clone(), cx);
    cx.set_global(LiveViewsGlobal(entity.clone()));
    entity
}

// ── key hints from keybinds.json ──────────────────────────────────────────────

#[derive(Deserialize, Clone, Debug, PartialEq)]
struct BindEntry {
    keys: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    action: String,
}

/// The project's real binds (`/etc/ashd/keybinds.json`, `$ASHD_KEYBINDS`), loaded once in
/// the background. Empty when the file is missing: then no hint is drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyBinds {
    binds: Vec<BindEntry>,
}

/// `$ASHD_KEYBINDS`, else `<etc>/keybinds.json` (same lookup as the cheatsheet).
pub fn keybinds_path() -> PathBuf {
    match std::env::var_os("ASHD_KEYBINDS").filter(|p| !p.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => ashd_tokens::state::etc_dir().join("keybinds.json"),
    }
}

/// The niri action a bind runs in `canvas` or strip mode: the matching child of
/// `if-canvas { a; b; }`, else the action itself (`None` = nothing in this mode).
fn action_for_mode(action: &str, canvas: bool) -> Option<&str> {
    let a = action.trim();
    let Some(rest) = a.strip_prefix("if-canvas") else { return Some(a) };
    let body = rest.trim().strip_prefix('{')?.trim_end().strip_suffix('}')?;
    let mut children = body.split(';').map(str::trim).filter(|c| !c.is_empty());
    let first = children.next();
    if canvas { first } else { children.next() }
}

impl KeyBinds {
    pub fn parse(json: &str) -> Self {
        Self { binds: serde_json::from_str(json).unwrap_or_default() }
    }

    /// Keys of the first bind that runs `action` (exact, or with arguments) in the given
    /// mode, e.g. `keys_for("focus-column-left", false)` → `Super+Left`.
    pub fn keys_for(&self, action: &str, canvas: bool) -> Option<&str> {
        let matches = |exact: bool| {
            self.binds.iter().find(|b| {
                action_for_mode(&b.action, canvas).is_some_and(|a| {
                    if exact { a == action } else { a.split_whitespace().next() == Some(action) }
                })
            })
        };
        matches(true).or_else(|| matches(false)).map(|b| b.keys.as_str())
    }

    /// Keys of the first bind called `title` ("Launcher", "Terminal"): for the binds that spawn
    /// something, whose action differs from machine to machine.
    pub fn keys_titled(&self, title: &str) -> Option<&str> {
        self.binds.iter().find(|b| b.title == title).map(|b| b.keys.as_str())
    }
}

struct KeyBindsGlobal(Entity<KeyBinds>);

impl Global for KeyBindsGlobal {}

/// The shared [`KeyBinds`] entity (read in the background on first use).
pub fn keybinds(cx: &mut App) -> Entity<KeyBinds> {
    if let Some(g) = cx.try_global::<KeyBindsGlobal>() {
        return g.0.clone();
    }
    let entity = cx.new(|_| KeyBinds::default());
    cx.set_global(KeyBindsGlobal(entity.clone()));
    let path = keybinds_path();
    let task = cx.background_spawn(async move { std::fs::read_to_string(&path).ok() });
    let weak = entity.downgrade();
    cx.spawn(async move |cx| {
        if let Some(text) = task.await {
            let binds = KeyBinds::parse(&text);
            let _ = weak.update(cx, |b, cx| {
                *b = binds;
                cx.notify();
            });
        }
    })
    .detach();
    entity
}

// ── the Scroll <-> Canvas swap ────────────────────────────────────────────────

/// The chips of a mode come in and go out when the workspace switches between Scroll and
/// Canvas: 280 ms out-cubic (TOKENS.md §9 "Scroll <-> Canvas"), cross-fading with the other
/// mode's chips. (GPUI cannot scale a div, so the spec's .96 / 1.04 scale is a 4 px travel.)
///
/// `ModeFade` keeps the last content while it leaves; the panel is live (its passive surface
/// exists) until the exit is over.
pub struct ModeFade<T> {
    shown: Option<T>,
    presence: Presence,
    /// The exit finished since the last [`Self::take_gone`].
    gone: bool,
}

/// What to draw: the content, its opacity, and the movement progress (0..=1).
pub struct Shown<T> {
    pub content: T,
    pub fade: f32,
    pub travel: f32,
    /// Leaving: not interactive.
    pub leaving: bool,
}

/// Travel (px) of the swap.
pub const SWAP_TRAVEL: f32 = 4.0;

fn mode_timing() -> Timing {
    Timing::new(timing::MODE_SWITCH, EASE_OUT_CUBIC)
}

impl<T: Clone> ModeFade<T> {
    /// What is there at start does not animate in.
    pub fn new(initial: Option<T>) -> Self {
        let now = std::time::Instant::now();
        let presence = if initial.is_some() {
            Presence::present(mode_timing(), mode_timing(), now)
        } else {
            Presence::absent(mode_timing(), mode_timing(), now)
        };
        Self { shown: initial, presence, gone: false }
    }

    /// The current content (`None`: the mode is not active).
    pub fn sync(&mut self, current: Option<&T>) {
        let now = std::time::Instant::now();
        match current {
            Some(c) => {
                if self.shown.is_none() || !self.presence.is_present() {
                    self.presence.set_present(true, now);
                }
                self.shown = Some(c.clone());
            }
            None => {
                if self.shown.is_some() && self.presence.is_present() {
                    self.presence.set_present(false, now);
                }
            }
        }
    }

    /// The panel's surface must exist: showing, or still leaving.
    pub fn is_live(&self) -> bool {
        self.shown.is_some()
    }

    /// What to draw now; `None` once nothing is left (then [`Self::take_gone`] says so once).
    pub fn view(&mut self) -> Option<Shown<T>> {
        let now = std::time::Instant::now();
        if self.shown.is_some() && self.presence.is_gone(now) {
            self.shown = None;
            self.gone = true;
        }
        let (fade, travel, leaving) = (self.presence.value(now), self.presence.movement(now), !self.presence.is_present());
        self.shown.clone().map(|content| Shown { content, fade, travel, leaving })
    }

    /// The exit just finished: the caller tells the overlay host to drop the surface.
    pub fn take_gone(&mut self) -> bool {
        std::mem::take(&mut self.gone)
    }

    /// Frames are needed (entering or leaving).
    pub fn animating(&self) -> bool {
        self.presence.is_animating(std::time::Instant::now())
    }
}

// ── idle hide ─────────────────────────────────────────────────────────────────

/// Idle hide of a passive canvas card ([`crate::visibility`]) with its one wake-up timer for
/// the end of the hold. The owner [`Self::poke`]s it on every change worth showing, calls
/// [`Self::frame`] once per render and draws at its opacity.
pub struct IdleHide {
    vis: Visibility,
    wake: Option<(Instant, Task<()>)>,
}

impl Default for IdleHide {
    fn default() -> Self {
        Self { vis: Visibility::new(Timings::current(), Instant::now()), wake: None }
    }
}

impl IdleHide {
    /// Something changed: show (again) and restart the hold.
    pub fn poke(&mut self) {
        self.vis.poke(Instant::now());
    }

    /// The pointer is over the card: it stays shown; leaving starts a new hold.
    pub fn set_hovered(&mut self, on: bool) {
        self.vis.set_hovered(on, Instant::now());
    }

    /// Nothing is shown: drop the pending wake-up.
    pub fn disarm(&mut self) {
        self.wake = None;
    }

    /// What to draw now. Asks for frames while the opacity moves and keeps one timer while
    /// it holds; `get` finds this state in the panel (the timer clears it before notifying,
    /// so a wake-up that comes early re-arms from the next render).
    pub fn frame<T: 'static>(&mut self, get: fn(&mut T) -> &mut IdleHide, window: &mut Window, cx: &mut Context<T>) -> Frame {
        self.vis.set_timings(Timings::current());
        let frame = self.vis.frame(Instant::now());
        if frame.animating {
            window.request_animation_frame();
        }
        match (frame.wake_at, self.wake.as_ref().map(|w| w.0)) {
            (None, _) => self.wake = None,
            (Some(a), Some(b)) if a == b => {}
            (Some(a), _) => {
                let delay = a.saturating_duration_since(Instant::now());
                let task = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(delay).await;
                    let _ = this.update(cx, |this, cx| {
                        get(this).wake = None;
                        cx.notify();
                    });
                });
                self.wake = Some((a, task));
            }
        }
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_area_matches_the_mockups() {
        use ashd_tokens::ThemeName;
        let out = size(px(1920.), px(1080.));
        let ash = Theme::get(ThemeName::Ash);
        assert_eq!(main_area(out, &ash, true), Bounds { origin: point(px(64.), px(0.)), size: size(px(1516.), px(1028.)) });
        // desk-06: floating, gap 10, rail 92
        let floating = Theme { layout: ashd_tokens::LayoutVariant::Floating, gap: px(10.), rail_w: px(92.), ..ash.clone() };
        assert_eq!(main_area(out, &floating, true), Bounds { origin: point(px(112.), px(10.)), size: size(px(1448.), px(998.)) });
        let a = main_area(out, &ash, false);
        assert_eq!(a.size.width, px(1856.));
    }

    #[test]
    fn key_hints_come_from_the_real_binds() {
        let json = r#"[
          {"keys":"Super+Left","niri":"Mod+Left","title":"Focus column left","group":"Columns","action":"focus-column-left"},
          {"keys":"Super+Right","niri":"Mod+Right","title":"Focus column right","group":"Columns","action":"focus-column-right"},
          {"keys":"Super+Shift+WheelScrollDown","niri":"x","title":"pan","group":"Columns","action":"if-canvas { canvas-pan-right; focus-column-right; }"},
          {"keys":"Super+Equal","niri":"x","title":"Zoom in","group":"Canvas","action":"if-canvas { canvas-zoom-in; set-column-width \"+10%\"; }"},
          {"keys":"Super+WheelScrollUp","niri":"x","title":"Zoom at cursor","group":"Canvas","action":"if-canvas { canvas-zoom-in at-cursor=true; focus-workspace-up; }"},
          {"keys":"Super+0","niri":"x","title":"Fit","group":"Canvas","action":"if-canvas { canvas-fit; center-column; }"},
          {"keys":"Super+Ctrl+0","niri":"x","title":"100%","group":"Canvas","action":"canvas-set-zoom 1.0"},
          {"keys":"Super+P","niri":"x","title":"planned","group":"Canvas","action":"planned"}
        ]"#;
        let b = KeyBinds::parse(json);
        assert_eq!(b.keys_for("focus-column-left", false), Some("Super+Left"));
        assert_eq!(b.keys_for("focus-column-right", false), Some("Super+Right"), "the plain bind is listed first");
        assert_eq!(b.keys_for("canvas-zoom-in", true), Some("Super+Equal"), "exact match wins over at-cursor");
        assert_eq!(b.keys_for("canvas-zoom-in", false), None, "the strip branch is set-column-width");
        assert_eq!(b.keys_for("center-column", false), Some("Super+0"));
        assert_eq!(b.keys_for("canvas-set-zoom", true), Some("Super+Ctrl+0"));
        assert_eq!(b.keys_for("canvas-pan-right", true), Some("Super+Shift+WheelScrollDown"));
        assert_eq!(b.keys_titled("Fit"), Some("Super+0"));
        assert_eq!(b.keys_titled("fit"), None);
        assert_eq!(KeyBinds::parse("not json"), KeyBinds::default());
    }

    #[test]
    fn if_canvas_children() {
        assert_eq!(action_for_mode("if-canvas { a b; c; }", true), Some("a b"));
        assert_eq!(action_for_mode("if-canvas { a b; c; }", false), Some("c"));
        assert_eq!(action_for_mode("if-canvas { a; }", false), None);
        assert_eq!(action_for_mode("focus-column-left", true), Some("focus-column-left"));
    }
}
