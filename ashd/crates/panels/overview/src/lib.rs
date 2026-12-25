//! Overview and canvas map. The overview itself is niri's: it draws the live workspaces, takes
//! the swipes, clicks and drags. The shell adds to it:
//!
//! - **The search surface** ([`OverviewPanel`], id `overview`): a search line across the top, a
//!   counter and the key hints, there while niri reports its overview open. It has the keyboard,
//!   and takes the pointer only on the line and the list, so dragging windows reaches niri. Typing
//!   dims every window that does not match (`SetOverviewHighlight`); Up and Down choose a match,
//!   Enter goes to it. With an overview in rows (`NiriState::overview_rows`) niri draws the captions
//!   with the match underlined and keeps the choice, its aim ([`keys::in_rows`]); without it the
//!   first matches are listed under the line and the choice is the shell's. With an empty query the keys
//!   ([`keys::command`]) are niri's: ←→ ↑↓ move its focus, with Shift the column or the window,
//!   Ctrl+←→ send the window to the monitor on that side, 1–9 focus a workspace (Shift: send the
//!   window there), `x` / Delete close. Tab opens the canvas map, Escape clears the search, then
//!   closes. The digits and `x` are commands only while the query is empty, and `x` and Shift+digit
//!   type for the first 300 ms after the surface got the keyboard or the query was emptied
//!   ([`keys::fresh`]): typing never closes or moves a window.
//! - **The canvas map** ([`CanvasMapPanel`], id `canvas-map`): the plane of a canvas workspace,
//!   with the same search line. Its keys are in `map_keys.rs`.
//! - The **edge hints** on the desktop ([`EdgeHintsPanel`]).
//!
//! When the surface opens, closes and moves to another display is decided in `follow.rs`. A query
//! belongs to one opening of the overview, not to a surface: it survives the move.
//!
//! Owner: overview. `follow.rs`, `keys.rs`, `map_keys.rs`, `search.rs`, `model.rs` are plain data and tested;
//! `view.rs` draws the surface, `map_panel.rs` / `map.rs` are the map's state and page, `nav.rs`
//! the niri sequences of the canvas, `geom.rs` the geometry.

mod classic;
mod aside;
pub mod follow;
pub mod geom;
pub mod hints;
pub mod keys;
mod labels;
pub mod map;
pub mod map_keys;
pub mod map_panel;
pub mod model;
pub mod nav;
pub mod search;
mod view;

use std::time::Instant;

use gpui::{App, Context, DisplayId, FocusHandle, KeyBinding, KeyDownEvent, NoAction, Subscription, Window};
use ashd_ipc::{OverviewPage, PanelOp, Request, Response};
use ashd_niri::{LiveViews, niri_ipc::Action};
use ashd_shell_core::{ModalInput, ModalStyle, Panel, PanelContext, PanelId, PanelMotion, Placement, apps};
use ashd_ui::Icon;

pub use hints::EdgeHintsPanel;
pub use map_panel::CanvasMapPanel;

use aside::Aside;
use follow::{Follow, Modal, Seen, Step};
use keys::{Cmd, Query};
use model::Model;

const KEY_CONTEXT: &str = "Overview";
/// Never replaced by the search surface.
const POLKIT_DIALOG: PanelId = PanelId("polkit-dialog");

/// The windows now, with the display names of their apps.
fn build_model(ctx: &PanelContext, views: &LiveViews, cx: &App) -> Model {
    let installed = &ctx.services.apps.state.read(cx).apps;
    let name = |id: &str| apps::app_for_app_id(installed, id).map(|a| a.name.clone());
    model::build(ctx.niri.read(cx), views, &name)
}

/// The glyph of an app id (the dock's glyph table, else a generic one).
fn glyph(ctx: &PanelContext, app_id: &str, cx: &App) -> Icon {
    let app = apps::app_for_app_id(&ctx.services.apps.state.read(cx).apps, app_id);
    apps::dock_glyph(app, app_id, app_id).unwrap_or_else(|| apps::app_glyph(app, app_id))
}

/// Size of the output the open modal is on.
fn out_size(ctx: &PanelContext, cx: &App) -> (f32, f32) {
    ctx.shell.modal_display(cx).map_or((1920.0, 1080.0), |d| (f32::from(d.size().width), f32::from(d.size().height)))
}

/// Go to window `id`; on a canvas the view flies there.
fn focus_actions(model: &Model, id: u64) -> Vec<Action> {
    let mut actions = vec![Action::FocusWindow { id }];
    if model.row_of(id).is_some_and(|r| r.canvas.is_some()) {
        actions.push(Action::CanvasFlyToWindow { id: Some(id) });
    }
    actions
}

/// The search surface over niri's overview.
pub struct OverviewPanel {
    ctx: PanelContext,
    /// Actions for niri, one after the other: `NiriHandle` runs them side by side, and an arrow
    /// must not be overtaken by the `x` pressed after it.
    actions: async_channel::Sender<Action>,
    follow: Follow<DisplayId>,
    /// niri's overview, as of the last [`Self::update`], and which opening that is
    /// (`NiriState::overview_seq`).
    overview_open: bool,
    opening: u64,
    model: Model,
    query: Query,
    matches: Vec<u64>,
    /// The match the keys are about.
    chosen: Option<u64>,
    /// What niri was last told to keep lit in this opening.
    highlighted: Option<(Vec<u64>, Option<String>)>,
    /// niri's overview is in rows (`NiriState::overview_rows`).
    rows: bool,
    /// The key hints and a toast want the same corner.
    aside: Aside,
    focus: FocusHandle,
    /// Tells the query when the surface gets the keyboard. Of the surface opened last only: the one
    /// before it may still be fading out.
    keyboard: Option<Subscription>,
}

impl OverviewPanel {
    /// Something changed: the windows, niri's overview or focus, the modal, a dialog.
    fn update(&mut self, cx: &mut Context<Self>) {
        let niri = self.ctx.niri.read(cx);
        let (open, opening, rows) = (niri.overview_open, niri.overview_seq, niri.overview_rows);
        if open && (!self.overview_open || opening != self.opening) {
            // a new opening; niri dropped the highlight of the last one by itself
            self.query.clear(Instant::now());
            self.matches.clear();
            self.chosen = None;
            if self.highlighted.take().is_some() && self.overview_open {
                // or this is the same one after a reconnect
                self.send(Action::SetOverviewHighlight { ids: None, query: None });
            }
            cx.notify();
        }
        self.overview_open = open;
        self.opening = opening;
        if open {
            let model = build_model(&self.ctx, &LiveViews::default(), cx);
            if model != self.model || rows != self.rows {
                self.rows = rows;
                self.model = model;
                self.search(false, cx);
            }
        }
        self.follow(cx);
    }

    /// Open, move or close the surface as things are now.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(shell) = self.ctx.shell.entity() else { return };
        let shell = shell.read(cx);
        // An unplugged display is still in the shell's list while its surfaces are put away.
        let plugged: Vec<DisplayId> = cx.displays().iter().map(|d| d.id()).collect();
        let displays: Vec<DisplayId> = shell.displays().iter().map(|d| d.id).filter(|d| plugged.contains(d)).collect();
        let modal = shell.modal();
        let services = &self.ctx.services;
        let seen = Seen {
            overview: self.overview_open,
            opening: self.opening,
            focused: shell.focused_display(cx).filter(|d| displays.contains(d)),
            displays: &displays,
            modal: match modal {
                None => Modal::Closed,
                Some(m) if m.panel == Self::ID => Modal::Ours(m.display),
                Some(_) => Modal::Other,
            },
            held: modal.is_some_and(|m| m.panel == POLKIT_DIALOG)
                || services.polkit.state.read(cx).pending.is_some()
                || services.logind.state.read(cx).locked,
        };
        match self.follow.sync(&seen) {
            Some(Step::OpenOn(display)) => self.ctx.shell.open_modal_on(Self::ID, display, None, cx),
            Some(Step::Close) => self.ctx.shell.close_modal(cx),
            Some(Step::CloseOverview) => self.send(Action::CloseOverview {}),
            None => {}
        }
    }

    fn send(&self, action: Action) {
        // the receiver lives as long as the panel
        let _ = self.actions.try_send(action);
    }

    /// Close niri's overview, after `last`, and the surface with it.
    fn leave(&mut self, last: Vec<Action>, cx: &mut Context<Self>) {
        if self.follow.leave() {
            for action in last {
                self.send(action);
            }
            self.send(Action::CloseOverview {});
        }
        if self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID) {
            self.ctx.shell.close_modal(cx);
        }
    }

    fn look_aside(&mut self, cx: &mut Context<Self>) {
        let ctx = self.ctx.clone();
        Aside::look(self, |this| &mut this.aside, |this| this.overview_open, &ctx, cx);
    }

    /// Focus window `id` and close the overview.
    fn go_to(&mut self, id: u64, cx: &mut Context<Self>) {
        self.leave(focus_actions(&self.model, id), cx);
    }

    // ── search ────────────────────────────────────────────────────────────────

    fn searching(&self) -> bool {
        !self.query.is_empty()
    }

    /// The query (`typed`) or the windows changed. Typing chooses the first match again.
    fn search(&mut self, typed: bool, cx: &mut Context<Self>) {
        self.matches = search::matches(&self.model, self.query.text());
        if typed || self.chosen.is_none_or(|id| !self.matches.contains(&id)) {
            self.chosen = self.matches.first().copied();
        }
        let mark = self.rows.then(|| self.query.text().trim().to_string());
        let lit = search::highlight(self.query.text(), &self.matches).map(|ids| (ids, mark));
        if lit != self.highlighted {
            self.highlighted = lit.clone();
            let (ids, query) = lit.map_or((None, None), |(ids, query)| (Some(ids), query));
            self.send(Action::SetOverviewHighlight { ids, query });
            let aim = search::kept_aim(self.ctx.niri.read(cx).overview_aim, &self.matches);
            if self.rows && !typed && aim.is_some() {
                self.send(Action::SetOverviewAim { id: aim });
            }
        }
        cx.notify();
    }

    // ── keyboard ──────────────────────────────────────────────────────────────

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let modifiers = keys::modifiers(k.modifiers, window.modifiers().shift, self.ctx.niri.read(cx).current_layout());
        let now = Instant::now();
        let cmd = self.query.command(&k.key, k.key_char.as_deref(), modifiers, now);
        let cmd = if self.rows { keys::in_rows(cmd, self.searching(), !self.matches.is_empty()) } else { cmd };
        if ev.is_held && !keys::repeats(&cmd) {
            return;
        }
        match cmd {
            Cmd::Niri(actions) => actions.into_iter().for_each(|a| self.send(a)),
            Cmd::Search(c) => {
                self.query.push(c);
                self.search(true, cx);
            }
            Cmd::Backspace => {
                if self.query.pop(now) {
                    self.search(true, cx);
                }
            }
            Cmd::Submit if !self.searching() => self.leave(Vec::new(), cx),
            Cmd::Submit => {
                if let Some(id) = self.chosen {
                    self.go_to(id, cx);
                }
            }
            Cmd::Confirm => {
                let mut last = vec![Action::ConfirmOverview {}];
                if self.searching() {
                    // on a canvas the view flies to what was found; niri ignores it on a strip
                    last.push(Action::CanvasFlyToWindow { id: None });
                }
                self.leave(last, cx);
            }
            Cmd::Choose(step) => {
                self.chosen = search::step(&self.matches, self.chosen, step);
                cx.notify();
            }
            // the matches are a list here
            Cmd::ChooseBeside(_) => {}
            Cmd::CloseChosen => {
                if let Some(id) = self.chosen {
                    self.send(Action::CloseWindow { id: Some(id) });
                }
            }
            Cmd::Back if !self.searching() => self.leave(Vec::new(), cx),
            Cmd::Back => {
                self.query.clear(now);
                self.search(true, cx);
            }
            Cmd::Map => {
                let map = Request::Overview { op: PanelOp::Open, page: OverviewPage::Map };
                self.ctx.shell.request(map, None, cx);
            }
            Cmd::None => {}
        }
    }
}

impl Panel for OverviewPanel {
    const ID: PanelId = PanelId("overview");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle { scrim: false, input: ModalInput::Hits });
    // it is part of the overview, not a popup over it
    const MOTION: PanelMotion = PanelMotion::Fade;

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.niri, |this, _, cx| this.update(cx)).detach();
        cx.observe(&ctx.services.apps.state, |this, _, cx| this.update(cx)).detach();
        cx.observe(&ctx.services.polkit.state, |this, _, cx| this.follow(cx)).detach();
        cx.observe(&ctx.services.logind.state, |this, _, cx| this.follow(cx)).detach();
        if let Some(shell) = ctx.shell.entity() {
            cx.observe(&shell, |this, _, cx| this.follow(cx)).detach();
        }
        // after the toasts have heard of it
        cx.observe(&ctx.services.notifications.state, |_, _, cx| {
            let this = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, cx| this.look_aside(cx));
            });
        })
        .detach();
        // Escape comes to `on_key_down` like the other keys, instead of dismissing the surface.
        cx.bind_keys([KeyBinding::new("escape", NoAction {}, Some(KEY_CONTEXT))]);
        let (actions, queue) = async_channel::unbounded::<Action>();
        let niri = ctx.niri_handle.clone();
        cx.spawn(async move |_, _| {
            while let Ok(action) = queue.recv().await {
                let name = format!("{action:?}");
                if let Err(e) = niri.action(action).await {
                    tracing::warn!("overview: niri {name}: {e}");
                }
            }
        })
        .detach();
        // A shell that died while searching left its highlight in the open overview.
        let _ = actions.try_send(Action::SetOverviewHighlight { ids: None, query: None });
        Self {
            ctx,
            actions,
            follow: Follow::default(),
            overview_open: false,
            opening: 0,
            model: Model::default(),
            query: Query::default(),
            matches: Vec::new(),
            chosen: None,
            highlighted: None,
            rows: false,
            aside: Aside::default(),
            focus: cx.focus_handle(),
            keyboard: None,
        }
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        let Request::Overview { op, page } = request else { return None };
        let map_open = self.ctx.shell.modal(cx).is_some_and(|m| m.panel == CanvasMapPanel::ID);
        match (page, op) {
            // The map answers these itself; niri's overview goes first when it is about to open.
            (OverviewPage::Map, PanelOp::Open | PanelOp::Toggle) => {
                if !map_open {
                    self.leave(Vec::new(), cx);
                }
                return None;
            }
            (OverviewPage::Map, PanelOp::Close) => return None,
            (_, PanelOp::Close) if map_open => return None,
            (_, PanelOp::Close) => self.leave(Vec::new(), cx),
            (_, PanelOp::Open) => self.send(Action::OpenOverview {}),
            (_, PanelOp::Toggle) => self.send(Action::ToggleOverview {}),
        }
        Some(Response::Ok)
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.look_aside(cx);
        // The keyboard comes some 100 ms later, with an activation. A surface taken back while it
        // was fading out may never have lost it, and then there is none.
        self.query.keyboard(window.is_window_active().then(Instant::now));
        self.keyboard = Some(cx.observe_window_activation(window, |this, window, _| {
            // also called when it loses the keyboard
            this.query.keyboard(window.is_window_active().then(Instant::now));
        }));
    }
}
