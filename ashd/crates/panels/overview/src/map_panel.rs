//! The canvas map (`CanvasMapPanel`, id `canvas-map`): what it shows and does. A modal over the main
//! area with the plane of one canvas workspace; the page itself is `map.rs`, the keys `map_keys.rs`.
//!
//! Opened with `ashd overview --map` or Tab in the search surface. Typing dims the windows that do
//! not match and chooses the first that does. A click chooses a window, Enter or a double click
//! goes there; a click on the empty plane flies there, on the name of a group fits it. Saved views
//! 1–5 (`ashd_tokens::canvas_views`, Ctrl+N saves), `[` `]` walk the jump history (dashed trail),
//! arrows pan (Shift further), `+` `−` zoom, `0` fits everything, `p` pins the chosen window to the
//! screen. Tab goes to the overview, Escape clears the search, then closes the map.
//!
//! The rail and the bar stay usable (`ModalInput::Hits`): when another workspace gets the focus the
//! map shows that one, or closes when it is no canvas.
//!
//! It also answers `Request::CanvasView` (`ashd canvas-view N [--save]`), open or closed.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{App, AppContext as _, Context, Entity, FocusHandle, KeyDownEvent, Subscription, Window};
use ashd_ipc::{CanvasViewOp, OverviewPage, PanelOp, Request, Response};
use ashd_niri::{
    LiveViews, NiriState, PlaneRect,
    canvas::{fit_zoom, target_center, target_plane_rect},
    niri_ipc::{Action, CanvasViewState},
};
use ashd_panel_canvas_hud::common::{self, KeyBinds};
use ashd_shell_core::{ModalInput, ModalStyle, Panel, PanelContext, PanelId, PanelMotion, Placement};
use ashd_ui::{Design, theme};
use ashd_tokens::canvas_views::{self, CanvasViews, SavedView};

use crate::{
    aside::Aside,
    build_model, classic, focus_actions, geom,
    keys::Query,
    map_keys::{self, Cmd},
    model::{self, Model, Row},
    nav::{self, Flight},
    search,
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
    pub(crate) query: Query,
    /// The windows of the canvas that match the query.
    pub(crate) matches: Vec<u64>,
    /// The focused workspace, and whether it is a canvas without windows.
    here: Option<u64>,
    pub(crate) here_is_empty: bool,
    pub(crate) binds: Entity<KeyBinds>,
    /// The key hints and a toast want the same corner.
    pub(crate) aside: Aside,
    /// Tells the query when the map gets the keyboard.
    keyboard: Option<Subscription>,
    pub(crate) saved: CanvasViews,
    pub(crate) history: Vec<Jump>,
    pub(crate) hist_ix: usize,
    pub(crate) toast: Option<String>,
    toast_seq: u64,
    pub(crate) open: bool,
    pub(crate) classic: classic::MapState,
}

impl CanvasMapPanel {
    /// Read the windows, and where the focus is.
    fn read(&mut self, cx: &App) -> Model {
        let niri = self.ctx.niri.read(cx);
        self.here = niri.focused_workspace().map(|w| w.id);
        self.here_is_empty = self.here.is_some_and(|ws| niri.is_canvas(ws) && niri.windows_on(ws).is_empty());
        build_model(&self.ctx, self.views.read(cx), cx)
    }

    /// Rebuild while open; redraw only on a change.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let (was, was_empty) = (self.here, self.here_is_empty);
        let m = self.read(cx);
        let changed = m != self.model || self.here_is_empty != was_empty;
        self.model = m;
        let shown = self.row().map(|r| r.ws);
        if self.here != was && self.here != shown {
            // The user went to another workspace, with the rail or a key of niri.
            let canvas = self.here.and_then(|ws| self.model.row(ws)).is_some_and(|r| r.canvas.is_some());
            if !canvas && !self.here_is_empty {
                return self.close(cx);
            }
            self.sel = None;
        }
        if changed || self.here != was {
            if self.sel.is_none_or(|s| !self.model.wins.contains_key(&s)) {
                self.sel = self.model.initial_on_map();
            }
            self.search(false);
            self.classic_refreshed(cx);
            cx.notify();
        }
    }

    /// The query (`typed`) or the windows changed. Typing chooses the first match again.
    fn search(&mut self, typed: bool) {
        self.matches = self.row().map(|r| search::on_canvas(&self.model, r, self.query.text())).unwrap_or_default();
        if !self.matches.is_empty() && (typed || self.sel.is_none_or(|id| !self.matches.contains(&id))) {
            self.sel = self.matches.first().copied();
        }
    }

    pub(crate) fn searching(&self) -> bool {
        !self.query.text().trim().is_empty()
    }

    /// Whether the search leaves window `id` out: its tile is dimmed and no key goes there.
    pub(crate) fn dimmed(&self, id: u64) -> bool {
        self.searching() && !self.matches.contains(&id)
    }

    /// The canvas the map shows; none on a canvas without windows.
    pub(crate) fn row(&self) -> Option<&Row> {
        if self.here_is_empty { None } else { self.model.map_canvas(self.sel) }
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

    fn look_aside(&mut self, cx: &mut Context<Self>) {
        let ctx = self.ctx.clone();
        Aside::look(self, |this| &mut this.aside, |this| this.open, &ctx, cx);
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
        let row = self.row()?;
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
        let Some(b) = self.row().and_then(|r| r.canvas.as_ref()).and_then(|c| {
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
        let row = self.row()?;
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
            None => self.show_toast(format!("View {slot} is empty. Ctrl+{slot} saves one."), cx),
        }
    }

    pub(crate) fn save_view(&mut self, slot: u8, cx: &mut Context<Self>) {
        let (Some(key), Some((_, _, Some(view)))) = (self.map_key_name(), self.map_target()) else { return };
        let (cx0, cy0) = target_center(&view);
        self.saved.set(&key, slot, SavedView { cx: cx0, cy: cy0, zoom: view.target_zoom });
        self.persist_views(cx);
        self.show_toast(format!("View {slot} saved"), cx);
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

    /// Pin the chosen window to the screen, or let it go.
    fn pin(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.sel else { return };
        self.ctx.niri_handle.send_action(Action::ToggleWindowPinned { id: Some(id) });
        cx.notify();
    }

    fn go_nearest(&mut self, cx: &mut Context<Self>) {
        let next = self.row().and_then(|r| r.canvas.as_ref()).and_then(|c| model::nearest(c).get(1).map(|x| x.0));
        if let Some(id) = next {
            self.focus_window(id, cx);
        }
    }

    pub(crate) fn on_key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let now = Instant::now();
        let cmd = match theme(cx).design {
            Design::Classic => classic::map_command(&k.key, k.key_char.as_deref(), k.modifiers),
            Design::Lumen => {
                map_keys::command(&k.key, k.key_char.as_deref(), k.modifiers, self.query.is_empty(), self.query.fresh(now))
            }
        };
        if ev.is_held && !map_keys::repeats(cmd) {
            return;
        }
        match cmd {
            Cmd::Type(c) => {
                self.query.push(c);
                self.search(true);
                cx.notify();
            }
            Cmd::Backspace => {
                if self.query.pop(now) {
                    self.search(true);
                    cx.notify();
                }
            }
            Cmd::Choose(step) => {
                if let Some(id) = search::step(&self.matches, self.sel, step) {
                    self.select(id, cx);
                }
            }
            Cmd::Go => {
                if let Some(id) = self.sel.filter(|id| self.row().is_some() && !self.dimmed(*id)) {
                    self.focus_window(id, cx);
                }
            }
            Cmd::Pan { dx, dy, far } => self.pan(dx, dy, far, cx),
            Cmd::Zoom(zoom_in) => self.zoom_step(zoom_in, cx),
            Cmd::FitAll => self.fit_all(cx),
            Cmd::View(slot) => self.go_view(slot, cx),
            Cmd::Save(slot) => self.save_view(slot, cx),
            Cmd::History(step) => self.history_step(step, cx),
            Cmd::Pin => self.pin(cx),
            Cmd::Nearest => self.go_nearest(cx),
            Cmd::Overview => self.open_overview(),
            Cmd::None => {}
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
                    self.show_toast(format!("View {n} saved"), cx);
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

impl Panel for CanvasMapPanel {
    const ID: PanelId = PanelId("canvas-map");
    // the page covers the main area, the rail and the bar stay usable
    const PLACEMENT: Placement = Placement::Modal(ModalStyle { scrim: false, input: ModalInput::Hits });
    const MOTION: PanelMotion = PanelMotion::Fade;
    // the old page covers the whole output
    const CLASSIC_STYLE: Option<ModalStyle> = Some(ModalStyle::PLAIN);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let views = common::live_views(&ctx.niri_handle, cx);
        cx.observe(&ctx.niri, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&views, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&ctx.services.apps.state, |this, _, cx| this.refresh(cx)).detach();
        let binds = common::keybinds(cx);
        cx.observe(&binds, |_, _, cx| cx.notify()).detach();
        // after the toasts have heard of it
        cx.observe(&ctx.services.notifications.state, |_, _, cx| {
            let this = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, cx| this.look_aside(cx));
            });
        })
        .detach();
        let this = Self {
            ctx,
            views,
            query: Query::default(),
            matches: Vec::new(),
            here: None,
            here_is_empty: false,
            binds,
            aside: Aside::default(),
            keyboard: None,
            model: Model::default(),
            sel: None,
            focus: cx.focus_handle(),
            saved: CanvasViews::default(),
            history: Vec::new(),
            hist_ix: 0,
            toast: None,
            toast_seq: 0,
            open: false,
            classic: classic::MapState::default(),
        };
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
        self.query.clear(Instant::now());
        self.matches.clear();
        self.model = self.read(cx);
        self.sel = self.model.initial_on_map();
        self.toast = None;
        self.reload_views(cx);
        self.note_current_view();
        self.focus.focus(window, cx);
        self.look_aside(cx);
        self.classic_opened(window, cx);
        // the keyboard comes later, with an activation (see `OverviewPanel::on_open`)
        self.query.keyboard(window.is_window_active().then(Instant::now));
        self.keyboard = Some(cx.observe_window_activation(window, |this, window, _| {
            this.query.keyboard(window.is_window_active().then(Instant::now));
        }));
        cx.notify();
    }

    fn on_escape(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.query.is_empty() {
            return false;
        }
        self.query.clear(Instant::now());
        self.search(false);
        cx.notify();
        true
    }

    fn on_close(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        self.classic_closed();
        self.toast = None;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jumps_compare_by_spot() {
        let a = Jump { ws: 1, center: (0.0, 0.0), zoom: 0.5 };
        assert!(same_spot(&a, &Jump { center: (3.0, -2.0), ..a }));
        assert!(!same_spot(&a, &Jump { zoom: 0.6, ..a }));
    }
}
