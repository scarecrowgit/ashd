//! Canvas minimap (board DeskCanvas): a 224×126 map 12 px from the bottom-right corner of
//! the main area (above the bar, left of a shown scratchpad) while the display's active workspace
//! is a canvas.
//!
//! - The whole canvas is on it: windows, regions and the view fit in, whatever their distance, and
//!   the frame is what the output shows now. (The board draws the view at a fixed size and cuts off
//!   what is far; the owner wants to see everything.) It follows the live `CanvasViewChanged`
//!   events.
//! - A line under the map, in the same box: the plane coordinates of the middle of the view, and
//!   the zoom.
//! - Windows are outlines, the focused one is filled with a `strong` outline; a pinned one has a
//!   small mark. Regions are hairlines.
//! - Input: click empty map = `canvas-pan-to` centred there; click a window =
//!   `canvas-fly-to-window`; drag the frame = continuous pan (one `canvas-pan-to` per frame);
//!   wheel = `canvas-zoom-in/out`.
//!
//! Only the map is inside `hit_area`; the rest of the output stays click-through. Re-renders only
//! for its own workspace's view/windows.
//!
//! Idle hide ([`visibility`]): the map is shown while the view changes (pan, zoom, a window
//! moved, resized, opened or closed, a switch to the workspace) and for 1.5 s afterwards,
//! then fades out over 250 ms; a new change fades it back in over 120 ms. It stays while the
//! pointer is over it or a drag runs. Once (nearly) transparent it leaves the input region,
//! and once hidden nothing renders until the next change.
//!
//! Owner: canvas UI.

/// The idle-hide state machine; it lives in the canvas HUD crate, shared with the edge hints.
pub use ashd_panel_canvas_hud::visibility;

mod classic;

use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    App, Bounds, Context, Entity, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point, Render, ScrollDelta,
    ScrollEvent, StatefulInteractiveElement as _, Styled as _, Task, Window, canvas, div, prelude::*, px,
};
use ashd_niri::{
    CanvasWindow, LiveViews, PlaneRect,
    canvas::{offset_centering, visible_plane_rect},
    niri_ipc::{Action, CanvasRegion, CanvasViewState},
};
use ashd_panel_canvas_hud::common::{self, ModeFade, SWAP_TRAVEL};
use ashd_shell_core::{Panel, PanelContext, PanelId, Placement, hit_area};
use ashd_ui::{Design, kit, theme};
use visibility::{Timings, Visibility};

/// The map, its 1 px border included, and its distance from the main area's bottom-right corner
/// (board DeskCanvas: 224×126 at `right: 12px; bottom: 64px` over a 52 px bar).
pub const MAP_W: f32 = 224.0;
pub const MAP_H: f32 = 126.0;
pub const MARGIN: f32 = 12.0;
/// Inside the border.
const INNER: (f64, f64) = (MAP_W as f64 - 2.0, MAP_H as f64 - 2.0);
/// The line with the coordinates under the map, its hairline included: the box is that much higher.
pub const FOOT_H: f32 = 22.0;
/// Padding around everything, as a share of its larger side.
const PAD_SHARE: f64 = 0.06;
/// A window is drawn and hit at least this large, and the frame of the view can be grabbed at least
/// this large: on a wide canvas both shrink to nothing.
const MARK_MIN: f64 = 4.0;
const GRAB_MIN: f64 = 12.0;
/// Wheel: pixels of smooth scrolling per zoom step, and the shortest time between steps.
const WHEEL_PX_PER_STEP: f32 = 40.0;
const WHEEL_COOLDOWN: Duration = Duration::from_millis(120);
const PIN_MARK: f32 = 4.0;

/// Plane → map transform: `map = (plane - origin) * scale + shift`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapXform {
    pub origin: (f64, f64),
    pub scale: f64,
    pub shift: (f64, f64),
}

impl MapXform {
    /// `bounds` (padded) as large as a map of `size` takes it, the aspect kept, in the middle.
    pub fn fit(bounds: PlaneRect, size: (f64, f64)) -> Self {
        let b = bounds.padded((bounds.w.max(bounds.h) * PAD_SHARE).max(1.0));
        let scale = (size.0 / b.w).min(size.1 / b.h);
        let shift = ((size.0 - b.w * scale) / 2.0, (size.1 - b.h * scale) / 2.0);
        Self { origin: (b.x, b.y), scale, shift }
    }

    pub fn to_map(&self, p: (f64, f64)) -> (f64, f64) {
        ((p.0 - self.origin.0) * self.scale + self.shift.0, (p.1 - self.origin.1) * self.scale + self.shift.1)
    }

    pub fn to_plane(&self, m: (f64, f64)) -> (f64, f64) {
        ((m.0 - self.shift.0) / self.scale + self.origin.0, (m.1 - self.shift.1) / self.scale + self.origin.1)
    }

    pub fn rect(&self, r: &PlaneRect) -> PlaneRect {
        let (x, y) = self.to_map((r.x, r.y));
        PlaneRect::new(x, y, r.w * self.scale, r.h * self.scale)
    }
}

/// The inside of the map in `design`.
fn map_size(design: Design) -> (f64, f64) {
    match design {
        Design::Classic => classic::MAP,
        Design::Lumen => INNER,
    }
}

/// The transform of a canvas on a map of `size`: windows ∪ regions ∪ the visible view.
pub fn map_xform(windows: &[CanvasWindow], view: Option<&CanvasViewState>, size: (f64, f64)) -> MapXform {
    let regions: &[CanvasRegion] = view.map(|v| v.regions.as_slice()).unwrap_or_default();
    let all = ashd_niri::canvas::bounds(windows, regions);
    let all = all.into_iter().chain(view.map(visible_plane_rect)).reduce(|a, b| a.union(&b));
    MapXform::fit(all.unwrap_or(PlaneRect::new(0.0, 0.0, 1920.0, 1080.0)), size)
}

/// `r` grown around its middle to at least `min` on both sides.
fn at_least(r: PlaneRect, min: f64) -> PlaneRect {
    let (w, h) = (r.w.max(min), r.h.max(min));
    PlaneRect::new(r.x - (w - r.w) / 2.0, r.y - (h - r.h) / 2.0, w, h)
}

/// "x 1234 y -56": the plane point in the middle of the view.
fn coordinates(view: &CanvasViewState) -> String {
    let (x, y) = visible_plane_rect(view).center();
    format!("x {} y {}", x.round() as i64, y.round() as i64)
}

/// What a press at map point `m` does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MapHit {
    /// Inside the viewport rect: start dragging it.
    Viewport,
    /// On a window (topmost wins; the focused one is drawn last).
    Window(u64),
    /// Empty map: centre the view on this plane point.
    Plane(f64, f64),
}

pub fn hit_test(m: (f64, f64), xf: &MapXform, windows: &[CanvasWindow], view: Option<&CanvasViewState>) -> MapHit {
    // A window inside the frame of the view wins: clicking one flies to it.
    if let Some(w) = draw_order(windows).iter().rev().find(|w| at_least(xf.rect(&w.rect), MARK_MIN).contains(m)) {
        return MapHit::Window(w.id);
    }
    if view.is_some_and(|v| at_least(xf.rect(&visible_plane_rect(v)), GRAB_MIN).contains(m)) {
        return MapHit::Viewport;
    }
    let p = xf.to_plane(m);
    MapHit::Plane(p.0, p.1)
}

/// Windows in drawing order: by id, the focused one last (on top).
fn draw_order(windows: &[CanvasWindow]) -> Vec<&CanvasWindow> {
    let mut v: Vec<_> = windows.iter().collect();
    v.sort_by_key(|w| (w.focused, w.id));
    v
}

// ── panel ─────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
struct MiniModel {
    workspace: u64,
    windows: Vec<CanvasWindow>,
}

struct Drag {
    start_mouse: Point<Pixels>,
    start_offset: (f64, f64),
    xform: MapXform,
    target: (f64, f64),
    /// A `canvas-pan-to` is scheduled for the next frame.
    scheduled: bool,
    /// The target moved since the last action.
    dirty: bool,
}

pub struct MinimapPanel {
    pub ctx: PanelContext,
    views: Entity<Arc<LiveViews>>,
    model: Option<MiniModel>,
    view: Option<CanvasViewState>,
    drag: Option<Drag>,
    /// Map content bounds (window coords) at the last paint.
    map_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    wheel_acc: f32,
    last_wheel: Option<Instant>,
    /// Idle-hide state machine (see [`visibility`]).
    vis: Visibility,
    /// The pointer is over the card (any part of it, not just a control).
    card_hovered: bool,
    /// The scratchpad visibility the card was last laid out for.
    scratch_seen: bool,
    /// The one pending wake-up for the end of the hold: when, and the timer.
    wake: Option<(Instant, Task<()>)>,
    /// The card comes and goes with the mode (Scroll <-> Canvas, 280 ms out-cubic); the last
    /// model and view are kept while it leaves.
    fade: ModeFade<(MiniModel, Option<CanvasViewState>)>,
    classic: classic::State,
}

impl MinimapPanel {
    fn compute(&self, cx: &App) -> Option<MiniModel> {
        let t = theme(cx);
        let d = common::display_ctx(&self.ctx, t, cx)?;
        let niri = self.ctx.niri.read(cx);
        if common::suppressed(&self.ctx, d.output.as_deref(), self.model.is_none(), cx) {
            return None;
        }
        let ws = common::active_workspace(niri, d.output.as_deref())?;
        if !niri.is_canvas(ws.id) {
            return None;
        }
        Some(MiniModel { workspace: ws.id, windows: niri.canvas_windows(ws.id) })
    }

    fn compute_view(&self, cx: &App) -> Option<CanvasViewState> {
        let ws = self.model.as_ref()?.workspace;
        self.views.read(cx).canvas(ws).cloned().or_else(|| self.ctx.niri.read(cx).canvas_view(ws).cloned())
    }

    /// Tell the mode fade what is shown now.
    fn sync_fade(&mut self) {
        let cur = self.model.clone().map(|m| (m, self.view.clone()));
        self.fade.sync(cur.as_ref());
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let next = self.compute(cx);
        let flips = next.is_some() != self.model.is_some();
        let changed = next != self.model;
        self.model = next;
        if self.model.is_none() {
            self.drag = None;
            self.card_hovered = false;
            self.vis.set_held(false, Instant::now());
            self.vis.set_hovered(false, Instant::now());
        }
        let view = self.compute_view(cx);
        if changed || view != self.view {
            self.view = view;
            if self.model.is_some() {
                self.vis.poke(Instant::now());
            }
            self.sync_fade();
            cx.notify();
        }
        if flips {
            self.ctx.shell.refresh_overlays(cx);
        }
    }

    fn refresh_view(&mut self, cx: &mut Context<Self>) {
        let view = self.compute_view(cx);
        if view != self.view {
            self.view = view;
            if self.model.is_some() {
                self.vis.poke(Instant::now());
            }
            self.sync_fade();
            cx.notify();
        }
    }

    /// The pointer entered / left the card: it stays shown while hovered.
    fn set_card_hovered(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.card_hovered != on {
            self.card_hovered = on;
            self.vis.set_hovered(on, Instant::now());
            cx.notify();
        }
    }

    /// Keep exactly one timer for the end of the hold (`None`: nothing to wake for).
    fn arm_wake(&mut self, at: Option<Instant>, cx: &mut Context<Self>) {
        match (at, self.wake.as_ref().map(|w| w.0)) {
            (None, _) => self.wake = None,
            (Some(a), Some(b)) if a == b => {}
            (Some(a), _) => {
                let delay = a.saturating_duration_since(Instant::now());
                let task = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(delay).await;
                    // Clear first: a wake-up that comes early re-arms from the next render.
                    let _ = this.update(cx, |this, cx| {
                        this.wake = None;
                        cx.notify();
                    });
                });
                self.wake = Some((a, task));
            }
        }
    }

    /// Run canvas actions on this display's workspace.
    fn act(&self, actions: Vec<Action>, cx: &mut App) {
        let Some(ws) = self.model.as_ref().map(|m| m.workspace) else { return };
        let focus = !self.ctx.niri.read(cx).workspaces.get(&ws).is_some_and(|w| w.is_focused);
        common::run_actions(&self.ctx.niri_handle, focus.then_some(ws), actions, cx);
    }

    fn xform(&self, cx: &App) -> Option<MapXform> {
        let m = self.model.as_ref()?;
        Some(self.drag.as_ref().map(|d| d.xform).unwrap_or_else(|| map_xform(&m.windows, self.view.as_ref(), map_size(theme(cx).design))))
    }

    fn on_map_down(&mut self, ev: &MouseDownEvent, cx: &mut Context<Self>) {
        let (Some(b), Some(xf), Some(m)) = (self.map_bounds.get(), self.xform(cx), self.model.as_ref()) else { return };
        let local = (f64::from(f32::from(ev.position.x - b.origin.x)), f64::from(f32::from(ev.position.y - b.origin.y)));
        match hit_test(local, &xf, &m.windows, self.view.as_ref()) {
            MapHit::Window(id) => self.act(vec![Action::CanvasFlyToWindow { id: Some(id) }], cx),
            MapHit::Plane(x, y) => {
                if let Some(v) = &self.view {
                    let (ox, oy) = offset_centering(v, (x, y));
                    self.act(vec![Action::CanvasPanTo { x: ox, y: oy }], cx);
                }
            }
            MapHit::Viewport => {
                if let Some(v) = &self.view {
                    self.vis.set_held(true, Instant::now());
                    self.drag = Some(Drag {
                        start_mouse: ev.position,
                        start_offset: v.target_offset,
                        xform: xf,
                        target: v.target_offset,
                        scheduled: false,
                        dirty: false,
                    });
                    cx.notify();
                }
            }
        }
    }

    fn on_drag_move(&mut self, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.drag.as_mut() else { return };
        let dx = f64::from(f32::from(pos.x - d.start_mouse.x)) / d.xform.scale;
        let dy = f64::from(f32::from(pos.y - d.start_mouse.y)) / d.xform.scale;
        d.target = (d.start_offset.0 + dx, d.start_offset.1 + dy);
        d.dirty = true;
        if !d.scheduled {
            d.scheduled = true;
            // One action per frame however fast the pointer reports.
            cx.on_next_frame(window, |this, _, cx| this.flush_drag(cx));
        }
    }

    fn flush_drag(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.drag.as_mut() else { return };
        d.scheduled = false;
        if !d.dirty {
            return;
        }
        d.dirty = false;
        let (x, y) = d.target;
        self.act(vec![Action::CanvasPanTo { x, y }], cx);
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.as_ref().is_some_and(|d| d.dirty) {
            if let Some(d) = self.drag.as_mut() {
                d.scheduled = false;
            }
            self.flush_drag(cx);
        }
        self.drag = None;
        self.vis.set_held(false, Instant::now());
        cx.notify();
    }

    fn on_wheel(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let dy = match ev.delta {
            ScrollDelta::Lines(p) => p.y * WHEEL_PX_PER_STEP,
            ScrollDelta::Pixels(p) => f32::from(p.y),
        };
        if dy * self.wheel_acc < 0.0 {
            self.wheel_acc = 0.0;
        }
        self.wheel_acc += dy;
        if self.wheel_acc.abs() < WHEEL_PX_PER_STEP {
            return;
        }
        let up = self.wheel_acc > 0.0;
        self.wheel_acc = 0.0;
        let now = Instant::now();
        if self.last_wheel.is_some_and(|t| now.duration_since(t) < WHEEL_COOLDOWN) {
            return;
        }
        self.last_wheel = Some(now);
        // Wheel up (positive y) zooms in, like the canvas binds.
        let action = if up { Action::CanvasZoomIn { at_cursor: false } } else { Action::CanvasZoomOut { at_cursor: false } };
        self.act(vec![action], cx);
    }
}

impl Panel for MinimapPanel {
    const ID: PanelId = PanelId("minimap");
    const PLACEMENT: Placement = Placement::Passive;

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let views = common::live_views(&ctx.niri_handle, cx);
        cx.observe(&ctx.niri, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&views, |this, _, cx| this.refresh_view(cx)).detach();
        if let Some(shell) = ctx.shell.entity() {
            // Scratchpad shown/hidden moves the card; any other shell change is not ours.
            cx.observe(&shell, |this, shell, cx| {
                this.refresh(cx);
                let shown = shell.read(cx).scratch_visible;
                if std::mem::replace(&mut this.scratch_seen, shown) != shown {
                    cx.notify();
                }
            })
            .detach();
        }
        let mut this = Self {
            ctx,
            views,
            model: None,
            view: None,
            drag: None,
            map_bounds: Rc::default(),
            wheel_acc: 0.0,
            last_wheel: None,
            vis: Visibility::new(Timings::current(), Instant::now()),
            card_hovered: false,
            scratch_seen: false,
            wake: None,
            fade: ModeFade::new(None),
            classic: classic::State::new(cx),
        };
        this.scratch_seen = this.ctx.shell.entity().is_some_and(|s| s.read(cx).scratch_visible);
        this.model = this.compute(cx);
        this.view = this.compute_view(cx);
        if this.model.is_some() {
            this.vis.poke(Instant::now());
        }
        this.fade = ModeFade::new(this.model.clone().map(|m| (m, this.view.clone())));
        this
    }

    fn is_live(&self, _cx: &App) -> bool {
        self.fade.is_live()
    }

    fn on_design(&mut self, _: Design, _: Option<&mut Window>, cx: &mut Context<Self>) {
        // The map has another size: a drag holds the scale of the old one.
        self.drag = None;
        self.vis.set_held(false, Instant::now());
        self.set_card_hovered(false, cx);
        self.classic.hover = Default::default();
        cx.notify();
    }
}

/// The card's input region: while it is (nearly) transparent it is left out, so the
/// invisible minimap never eats a click.
fn input_area(el: impl IntoElement, interactive: bool) -> gpui::Div {
    if interactive { hit_area(el) } else { div().relative().child(el) }
}

/// Clears the card hover when the pointer leaves the surface (no `on_hover(false)` reaches
/// the card then, GPUI-NOTES G8).
fn card_exit_reset(cx: &mut Context<MinimapPanel>) -> impl IntoElement {
    let this = cx.entity().downgrade();
    canvas(
        |_, _, _| {},
        move |_, _, window: &mut Window, _| {
            let this = this.clone();
            window.on_mouse_event(move |_: &MouseExitEvent, _, _, cx| {
                let _ = this.update(cx, |t, cx| t.set_card_hovered(false, cx));
            });
        },
    )
    .absolute()
    .size_0()
}

impl Render for MinimapPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl MinimapPanel {
    pub(crate) fn render_lumen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = div().size_full().relative();
        let shown = self.fade.view();
        if self.fade.animating() {
            window.request_animation_frame();
        }
        if self.fade.take_gone() {
            // the exit is over: the overlay host may drop the surface
            self.ctx.shell.refresh_overlays(cx);
        }
        let Some(common::Shown { content: (m, shown_view), fade, travel, leaving }) = shown else {
            self.wake = None;
            return root;
        };
        let t = theme(cx).clone();
        let Some(d) = common::display_ctx(&self.ctx, &t, cx) else { return root };

        // Idle hide: frames only while the opacity moves, one timer while it holds, and
        // nothing at all once it is hidden.
        self.vis.set_timings(Timings::current());
        let frame = self.vis.frame(Instant::now());
        if frame.animating {
            window.request_animation_frame();
        }
        self.arm_wake(frame.wake_at, cx);
        if !frame.drawn() {
            return root;
        }
        let interactive = frame.interactive() && !leaving;
        let view = shown_view;
        let right = d.area.origin.x + d.area.size.width - px(MARGIN);
        let bottom = d.area.origin.y + d.area.size.height - px(MARGIN);

        let regions: Vec<CanvasRegion> = view.as_ref().map(|v| v.regions.clone()).unwrap_or_default();
        let xf = self.xform(cx).unwrap_or_else(|| map_xform(&m.windows, view.as_ref(), INNER));
        let visible = view.as_ref().map(visible_plane_rect);

        // ── map content ──
        // on whole pixels: a hairline between two is two dim ones
        let rect_el = |r: PlaneRect| {
            let (x, y) = (r.x.round(), r.y.round());
            div()
                .absolute()
                .left(px(x as f32))
                .top(px(y as f32))
                .w(px((r.right().round() - x).max(2.0) as f32))
                .h(px((r.bottom().round() - y).max(2.0) as f32))
        };
        let region_els = regions.iter().map(|r| {
            rect_el(xf.rect(&PlaneRect::new(r.x, r.y, r.w, r.h))).border_1().border_color(t.line)
        });
        let window_els = draw_order(&m.windows)
            .into_iter()
            .map(|w| {
                let el = rect_el(at_least(xf.rect(&w.rect), MARK_MIN)).border_1();
                let el = if w.focused { el.bg(t.line_2).border_color(t.strong) } else { el.border_color(t.line_3) };
                el.when(w.pinned, |el| {
                    el.child(div().absolute().top(px(1.)).right(px(1.)).size(px(PIN_MARK)).bg(t.strong))
                })
            })
            .collect::<Vec<_>>();
        // brighter than the windows, of which there may be many around it
        let viewport_el = visible.map(|v| rect_el(at_least(xf.rect(&v), MARK_MIN)).border_1().border_color(t.fg_muted));
        let dragging = self.drag.is_some();
        let bounds_cell = self.map_bounds.clone();
        let this = cx.entity().downgrade();
        let recorder = canvas(
            move |bounds, _, _| bounds_cell.set(Some(bounds)),
            move |_, _, window, _| {
                if !dragging {
                    return;
                }
                // While dragging, follow the pointer anywhere on the surface (the press
                // keeps an implicit grab), and end on release wherever it happens.
                let mv = this.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        let _ = mv.update(cx, |t, cx| t.on_drag_move(e.position, window, cx));
                    }
                });
                let up = this.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        let _ = up.update(cx, |t, cx| t.end_drag(cx));
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let map = div()
            .id("minimap-map")
            .relative()
            .flex_none()
            .w(px(INNER.0 as f32))
            .h(px(INNER.1 as f32))
            .overflow_hidden()
            .cursor_pointer()
            .children(region_els)
            .children(window_els)
            .children(viewport_el)
            .child(recorder)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _, cx| this.on_map_down(ev, cx)));
        let foot = view.as_ref().map(|v| {
            let text = |s: String| kit::num(s, cx).text_color(t.subtle);
            div()
                .h(px(FOOT_H))
                .flex_none()
                .px(px(8.))
                .flex()
                .items_center()
                .justify_between()
                .border_t_1()
                .border_color(t.line)
                .child(text(coordinates(v)))
                .child(text(format!("{}%", (v.zoom * 100.0).round() as i64)))
        });
        let height = MAP_H + if foot.is_some() { FOOT_H } else { 0.0 };
        let map = div()
            .id("minimap-box")
            .w(px(MAP_W))
            .h(px(height))
            .flex()
            .flex_col()
            .bg(t.bg)
            .border_1()
            .border_color(t.line_2)
            .child(map)
            .children(foot)
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| this.on_wheel(ev, cx)));

        root.child(card_exit_reset(cx)).child(
            div()
                .absolute()
                .left(right - px(MAP_W))
                .top(bottom - px(height) + px(SWAP_TRAVEL * (1.0 - travel)))
                .opacity(frame.opacity * fade)
                .child(
                    input_area(map, interactive)
                        .id("minimap-area")
                        .on_hover(cx.listener(|this, inside: &bool, _, cx| this.set_card_hovered(*inside, cx))),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(id: u64, x: f64, y: f64, w: f64, h: f64, focused: bool) -> CanvasWindow {
        CanvasWindow { id, rect: PlaneRect::new(x, y, w, h), focused, pinned: false }
    }

    fn view(offset: (f64, f64), zoom: f64) -> CanvasViewState {
        CanvasViewState {
            workspace_id: 1,
            offset,
            zoom,
            target_offset: offset,
            target_zoom: zoom,
            view_size: (1920.0, 1080.0),
            animating: false,
            regions: vec![],
        }
    }

    fn inside(r: &PlaneRect) -> bool {
        r.x >= -1e-6 && r.y >= -1e-6 && r.right() <= INNER.0 + 1e-6 && r.bottom() <= INNER.1 + 1e-6
    }

    /// The owner: "I want to see more, as on the old map". Every window is on it, however far.
    #[test]
    fn the_whole_canvas_is_on_the_map() {
        let v = view((0.0, 0.0), 0.62);
        for far in [3_000.0, 20_000.0, 90_000.0] {
            let windows = [win(1, 100.0, 100.0, 900.0, 700.0, true), win(2, far, -far / 3.0, 800.0, 600.0, false), win(3, -far, 40.0, 800.0, 600.0, false)];
            let xf = map_xform(&windows, Some(&v), INNER);
            for w in &windows {
                assert!(inside(&at_least(xf.rect(&w.rect), MARK_MIN)), "{far}: {:?}", xf.rect(&w.rect));
            }
            assert!(inside(&xf.rect(&visible_plane_rect(&v))));
        }
        // a region counts as well
        let mut v = view((0.0, 0.0), 1.0);
        v.regions = vec![CanvasRegion { name: "refs".into(), x: 9000.0, y: 0.0, w: 500.0, h: 500.0 }];
        assert!(inside(&map_xform(&[], Some(&v), INNER).rect(&PlaneRect::new(9000.0, 0.0, 500.0, 500.0))));
    }

    /// Everything in sight: the frame is as large as on the board DeskCanvas (180 px wide).
    #[test]
    fn a_canvas_in_one_view_looks_as_on_the_board() {
        let mut v = view((5000.0, -300.0), 0.62);
        v.view_size = (1856.0, 1028.0);
        let r = map_xform(&[win(1, 5400.0, 0.0, 900.0, 700.0, true)], Some(&v), INNER).rect(&visible_plane_rect(&v));
        assert!((r.w - 180.0).abs() < 5.0 && inside(&r), "{r:?}");
        assert!((r.x + r.w / 2.0 - INNER.0 / 2.0).abs() < 1e-6, "in the middle");
    }

    #[test]
    fn far_apart_everything_can_still_be_hit() {
        let windows = [win(1, 0.0, 0.0, 400.0, 300.0, false), win(2, 90_000.0, 0.0, 400.0, 300.0, false)];
        let v = view((40_000.0, 0.0), 1.0);
        let xf = map_xform(&windows, Some(&v), INNER);
        let near = |id: usize, d: f64| {
            let c = xf.to_map(windows[id].rect.center());
            hit_test((c.0 + d, c.1), &xf, &windows, Some(&v))
        };
        assert_eq!((near(0, 1.5), near(1, -1.5)), (MapHit::Window(1), MapHit::Window(2)));
        let c = xf.to_map(visible_plane_rect(&v).center());
        assert_eq!(hit_test((c.0 + 5.0, c.1 - 5.0), &xf, &windows, Some(&v)), MapHit::Viewport);
        assert!(matches!(hit_test((c.0 + 8.0, c.1), &xf, &windows, Some(&v)), MapHit::Plane(..)));
    }

    /// As the old minimap printed them.
    #[test]
    fn the_coordinates_are_the_middle_of_the_view() {
        assert_eq!(coordinates(&view((0.0, 0.0), 1.0)), "x 960 y 540");
        assert_eq!(coordinates(&view((-5000.4, 100.0), 0.5)), "x -3080 y 1180");
    }

    #[test]
    fn transform_round_trips() {
        let xf = map_xform(&[], Some(&view((640.0, -90.0), 0.5)), INNER);
        let p = (1234.0, -56.0);
        let back = xf.to_plane(xf.to_map(p));
        assert!((back.0 - p.0).abs() < 1e-9 && (back.1 - p.1).abs() < 1e-9);
        assert_eq!(map_xform(&[], None, INNER), MapXform::fit(PlaneRect::new(0.0, 0.0, 1920.0, 1080.0), INNER));
    }

    #[test]
    fn presses_hit_windows_viewport_or_plane() {
        let windows = [win(1, 0.0, 0.0, 1000.0, 800.0, false), win(2, 500.0, 0.0, 400.0, 300.0, true), win(3, 3000.0, 2000.0, 400.0, 300.0, false)];
        let v = view((0.0, 0.0), 1.0); // shows 0..1920 × 0..1080
        let xf = map_xform(&windows, Some(&v), INNER);
        let at = |p: (f64, f64)| hit_test(xf.to_map(p), &xf, &windows, Some(&v));
        assert_eq!(at((600.0, 100.0)), MapHit::Window(2), "focused window is on top");
        assert_eq!(at((100.0, 100.0)), MapHit::Window(1));
        assert_eq!(at((1500.0, 900.0)), MapHit::Viewport);
        assert_eq!(at((3100.0, 2100.0)), MapHit::Window(3));
        match at((2500.0, 1500.0)) {
            MapHit::Plane(x, y) => assert!((x - 2500.0).abs() < 1e-6 && (y - 1500.0).abs() < 1e-6),
            other => panic!("{other:?}"),
        }
    }
}
