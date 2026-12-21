//! Overview ("Overview — where every window is", the mission-control board): one modal screen
//! with every output, every workspace and every window, and the canvas map of an infinite
//! canvas workspace. Also the canvas **edge hints** on the desktop ([`hints::EdgeHintsPanel`]).
//!
//! - **Overview** (`ashd overview`): rows per workspace, grouped by output (left to right).
//!   Scroll workspaces draw their real column strip ([`model::StripRow`]) with a schematic
//!   thumbnail per window ([`thumb`]), a bracket for what the output shows and shading for the
//!   parts off screen; canvas workspaces a minimap with their groups and the viewport plus a card
//!   per group (fly target, direction and distance); the empty workspace niri keeps at the end
//!   is a drop target. Header: type-to-search (matches stay lit, the rest fades; a results list;
//!   Enter focuses), output and mode filters, the canvas-map button. Aside: the selected window
//!   (workspace, output, where, size, visible, state, pid) and its actions.
//! - **Keys** (overview): ←→ windows of the workspace, ↑↓ workspaces, Enter / a click on a
//!   window focus it (and close the overview; the right button only selects), Shift+↑↓ move to the workspace above / below, Shift+←→
//!   move the column, `o` to the next output, `x` / Delete close, 1–9 jump to workspace N of the
//!   selection's output, Shift+1–9 send there, letters search, Tab / `m` canvas map, Esc clears
//!   the search, then closes.
//! - **Canvas map** (Tab, `ashd overview --map`): the whole plane; groups as fly targets
//!   (fit), saved views 1–5 (`ashd_tokens::canvas_views`, Ctrl+N saves), `[` `]` walk the jump
//!   history (dotted trail), windows nearest first, arrows pan (Shift further), `+` `−` zoom,
//!   `f` fit all, click the map to fly there, Enter / double click focus. Esc back.
//! - `Request::CanvasView` (`ashd canvas-view N [--save]`) works while the panel is closed.
//!
//! Everything goes to niri through [`nav`]; the panel never blocks the main thread (the saved
//! views file is read and written in the background).
//!
//! Owner: overview. Data: `model.rs`; thumbnails: `thumb.rs`; layout: `view.rs` (overview),
//! `map.rs` (canvas map); niri sequences: `nav.rs`; geometry: `geom.rs`.

pub mod geom;
pub mod hints;
pub mod map;
pub mod model;
pub mod nav;
pub mod thumb;
mod view;

use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable as _, KeyBinding, KeyDownEvent, Pixels,
    Window, actions,
};
use ashd_ipc::{CanvasViewOp, OverviewPage, PanelOp, Request, Response};
use ashd_niri::{
    LiveViews, NiriState, PlaneRect,
    canvas::{fit_zoom, target_center, target_plane_rect},
    niri_ipc::{Action, CanvasViewState, WorkspaceReferenceArg},
};
use ashd_panel_canvas_hud::common;
use ashd_shell_core::{ModalStyle, Panel, PanelContext, PanelId, Placement, window_shots};
use ashd_tokens::canvas_views::{self, CanvasViews, SavedView};
use ashd_ui::{Icon, TextInput, TextInputEvent};

pub use hints::EdgeHintsPanel;
use model::{Mode, ModeFilter, Model};
use nav::Flight;

actions!(overview, [Back]);

/// Which page is on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overview,
    Map,
}

/// Where the keyboard goes once the surface can take it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FocusTarget {
    Root,
    Input,
}

/// One jump of the canvas map: canvas, centre, zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jump {
    pub ws: u64,
    pub center: (f64, f64),
    pub zoom: f64,
}

/// Jumps kept for `[` / `]`.
const HISTORY_MAX: usize = 30;

pub struct OverviewPanel {
    pub(crate) ctx: PanelContext,
    views: Entity<Arc<LiveViews>>,
    pub(crate) model: Model,
    pub(crate) page: Page,
    pub(crate) sel: Option<u64>,
    pub(crate) query: String,
    pub(crate) input: Entity<TextInput>,
    pub(crate) focus: FocusHandle,
    pub(crate) out_filter: Option<String>,
    pub(crate) mode_filter: ModeFilter,
    pub(crate) saved: CanvasViews,
    pub(crate) history: Vec<Jump>,
    pub(crate) hist_ix: usize,
    pub(crate) toast: Option<String>,
    toast_seq: u64,
    pub(crate) open: bool,
    pending_focus: Option<FocusTarget>,
    /// Screen bounds of the canvas map (for clicks), recorded while painting.
    pub(crate) map_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Live pictures of the windows (the tiles show them; the schematic until one arrives).
    pub(crate) shots: window_shots::Thumbs,
    /// Counts openings, so a refresh loop of an earlier one stops.
    open_seq: u64,
    /// Device scale of the modal's display (picture resolution).
    scale: f32,
}

impl OverviewPanel {
    fn build_model(&self, cx: &App) -> Model {
        let apps = &self.ctx.services.apps.state.read(cx).apps;
        let name = |id: &str| ashd_shell_core::apps::app_for_app_id(apps, id).map(|a| a.name.clone());
        let kind = |w: &ashd_niri::niri_ipc::Window| {
            thumb::kind_for(w.app_id.as_deref().unwrap_or(""), w.title.as_deref().unwrap_or(""))
        };
        model::build(self.ctx.niri.read(cx), self.views.read(cx), &name, &kind)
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

    /// Queue pictures of every window the board shows, the selected one first.
    fn want_shots(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let mut ids: Vec<u64> = self.sel.into_iter().collect();
        ids.extend(self.model.rows.iter().flat_map(|r| r.order.iter().copied()).filter(|id| Some(*id) != self.sel));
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

    /// The glyph of an app id (the dock's glyph table, else a generic one).
    pub(crate) fn glyph(&self, app_id: &str, cx: &App) -> Icon {
        let apps = &self.ctx.services.apps.state.read(cx).apps;
        let app = ashd_shell_core::apps::app_for_app_id(apps, app_id);
        ashd_shell_core::apps::dock_glyph(app, app_id, app_id).unwrap_or_else(|| ashd_shell_core::apps::app_glyph(app, app_id))
    }

    pub(crate) fn q(&self) -> String {
        self.query.trim().to_lowercase()
    }

    pub(crate) fn select(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.sel != Some(id) {
            self.sel = Some(id);
            cx.notify();
        }
    }

    pub(crate) fn set_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if page == Page::Map {
            self.note_current_view(cx);
        }
        if self.page != page {
            self.page = page;
            self.pending_focus = Some(FocusTarget::Root);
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

    // ── window actions ────────────────────────────────────────────────────────

    /// Focus window `id` and close the overview.
    pub(crate) fn focus_window(&mut self, id: u64, cx: &mut Context<Self>) {
        let mut actions = vec![Action::FocusWindow { id }];
        if self.model.row_of(id).is_some_and(|r| r.mode == Mode::Canvas) {
            actions.push(Action::CanvasFlyToWindow { id: Some(id) });
        }
        nav::run(&self.ctx.niri_handle, None, actions, cx);
        self.close(cx);
    }

    /// Move window `id` to workspace `ws` (any output; the empty tail makes a new workspace).
    pub(crate) fn move_to(&mut self, id: u64, ws: u64, cx: &mut Context<Self>) {
        let Some(w) = self.model.wins.get(&id) else { return };
        if w.ws == ws {
            return;
        }
        // A fullscreen window's own workspace holds only that window: anything moved there
        // would sit hidden behind it until it leaves fullscreen.
        if self.model.row(ws).is_some_and(|r| r.fullscreen) {
            self.show_toast("a fullscreen workspace holds only its own window", cx);
            return;
        }
        let target = self.model.row(ws).map(|r| r.label()).unwrap_or_default();
        let title = w.label().to_string();
        nav::run(
            &self.ctx.niri_handle,
            None,
            vec![Action::MoveWindowToWorkspace { window_id: Some(id), reference: WorkspaceReferenceArg::Id(ws), focus: false }],
            cx,
        );
        self.show_toast(format!("moved {title} → {target}"), cx);
    }

    pub(crate) fn move_vertical(&mut self, d: i32, cx: &mut Context<Self>) {
        let Some(id) = self.sel else { return };
        if let Some(ws) = self.model.neighbour_ws(id, d) {
            self.move_to(id, ws, cx);
        }
    }

    pub(crate) fn move_other_output(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.sel else { return };
        let Some(row) = self.model.row_of(id) else { return };
        let Some(out) = self.model.other_output(&row.output).map(|o| o.name.clone()) else {
            self.show_toast("only one output", cx);
            return;
        };
        let title = self.model.wins.get(&id).map(|w| w.label().to_string()).unwrap_or_default();
        nav::run(&self.ctx.niri_handle, None, vec![Action::MoveWindowToMonitor { id: Some(id), output: out.clone() }], cx);
        self.show_toast(format!("moved {title} → {out}"), cx);
    }

    pub(crate) fn close_window(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.sel else { return };
        let title = self.model.wins.get(&id).map(|w| w.label().to_string()).unwrap_or_default();
        let next = self.model.step(id, 1).or_else(|| self.model.step(id, -1));
        nav::run(&self.ctx.niri_handle, None, vec![Action::CloseWindow { id: Some(id) }], cx);
        self.sel = next.or(self.sel);
        self.show_toast(format!("closed {title}"), cx);
    }

    /// Shift+←→: niri moves the *focused* column, so the window is focused first.
    fn move_column(&mut self, d: i32, cx: &mut Context<Self>) {
        let Some(id) = self.sel else { return };
        if self.model.row_of(id).is_none_or(|r| r.mode != Mode::Scroll) {
            return;
        }
        let mv = if d < 0 { Action::MoveColumnLeft {} } else { Action::MoveColumnRight {} };
        nav::run(&self.ctx.niri_handle, None, vec![Action::FocusWindow { id }, mv], cx);
    }

    fn walk(&mut self, d: i32, cx: &mut Context<Self>) {
        if let Some(n) = self.sel.and_then(|id| self.model.step(id, d)) {
            self.select(n, cx);
        }
    }

    fn walk_vertical(&mut self, d: i32, cx: &mut Context<Self>) {
        let next = match self.sel {
            Some(id) => self.model.vertical(id, d),
            None => self.model.initial(),
        };
        if let Some(n) = next {
            self.select(n, cx);
        }
    }

    /// The output the number keys count on: the selection's, else the focused one.
    fn number_output(&self) -> Option<String> {
        self.sel
            .and_then(|id| self.model.row_of(id))
            .map(|r| r.output.clone())
            .or_else(|| self.model.outputs.iter().find(|o| o.focused).map(|o| o.name.clone()))
    }

    fn number_key(&mut self, n: usize, send: bool, cx: &mut Context<Self>) {
        let Some(out) = self.number_output() else { return };
        let Some(row) = self.model.numbered(&out, n) else { return };
        let (ws, first) = (row.ws, row.order.first().copied());
        if send {
            if let Some(id) = self.sel {
                self.move_to(id, ws, cx);
            }
        } else if let Some(id) = first {
            self.select(id, cx);
        }
    }

    // ── search ────────────────────────────────────────────────────────────────

    fn set_query(&mut self, q: String, cx: &mut Context<Self>) {
        self.query = q;
        if let Some(first) = self.model.results(&self.q()).first() {
            self.sel = Some(*first);
        }
        cx.notify();
    }

    fn on_input(&mut self, ev: &TextInputEvent, cx: &mut Context<Self>) {
        match ev {
            TextInputEvent::Changed => {
                let t = self.input.read(cx).text().to_string();
                self.set_query(t, cx);
            }
            TextInputEvent::Up => self.walk_vertical(-1, cx),
            TextInputEvent::Down => self.walk_vertical(1, cx),
            TextInputEvent::Submit => {
                if let Some(id) = self.sel {
                    self.focus_window(id, cx);
                }
            }
            TextInputEvent::Cancel => self.back(cx),
            TextInputEvent::Tab => self.set_page(Page::Map, cx),
            TextInputEvent::Blur => {}
        }
    }

    pub(crate) fn clear_query(&mut self, cx: &mut Context<Self>) {
        self.query.clear();
        self.input.update(cx, |i, cx| i.clear(cx));
        self.pending_focus = Some(FocusTarget::Root);
        cx.notify();
    }

    /// Esc: map → overview; a search → cleared; else close.
    fn back(&mut self, cx: &mut Context<Self>) {
        if self.page == Page::Map {
            self.set_page(Page::Overview, cx);
        } else if !self.query.is_empty() {
            self.clear_query(cx);
        } else {
            self.close(cx);
        }
    }

    pub(crate) fn focus_input(&mut self, cx: &mut Context<Self>) {
        self.pending_focus = Some(FocusTarget::Input);
        cx.notify();
    }

    // ── keyboard ──────────────────────────────────────────────────────────────

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = k.modifiers;
        if m.alt || m.platform || m.function {
            return;
        }
        let key = k.key.as_str();
        let digit = digit_of(key, k.key_char.as_deref());
        match self.page {
            Page::Map => self.map_key(key, digit, m.shift, m.control, cx),
            Page::Overview => {
                if m.control {
                    return;
                }
                match key {
                    "left" if m.shift => self.move_column(-1, cx),
                    "right" if m.shift => self.move_column(1, cx),
                    "left" => self.walk(-1, cx),
                    "right" => self.walk(1, cx),
                    "up" if m.shift => self.move_vertical(-1, cx),
                    "down" if m.shift => self.move_vertical(1, cx),
                    "up" => self.walk_vertical(-1, cx),
                    "down" => self.walk_vertical(1, cx),
                    "enter" => {
                        if let Some(id) = self.sel {
                            self.focus_window(id, cx);
                        }
                    }
                    "tab" | "m" if !m.shift => self.set_page(Page::Map, cx),
                    "delete" | "x" => self.close_window(cx),
                    "o" => self.move_other_output(cx),
                    "backspace" if !self.query.is_empty() => {
                        let mut q = self.query.clone();
                        q.pop();
                        self.input.update(cx, |i, cx| i.set_text(q.clone(), cx));
                        self.set_query(q, cx);
                    }
                    _ => {
                        if let Some(n) = digit.filter(|n| *n >= 1) {
                            self.number_key(n, m.shift, cx);
                        } else if let Some(c) = k.key_char.as_deref().filter(|c| is_search_char(c)) {
                            // typing anywhere searches: the field takes over from here
                            let q = format!("{}{c}", self.query);
                            self.input.update(cx, |i, cx| i.set_text(q.clone(), cx));
                            self.set_query(q, cx);
                            self.input.read(cx).focus_handle(cx).focus(window, cx);
                        }
                    }
                }
            }
        }
    }

    // ── canvas map ────────────────────────────────────────────────────────────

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
    fn note_current_view(&mut self, _cx: &mut Context<Self>) {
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

    fn map_key(&mut self, key: &str, digit: Option<usize>, shift: bool, ctrl: bool, cx: &mut Context<Self>) {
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
            "tab" | "m" => self.set_page(Page::Overview, cx),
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

/// Characters that start a search from the overview (not the command keys x, o, m).
fn is_search_char(c: &str) -> bool {
    let mut it = c.chars();
    let (Some(ch), None) = (it.next(), it.next()) else { return false };
    (ch.is_alphanumeric() || matches!(ch, '.' | '-' | '_' | '/' | '~' | '#' | ' ')) && !ch.is_ascii_digit() && !matches!(ch, 'x' | 'o' | 'm')
}

impl Panel for OverviewPanel {
    const ID: PanelId = PanelId("overview");
    // the board draws its own 97 % background
    const PLACEMENT: Placement = Placement::Modal(ModalStyle { scrim: false });

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let views = common::live_views(&ctx.niri_handle, cx);
        let input = cx.new(|cx| TextInput::new("where is… type an app, title or workspace", cx));
        cx.subscribe(&input, |this: &mut Self, _, ev: &TextInputEvent, cx| this.on_input(ev, cx)).detach();
        cx.observe(&ctx.niri, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&views, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&ctx.services.apps.state, |this, _, cx| this.refresh(cx)).detach();
        cx.bind_keys([KeyBinding::new("escape", Back, Some("Overview"))]);
        let this = Self {
            ctx,
            views,
            model: Model::default(),
            page: Page::Overview,
            sel: None,
            query: String::new(),
            input,
            focus: cx.focus_handle(),
            out_filter: None,
            mode_filter: ModeFilter::All,
            saved: CanvasViews::default(),
            history: Vec::new(),
            hist_ix: 0,
            toast: None,
            toast_seq: 0,
            open: false,
            pending_focus: None,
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
            Request::Overview { op, page } => {
                let open = self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID);
                let want = if *page == OverviewPage::Map { Page::Map } else { Page::Overview };
                match (op, open) {
                    (PanelOp::Close, true) => self.close(cx),
                    // `--close` while something else is open (or nothing): leave it alone. The
                    // four-finger swipe down runs this; it must not close the launcher.
                    (PanelOp::Close, false) => {}
                    (PanelOp::Toggle, true) if want == self.page && *page != OverviewPage::Find => self.close(cx),
                    (_, true) => {
                        self.set_page(want, cx);
                        if *page == OverviewPage::Find {
                            self.focus_input(cx);
                        }
                    }
                    (_, false) => {
                        self.page = want;
                        self.pending_focus =
                            Some(if *page == OverviewPage::Find { FocusTarget::Input } else { FocusTarget::Root });
                        self.ctx.shell.open_modal(Self::ID, None, cx);
                    }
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
        self.query.clear();
        self.input.update(cx, |i, cx| i.clear(cx));
        self.toast = None;
        self.reload_views(cx);
        if self.page == Page::Map {
            self.note_current_view(cx);
        }
        let target = self.pending_focus.take().unwrap_or(FocusTarget::Root);
        self.apply_focus(target, window, cx);
        self.scale = window.scale_factor();
        self.open_seq += 1;
        self.want_shots(cx);
        self.shots_loop(cx);
        cx.notify();
    }

    fn on_close(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        self.shots.cancel();
        self.query.clear();
        self.input.update(cx, |i, cx| i.clear(cx));
        self.toast = None;
        self.pending_focus = None;
        cx.notify();
    }
}

impl OverviewPanel {
    fn apply_focus(&self, target: FocusTarget, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            FocusTarget::Root => self.focus.focus(window, cx),
            FocusTarget::Input => self.input.read(cx).focus_handle(cx).focus(window, cx),
        }
    }

    /// Called from `render`: a page switch or `--find` asked for the keyboard.
    pub(crate) fn take_pending_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(t) = self.pending_focus.take() {
            self.apply_focus(t, window, cx);
        }
    }

    pub(crate) fn on_back(&mut self, _: &Back, _window: &mut Window, cx: &mut Context<Self>) {
        self.back(cx);
    }

    pub(crate) fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.on_key(ev, window, cx);
    }

    /// Rows that pass the filters.
    pub(crate) fn visible_rows(&self) -> Vec<&model::Row> {
        self.model
            .rows
            .iter()
            .filter(|r| self.out_filter.as_ref().is_none_or(|o| &r.output == o) && self.mode_filter.passes(r.mode))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_and_search_chars() {
        assert_eq!(digit_of("3", Some("3")), Some(3));
        assert_eq!(digit_of("3", Some("#")), Some(3), "shift+3 keeps the key");
        assert_eq!(digit_of("#", Some("#")), Some(3), "or arrives as its symbol");
        assert_eq!(digit_of("a", Some("a")), None);
        assert_eq!(digit_of("left", None), None);
        assert!(is_search_char("k") && is_search_char("Z") && is_search_char("."));
        assert!(!is_search_char("x") && !is_search_char("o") && !is_search_char("m"), "command keys");
        assert!(!is_search_char("5") && !is_search_char("ab") && !is_search_char(""));
    }

    #[test]
    fn jumps_compare_by_spot() {
        let a = Jump { ws: 1, center: (0.0, 0.0), zoom: 0.5 };
        assert!(same_spot(&a, &Jump { center: (3.0, -2.0), ..a }));
        assert!(!same_spot(&a, &Jump { zoom: 0.6, ..a }));
    }
}
