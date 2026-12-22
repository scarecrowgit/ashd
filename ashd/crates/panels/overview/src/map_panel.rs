//! The canvas map (`CanvasMapPanel`, id `canvas-map`): what it shows and does. A modal over the
//! whole output with the plane of one canvas workspace; the page itself is `map.rs`.
//!
//! Opened with `ashd overview --map` or Tab in the search surface. Groups are fly targets (fit),
//! saved views 1–5 (`ashd_tokens::canvas_views`, Ctrl+N saves), `[` `]` walk the jump history
//! (dotted trail), windows nearest first, arrows pan (Shift further), `+` `−` zoom, `f` fits all, a
//! click on the map flies there, Enter / a double click focuses a window. Tab goes to the
//! overview, Escape closes the map.
//!
//! It also answers `Request::CanvasView` (`ashd canvas-view N [--save]`), open or closed.

use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{App, AppContext as _, Bounds, Context, Entity, FocusHandle, KeyDownEvent, Pixels, Window};
use ashd_ipc::{CanvasViewOp, OverviewPage, PanelOp, Request, Response};
use ashd_niri::{
    LiveViews, NiriState, PlaneRect,
    canvas::{fit_zoom, target_center, target_plane_rect},
    niri_ipc::{Action, CanvasViewState},
};
use ashd_panel_canvas_hud::common;
use ashd_shell_core::{ModalStyle, Panel, PanelContext, PanelId, Placement, window_shots};
use ashd_tokens::canvas_views::{self, CanvasViews, SavedView};

use crate::{
    build_model, focus_actions, geom,
    model::{self, Model},
    nav::{self, Flight},
};

/// One jump of the canvas map: canvas, centre, zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jump {
    pub ws: u64,
    pub center: (f64, f64),
    pub zoom: f64,
}

/// Jumps kept for `[` / `]`.
const HISTORY_MAX: usize = 30;

pub struct CanvasMapPanel {
    pub(crate) ctx: PanelContext,
    views: Entity<Arc<LiveViews>>,
    pub(crate) model: Model,
    pub(crate) sel: Option<u64>,
    pub(crate) focus: FocusHandle,
    pub(crate) saved: CanvasViews,
    pub(crate) history: Vec<Jump>,
    pub(crate) hist_ix: usize,
    pub(crate) toast: Option<String>,
    toast_seq: u64,
    pub(crate) open: bool,
    /// Screen bounds of the map (for clicks), recorded while painting.
    pub(crate) map_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Live pictures of the windows (the app's glyph until one arrives).
    pub(crate) shots: window_shots::Thumbs,
    /// Counts openings, so a refresh loop of an earlier one stops.
    open_seq: u64,
    /// Device scale of the modal's display (picture resolution).
    scale: f32,
}

impl CanvasMapPanel {
    fn build_model(&self, cx: &App) -> Model {
        build_model(&self.ctx, self.views.read(cx), cx)
    }

    /// Rebuild while open; redraw only on a change.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let m = self.build_model(cx);
        if m != self.model {
            self.model = m;
            if self.sel.is_none_or(|s| !self.model.wins.contains_key(&s)) {
                self.sel = self.model.initial();
            }
            let wins = &self.model.wins;
            for old in self.shots.retain(|id| wins.contains_key(&id)) {
                cx.drop_image(old, None);
            }
            self.want_shots(cx);
            cx.notify();
        }
    }

    // ── pictures ──────────────────────────────────────────────────────────────

    /// Queue pictures of the windows on the map, the selected one first.
    fn want_shots(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let Some(canvas) = self.model.map_canvas(self.sel).and_then(|r| r.canvas.as_ref()) else { return };
        let mut ids: Vec<u64> = canvas.windows.iter().map(|(id, _)| *id).collect();
        ids.sort_by_key(|id| Some(*id) != self.sel);
        self.shots.want(ids, Instant::now());
        self.pump_shots(cx);
    }

    /// Take the next queued picture (one at a time: niri renders it on its main thread).
    fn pump_shots(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.shots.start_next() else { return };
        let (path, action) = window_shots::request(id);
        let handle = self.ctx.niri_handle.clone();
        let s = self.scale.max(1.0);
        let max = ((geom::SHOT_MAX_W * s).round() as u32, (geom::SHOT_MAX_H * s).round() as u32);
        cx.spawn(async move |this, cx| {
            let ok = handle.action(action).await.is_ok();
            let image = if ok { cx.background_executor().spawn(async move { window_shots::load(&path, max) }).await } else { None };
            this.update(cx, |this, cx| {
                if let Some(old) = this.shots.finish(id, image, Instant::now()) {
                    cx.drop_image(old, None);
                }
                cx.notify();
                if this.open {
                    this.pump_shots(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Retake the pictures every `window_shots::REFRESH` while this opening lasts.
    fn shots_loop(&mut self, cx: &mut Context<Self>) {
        let seq = self.open_seq;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(window_shots::REFRESH).await;
                let live = this
                    .update(cx, |this, cx| {
                        let live = this.open && this.open_seq == seq;
                        if live {
                            this.want_shots(cx);
                        }
                        live
                    })
                    .unwrap_or(false);
                if !live {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn select(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.sel != Some(id) {
            self.sel = Some(id);
            cx.notify();
        }
    }

    pub(crate) fn show_toast(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.toast = Some(text.into());
        self.toast_seq += 1;
        let seq = self.toast_seq;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(geom::TOAST_MS)).await;
            this.update(cx, |this, cx| {
                if this.toast_seq == seq {
                    this.toast = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.ctx.shell.close_modal(cx);
    }

    /// Tab: niri's overview. Its search surface takes the map's place.
    pub(crate) fn open_overview(&self) {
        self.ctx.niri_handle.send_action(Action::OpenOverview {});
    }

    /// Focus window `id` and close the map.
    pub(crate) fn focus_window(&mut self, id: u64, cx: &mut Context<Self>) {
        nav::run(&self.ctx.niri_handle, None, focus_actions(&self.model, id), cx);
        self.close(cx);
    }

    // ── the canvas ────────────────────────────────────────────────────────────

    /// The canvas the map shows and its settled view.
    pub(crate) fn map_target(&self) -> Option<(u64, bool, Option<CanvasViewState>)> {
        let row = self.model.map_canvas(self.sel)?;
        Some((row.ws, row.focused, row.canvas.as_ref().and_then(|c| c.view.clone())))
    }

    /// Canvas `ws`: focused?, its settled view.
    fn canvas_of(&self, ws: u64) -> Option<(bool, Option<CanvasViewState>)> {
        let row = self.model.row(ws)?;
        Some((row.focused, row.canvas.as_ref()?.view.clone()))
    }

    /// Remember where canvas `ws` is now (the start of the trail).
    fn note_view_of(&mut self, ws: u64) {
        let Some((_, Some(view))) = self.canvas_of(ws) else { return };
        let here = Jump { ws, center: target_center(&view), zoom: view.target_zoom };
        if self.history.get(self.hist_ix).is_none_or(|j| j.ws != ws || !same_spot(j, &here)) {
            self.push_jump(here);
        }
    }

    /// Remember where the map's canvas is now.
    fn note_current_view(&mut self) {
        if let Some((ws, _, _)) = self.map_target() {
            self.note_view_of(ws);
        }
    }

    fn push_jump(&mut self, j: Jump) {
        if !self.history.is_empty() {
            self.history.truncate(self.hist_ix + 1);
        }
        self.history.push(j);
        if self.history.len() > HISTORY_MAX {
            let extra = self.history.len() - HISTORY_MAX;
            self.history.drain(..extra);
        }
        self.hist_ix = self.history.len() - 1;
    }

    /// Fly canvas `ws` to `center` (and `zoom`), recorded in the jump history.
    pub(crate) fn fly_on(&mut self, ws: u64, center: (f64, f64), zoom: Option<f64>, cx: &mut Context<Self>) {
        let Some((focused, view)) = self.canvas_of(ws) else { return };
        self.note_view_of(ws);
        let z = zoom.or(view.as_ref().map(|v| v.target_zoom)).unwrap_or(1.0);
        self.push_jump(Jump { ws, center, zoom: z });
        nav::fly(&self.ctx.niri_handle, !focused, Flight { ws, center, zoom }, cx);
        cx.notify();
    }

    /// Fit `rect` (a group, everything) into canvas `ws`'s view.
    pub(crate) fn fly_fit_on(&mut self, ws: u64, rect: PlaneRect, pad: f64, cx: &mut Context<Self>) {
        let Some((_, Some(view))) = self.canvas_of(ws) else { return };
        let zoom = fit_zoom(&view, &rect, pad);
        self.fly_on(ws, rect.center(), zoom, cx);
    }

    /// Fly the map's canvas.
    pub(crate) fn fly_to(&mut self, center: (f64, f64), zoom: Option<f64>, cx: &mut Context<Self>) {
        if let Some((ws, _, _)) = self.map_target() {
            self.fly_on(ws, center, zoom, cx);
        }
    }

    pub(crate) fn fly_fit(&mut self, rect: PlaneRect, pad: f64, cx: &mut Context<Self>) {
        if let Some((ws, _, _)) = self.map_target() {
            self.fly_fit_on(ws, rect, pad, cx);
        }
    }

    pub(crate) fn fit_all(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.model.map_canvas(self.sel).and_then(|r| r.canvas.as_ref()).and_then(|c| {
            c.windows.iter().map(|(_, r)| *r).reduce(|a, b| a.union(&b))
        }) else {
            return;
        };
        self.fly_fit(b, 1.06, cx);
    }

    /// Pan by a share of the visible size (not recorded: arrows are steps, not jumps).
    fn pan(&mut self, dx: f64, dy: f64, far: bool, cx: &mut Context<Self>) {
        let Some((ws, focused, Some(view))) = self.map_target() else { return };
        let r = target_plane_rect(&view);
        let k = if far { 0.75 } else { 0.25 };
        let (c0, c1) = r.center();
        let center = (c0 + dx * r.w * k, c1 + dy * r.h * k);
        nav::fly(&self.ctx.niri_handle, !focused, Flight { ws, center, zoom: None }, cx);
    }

    pub(crate) fn zoom_step(&mut self, zoom_in: bool, cx: &mut Context<Self>) {
        let Some((ws, focused, _)) = self.map_target() else { return };
        let a = if zoom_in { Action::CanvasZoomIn { at_cursor: false } } else { Action::CanvasZoomOut { at_cursor: false } };
        nav::run(&self.ctx.niri_handle, (!focused).then_some(ws), vec![a], cx);
    }

    pub(crate) fn history_step(&mut self, d: i32, cx: &mut Context<Self>) {
        let j = self.hist_ix as i32 + d;
        if j < 0 || j as usize >= self.history.len() {
            return;
        }
        self.hist_ix = j as usize;
        let jump = self.history[self.hist_ix];
        let focused = self.model.row(jump.ws).is_some_and(|r| r.focused);
        nav::fly(&self.ctx.niri_handle, !focused, Flight { ws: jump.ws, center: jump.center, zoom: Some(jump.zoom) }, cx);
        cx.notify();
    }

    /// The saved-views key of the map's canvas.
    pub(crate) fn map_key_name(&self) -> Option<String> {
        let row = self.model.map_canvas(self.sel)?;
        let name = self.ctx_niri_name(row.ws);
        Some(canvas_views::canvas_key(name.as_deref(), Some(&row.output), row.number))
    }

    fn ctx_niri_name(&self, ws: u64) -> Option<String> {
        self.model.row(ws).and_then(|r| r.name.clone())
    }

    pub(crate) fn go_view(&mut self, slot: u8, cx: &mut Context<Self>) {
        let Some(key) = self.map_key_name() else { return };
        match self.saved.get(&key, slot) {
            Some(v) => self.fly_to((v.cx, v.cy), Some(v.zoom), cx),
            None => self.show_toast(format!("view {slot} is empty · Ctrl+{slot} saves"), cx),
        }
    }

    pub(crate) fn save_view(&mut self, slot: u8, cx: &mut Context<Self>) {
        let (Some(key), Some((_, _, Some(view)))) = (self.map_key_name(), self.map_target()) else { return };
        let (cx0, cy0) = target_center(&view);
        self.saved.set(&key, slot, SavedView { cx: cx0, cy: cy0, zoom: view.target_zoom });
        self.persist_views(cx);
        self.show_toast(format!("view {slot} saved"), cx);
    }

    /// The next free slot (else 5), for "save this view".
    pub(crate) fn save_next(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.map_key_name() else { return };
        let slots = self.saved.slots(&key);
        let slot = slots.iter().position(Option::is_none).map_or(canvas_views::SLOTS, |i| i as u8 + 1);
        self.save_view(slot, cx);
    }

    fn persist_views(&self, cx: &mut Context<Self>) {
        let all = self.saved.clone();
        cx.background_spawn(async move {
            let path = canvas_views::path();
            if let Err(e) = all.save(&path) {
                tracing::warn!("overview: cannot write {}: {e}", path.display());
            }
        })
        .detach();
    }

    fn reload_views(&self, cx: &mut Context<Self>) {
        let task = cx.background_spawn(async { CanvasViews::load(&canvas_views::path()) });
        cx.spawn(async move |this, cx| {
            let views = task.await;
            this.update(cx, |this, cx| {
                if this.saved != views {
                    this.saved = views;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn on_key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = k.modifiers;
        if m.alt || m.platform || m.function {
            return;
        }
        let key = k.key.as_str();
        let (shift, ctrl) = (m.shift, m.control);
        let digit = digit_of(key, k.key_char.as_deref());
        if let Some(n) = digit.filter(|n| (1..=canvas_views::SLOTS as usize).contains(n)) {
            if ctrl { self.save_view(n as u8, cx) } else { self.go_view(n as u8, cx) }
            return;
        }
        if ctrl {
            return;
        }
        match key {
            "left" => self.pan(-1.0, 0.0, shift, cx),
            "right" => self.pan(1.0, 0.0, shift, cx),
            "up" => self.pan(0.0, -1.0, shift, cx),
            "down" => self.pan(0.0, 1.0, shift, cx),
            "=" | "+" | "plus" | "equal" => self.zoom_step(true, cx),
            "-" | "minus" => self.zoom_step(false, cx),
            "f" => self.fit_all(cx),
            "[" | "bracketleft" => self.history_step(-1, cx),
            "]" | "bracketright" => self.history_step(1, cx),
            "tab" | "m" => self.open_overview(),
            "enter" => {
                if let Some(id) = self.sel {
                    self.focus_window(id, cx);
                }
            }
            "n" => {
                // the nearest window that is not the closest one
                let next = self.model.map_canvas(self.sel).and_then(|r| r.canvas.as_ref()).and_then(|c| model::nearest(c).get(1).map(|x| x.0));
                if let Some(id) = next {
                    self.focus_window(id, cx);
                }
            }
            _ => {}
        }
    }

    // ── saved views over IPC (works while closed) ─────────────────────────────

    fn canvas_view_request(&mut self, op: CanvasViewOp, cx: &mut Context<Self>) -> Response {
        let slot = match op {
            CanvasViewOp::Go(n) | CanvasViewOp::Save(n) => n,
        };
        if !canvas_views::valid_slot(slot) {
            return Response::error(format!("view {slot}: views are 1 to {}", canvas_views::SLOTS));
        }
        let niri: &NiriState = self.ctx.niri.read(cx);
        let Some(ws) = niri.focused_workspace().cloned() else { return Response::error("canvas views unavailable: no focused workspace") };
        if !niri.is_canvas(ws.id) {
            return Response::error("canvas views unavailable: the focused workspace is not a canvas");
        }
        let key = canvas_views::canvas_key(ws.name.as_deref(), ws.output.as_deref(), niri.visible_number(ws.id));
        let view = self.views.read(cx).canvas(ws.id).cloned().or_else(|| niri.canvas_view(ws.id).cloned());
        match op {
            CanvasViewOp::Save(n) => {
                let Some(view) = view else { return Response::error("niri reports no view for the focused canvas") };
                let (x, y) = target_center(&view);
                self.saved.set(&key, n, SavedView { cx: x, cy: y, zoom: view.target_zoom });
                self.persist_views(cx);
                if self.open {
                    self.show_toast(format!("view {n} saved"), cx);
                }
                Response::Ok
            }
            CanvasViewOp::Go(n) => {
                let Some(v) = self.saved.get(&key, n) else { return Response::error(format!("no view {n} saved for {key}")) };
                nav::fly(&self.ctx.niri_handle, false, Flight { ws: ws.id, center: (v.cx, v.cy), zoom: Some(v.zoom) }, cx);
                Response::Ok
            }
        }
    }
}

fn same_spot(a: &Jump, b: &Jump) -> bool {
    (a.center.0 - b.center.0).abs() < 5.0 && (a.center.1 - b.center.1).abs() < 5.0 && (a.zoom - b.zoom).abs() < 0.01
}

/// The digit of a number key; Shift+digit may arrive as its symbol (US layout).
fn digit_of(key: &str, key_char: Option<&str>) -> Option<usize> {
    const SHIFTED: [&str; 10] = [")", "!", "@", "#", "$", "%", "^", "&", "*", "("];
    let one = |s: &str| s.parse::<usize>().ok().filter(|n| *n <= 9).or_else(|| SHIFTED.iter().position(|x| *x == s));
    one(key).or_else(|| key_char.and_then(one).filter(|_| key.chars().count() == 1))
}

impl Panel for CanvasMapPanel {
    const ID: PanelId = PanelId("canvas-map");
    // the page draws its own 97 % background
    const PLACEMENT: Placement = Placement::Modal(ModalStyle::PLAIN);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let views = common::live_views(&ctx.niri_handle, cx);
        cx.observe(&ctx.niri, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&views, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&ctx.services.apps.state, |this, _, cx| this.refresh(cx)).detach();
        let this = Self {
            ctx,
            views,
            model: Model::default(),
            sel: None,
            focus: cx.focus_handle(),
            saved: CanvasViews::default(),
            history: Vec::new(),
            hist_ix: 0,
            toast: None,
            toast_seq: 0,
            open: false,
            map_bounds: Rc::new(Cell::new(None)),
            shots: window_shots::Thumbs::default(),
            open_seq: 0,
            scale: 1.0,
        };
        cx.background_spawn(async { window_shots::prepare() }).detach();
        this.reload_views(cx);
        this
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        match request {
            // `--close` for the overview gets here only while the map is open.
            Request::Overview { op, page } if *page == OverviewPage::Map || *op == PanelOp::Close => {
                let open = self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID);
                match (op, open) {
                    (PanelOp::Close | PanelOp::Toggle, true) => self.close(cx),
                    (PanelOp::Open, true) => {}
                    // Something else is open (or nothing): leave it alone.
                    (PanelOp::Close, false) => {}
                    (PanelOp::Open | PanelOp::Toggle, false) => self.ctx.shell.open_modal(Self::ID, None, cx),
                }
                Some(Response::Ok)
            }
            Request::CanvasView(op) => Some(self.canvas_view_request(*op, cx)),
            _ => None,
        }
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        self.model = self.build_model(cx);
        self.sel = self.model.initial();
        self.toast = None;
        self.reload_views(cx);
        self.note_current_view();
        self.focus.focus(window, cx);
        self.scale = window.scale_factor();
        self.open_seq += 1;
        self.want_shots(cx);
        self.shots_loop(cx);
        cx.notify();
    }

    fn on_close(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        self.shots.cancel();
        self.toast = None;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits() {
        assert_eq!(digit_of("3", Some("3")), Some(3));
        assert_eq!(digit_of("3", Some("#")), Some(3), "shift+3 keeps the key");
        assert_eq!(digit_of("#", Some("#")), Some(3), "or arrives as its symbol");
        assert_eq!(digit_of("a", Some("a")), None);
        assert_eq!(digit_of("left", None), None);
    }

    #[test]
    fn jumps_compare_by_spot() {
        let a = Jump { ws: 1, center: (0.0, 0.0), zoom: 0.5 };
        assert!(same_spot(&a, &Jump { center: (3.0, -2.0), ..a }));
        assert!(!same_spot(&a, &Jump { zoom: 0.6, ..a }));
    }
}
