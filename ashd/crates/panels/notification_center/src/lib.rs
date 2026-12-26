//! Notification centre (boards `Notifications`, `NotificationStates`, `DeskNotes`). Modal,
//! 400 px, at the popups' place: x 76, 12 px above the bar.
//!
//! Owner: notification centre. Contract: ARCHITECTURE.md "Panels" — `NotificationCenterPanel`
//! is registered by `ashd-shell` with `reg.register::<NotificationCenterPanel>()`; it
//! answers `Request::Notifications`. A toast's "Reply" opens it on one note
//! (`ashd_shell_core::notes`).
//!
//! Top to bottom: header ("Notifications", "Clear all"), a quiet line while do-not-disturb is
//! on, the history grouped by app — newest group first, newest note first, two per app and
//! "N more from X", scrolling inside 620 px — or "All caught up"; at the bottom the
//! do-not-disturb row (switch; its text unfolds the schedule: days, from, to).
//!
//! * [`groups`] — grouping, times, glyphs (no GPUI, unit-tested).
//! * [`schedule`] — the file of the do-not-disturb schedule. The schedule itself lives in the
//!   notifications service, which follows it; this panel hands it the stored one at start and
//!   writes every change down.
//!
//! "Unread": the bar's bell dot compares the service's `seq` with the highest one it saw
//! while this panel was the open modal (`BarPanel::seen_seq`), so nothing needs persisting
//! here.

mod classic;
pub mod groups;
pub mod schedule;

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use ashd_ipc::{PanelOp, Request, Response};
use ashd_shell_core::{
    ModalStyle, Panel, PanelContext, PanelId, Placement, Spot,
    notes::{self, NoteTarget},
};
use ashd_svc_notifications::{Days, Notification, Schedule, Tod};
use ashd_tokens::{
    metrics::{popup, radius},
    motion::{self, EASE_OUT_EXPO, EASE_OUT_QUAD, lumen, timing},
};
use ashd_ui::{
    Design, Icon, TextInput, TextInputEvent, follow, icon, kit, light_line,
    presence::{Presence, PresenceList, Timing},
    reveal, theme,
};
use chrono::Local;
use gpui::{
    AnyElement, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, Window, div, prelude::*, px,
};

use crate::groups::{Group, group_by_app};

/// Geometry of the board (`.s-group`, `.s-note`, `.s-day` in ashd.css).
mod geom {
    /// The scrolling part never grows past this.
    pub const LIST_MAX_H: f32 = 620.0;
    /// Glyph of the sender.
    pub const GLYPH: f32 = 18.0;
    /// Notes start under the app's name.
    pub const NOTE_INDENT: f32 = 28.0;
    /// The schedule starts under "Do not disturb" (20 + glyph 20 + 14).
    pub const PLAN_INDENT: f32 = 54.0;
    /// A day button.
    pub const DAY: f32 = 34.0;
    pub const TIME_W: f32 = 72.0;
}

/// How often the times are looked at while the centre is open (a note gets old at midnight).
const AGE_REFRESH: Duration = Duration::from_secs(30);

/// Which end of the schedule a time field edits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum End {
    From,
    To,
}

/// Where the keyboard goes once the window is at hand (text input events come without it).
#[derive(Clone, Debug)]
enum FocusNext {
    Panel,
    /// The control after this stop (Tab in a text field).
    After(FocusHandle),
}

/// The tab stops of the text fields. A [`TextInput`] is not one itself: its frame takes the
/// focus on the way and hands it in.
struct Stops {
    from: FocusHandle,
    to: FocusHandle,
    reply: FocusHandle,
}

/// Panel state (fm rule: everything this region needs lives here).
pub struct NotificationCenterPanelState {
    focus: FocusHandle,
    focus_next: Option<FocusNext>,
    stops: Stops,
    /// The schedule as last read from or written to its file (`None`: not read yet).
    stored: Option<Schedule>,
    /// The schedule was ever changed (there is a file): its days are somebody's choice.
    chosen: bool,
    /// The schedule under the do-not-disturb row is unfolded.
    schedule_open: bool,
    /// ... and how far (it unfolds upwards, the popup hangs on its bottom edge).
    schedule_view: Presence,
    /// The two time fields, and the one that had the keyboard in the last frame.
    from: Entity<TextInput>,
    to: Entity<TextInput>,
    typing: Option<End>,
    /// Looks at the times while the centre is open.
    ticker: Option<Task<()>>,
    /// The one inline-reply field, shown under the notification `reply_for`.
    reply: Entity<TextInput>,
    reply_for: Option<u32>,
    /// The note under the pointer: it shows its ×.
    hovered: Option<u32>,
    /// The app whose header is under the pointer: its × clears the app.
    hovered_group: Option<String>,
    /// Apps (lower case) whose notes are all shown, for this opening.
    expanded: HashSet<String>,
    /// A note to scroll to (the centre was opened on it).
    reveal_note: Option<u32>,
    scroll: ScrollHandle,
    /// The rows as drawn: a dismissed notification fades and folds, a new one unfolds. Rebuilt
    /// at every opening (what was there is not "new").
    items: PresenceList<u32, Notification>,
}

fn unfold(design: Design) -> Presence {
    let (enter, exit) = match design {
        Design::Classic => (Timing::new(timing::PAGE, EASE_OUT_EXPO), Timing::new(timing::ITEM_OUT, EASE_OUT_QUAD)),
        Design::Lumen => (Timing::new(lumen::BASE, motion::EASE_MOVE), Timing::new(lumen::HOVER, motion::EASE_MOVE)),
    };
    Presence::absent(enter, exit, Instant::now())
}

fn item_presence(design: Design) -> PresenceList<u32, Notification> {
    match design {
        Design::Classic => {
            PresenceList::new(Timing::new(timing::ITEM_IN, EASE_OUT_EXPO), Timing::new(timing::ITEM_OUT, EASE_OUT_QUAD))
        }
        Design::Lumen => {
            PresenceList::new(Timing::new(lumen::HOVER, motion::EASE_MOVE), Timing::new(lumen::HOVER, motion::EASE_MOVE))
        }
    }
}

/// What an edit starts from. The old centre shows no days and has no control for them, and its
/// schedule was for every night: until somebody has chosen (`chosen`), its first edit takes all seven
/// days. The other design shows the service's Monday to Friday and keeps them.
fn first_days(schedule: Schedule, chosen: bool, design: Design) -> Schedule {
    match design {
        Design::Classic if !chosen => Schedule { days: Days::ALL, ..schedule },
        _ => schedule,
    }
}

/// The key of an app in `expanded`.
fn app_key(name: &str) -> String {
    name.trim().to_lowercase()
}

pub struct NotificationCenterPanel {
    pub ctx: PanelContext,
    pub state: NotificationCenterPanelState,
}

impl NotificationCenterPanel {
    fn is_open(&self, cx: &gpui::App) -> bool {
        self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID)
    }

    // ── schedule ──

    fn schedule(&self, cx: &gpui::App) -> Schedule {
        self.ctx.services.notifications.state.read(cx).schedule
    }

    /// Write the schedule down when it changed, whoever changed it.
    fn store_schedule(&mut self, cx: &mut Context<Self>) {
        let st = self.ctx.services.notifications.state.read(cx);
        let (schedule, known) = (st.schedule, st.schedule_known);
        if !known || self.state.stored.is_none_or(|s| s == schedule) {
            return;
        }
        self.state.stored = Some(schedule);
        self.state.chosen = true;
        let path = schedule::path();
        cx.background_spawn(async move {
            if let Err(e) = schedule::save(&path, &schedule) {
                tracing::warn!("dnd schedule: cannot save {}: {e}", path.display());
            }
        })
        .detach();
    }

    fn edit_schedule(&mut self, edit: impl FnOnce(&mut Schedule), cx: &mut Context<Self>) {
        let mut schedule = first_days(self.schedule(cx), self.state.chosen, theme(cx).design);
        edit(&mut schedule);
        self.ctx.services.notifications.handle.set_schedule(schedule);
    }

    fn time_field(&self, end: End) -> &Entity<TextInput> {
        match end {
            End::From => &self.state.from,
            End::To => &self.state.to,
        }
    }

    /// The field shows the schedule's own time again (nothing typed, or not a time).
    fn show_time(&mut self, end: End, schedule: Schedule, cx: &mut Context<Self>) {
        let time = if end == End::From { schedule.start } else { schedule.end };
        self.time_field(end).clone().update(cx, |input, cx| {
            if input.text() != time.label() {
                input.set_text(time.label(), cx);
            }
        });
    }

    /// Take the typed time; what is not a time leaves the old one.
    fn commit_time(&mut self, end: End, cx: &mut Context<Self>) {
        let mut schedule = self.schedule(cx);
        if let Some(time) = Tod::parse(self.time_field(end).read(cx).text()) {
            let slot = if end == End::From { &mut schedule.start } else { &mut schedule.end };
            if *slot != time {
                *slot = time;
                self.ctx.services.notifications.handle.set_schedule(schedule);
            }
        }
        self.show_time(end, schedule, cx);
    }

    fn on_time_event(&mut self, end: End, ev: &TextInputEvent, cx: &mut Context<Self>) {
        self.state.focus_next = Some(match ev {
            TextInputEvent::Submit => {
                self.commit_time(end, cx);
                FocusNext::Panel
            }
            TextInputEvent::Cancel => {
                let schedule = self.schedule(cx);
                self.show_time(end, schedule, cx);
                FocusNext::Panel
            }
            // Leaving the field takes the time (see `render`).
            TextInputEvent::Tab => FocusNext::After(match end {
                End::From => self.state.stops.from.clone(),
                End::To => self.state.stops.to.clone(),
            }),
            _ => return,
        });
        cx.notify();
    }

    fn toggle_plan(&mut self, cx: &mut Context<Self>) {
        self.state.schedule_open = !self.state.schedule_open;
        self.state.schedule_view.set_present(self.state.schedule_open, Instant::now());
        let schedule = self.schedule(cx);
        self.show_time(End::From, schedule, cx);
        self.show_time(End::To, schedule, cx);
        cx.notify();
    }

    // ── notification actions ──

    /// A click on an item: its default action (then the centre closes so the app can take
    /// focus), or just dismiss it.
    fn activate(&mut self, n: &Notification, cx: &mut Context<Self>) {
        let handle = &self.ctx.services.notifications.handle;
        let has_default = n.has_default_action();
        if has_default {
            handle.invoke_action(n.id, "default");
        }
        // Resident notifications stay after an action; the user asked to get rid of it.
        handle.dismiss(n.id);
        if has_default {
            self.ctx.shell.close_modal(cx);
        }
        cx.notify();
    }

    fn invoke(&mut self, id: u32, key: &str, cx: &mut Context<Self>) {
        let handle = &self.ctx.services.notifications.handle;
        handle.invoke_action(id, key);
        handle.dismiss(id);
        cx.notify();
    }

    /// Go to the app that sent `n`: its window last used, else start it. The centre closes.
    fn open_app(&mut self, app_id: &str, cx: &mut Context<Self>) {
        match self.app_window(app_id, cx) {
            Some((id, on_canvas)) => {
                self.niri(serde_json::json!({ "FocusWindow": { "id": id } }), cx);
                if on_canvas {
                    self.niri(serde_json::json!({ "CanvasFlyToWindow": { "id": id } }), cx);
                }
            }
            None => {
                self.ctx.shell.launch(app_id, cx);
            }
        }
        self.ctx.shell.close_modal(cx);
    }

    /// The window of app `app_id` that had the focus last, and whether it is on a canvas.
    fn app_window(&self, app_id: &str, cx: &gpui::App) -> Option<(u64, bool)> {
        let apps = self.ctx.services.apps.state.read(cx);
        let niri = self.ctx.niri.read(cx);
        let mine = |w: &str| w == app_id || ashd_svc_apps::find_app_for_window(&apps.apps, w).is_some_and(|a| a.id == app_id);
        let newest = niri
            .windows
            .values()
            .filter(|w| w.app_id.as_deref().is_some_and(mine))
            .max_by_key(|w| w.focus_timestamp.as_ref().map(|t| (t.secs, t.nanos)))?;
        Some((newest.id, newest.workspace_id.is_some_and(|ws| niri.is_canvas(ws))))
    }

    /// A niri action by its IPC form: this crate has no other use for the protocol's types.
    fn niri(&self, action: serde_json::Value, cx: &gpui::App) {
        match serde_json::from_value(action) {
            Ok(action) => self.ctx.shell.niri_action(action, cx),
            Err(e) => tracing::warn!("notification centre: {e}"),
        }
    }

    /// Show the reply field under notification `id` and focus it.
    fn begin_reply(&mut self, id: u32, placeholder: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.state.reply_for = Some(id);
        // An app's own words stay; an empty hint gets the board's.
        let placeholder = if placeholder.trim().is_empty() { "Reply" } else { placeholder };
        self.state.reply.update(cx, |input, cx| {
            input.set_text("", cx);
            input.set_placeholder(placeholder.to_string(), cx);
        });
        self.state.reply.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn end_reply(&mut self, cx: &mut Context<Self>) {
        self.state.reply_for = None;
        self.state.focus_next = Some(FocusNext::Panel);
        self.state.reply.update(cx, |input, cx| input.set_text("", cx));
        cx.notify();
    }

    /// Send the typed text as the inline reply (the notification is then dismissed).
    fn send_reply(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.state.reply_for else { return };
        let text = self.state.reply.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        let handle = &self.ctx.services.notifications.handle;
        handle.reply(id, &text);
        handle.dismiss(id);
        self.end_reply(cx);
    }

    fn on_reply_event(&mut self, ev: &TextInputEvent, cx: &mut Context<Self>) {
        match ev {
            TextInputEvent::Submit => self.send_reply(cx),
            TextInputEvent::Cancel => self.end_reply(cx),
            // The old face has no other tab stop: the key stays in the field.
            TextInputEvent::Tab if theme(cx).design == Design::Lumen => {
                self.state.focus_next = Some(FocusNext::After(self.state.stops.reply.clone()));
                cx.notify();
            }
            _ => {}
        }
    }

    /// The centre was opened on one note: show it, with its reply field.
    fn go_to(&mut self, target: NoteTarget, window: &mut Window, cx: &mut Context<Self>) {
        let st = self.ctx.services.notifications.state.read(cx);
        let Some(n) = st.notifications.iter().find(|n| n.id == target.id).cloned() else { return };
        self.state.expanded.insert(app_key(&n.app_name));
        self.state.reveal_note = Some(n.id);
        if let Some(placeholder) = n.reply_placeholder.as_deref().filter(|_| target.reply) {
            self.begin_reply(n.id, placeholder, window, cx);
        }
        cx.notify();
    }

    fn dismiss(&mut self, id: u32, cx: &mut Context<Self>) {
        self.ctx.services.notifications.handle.dismiss(id);
        cx.notify();
    }

    fn clear_group(&mut self, ids: &[u32], cx: &mut Context<Self>) {
        for id in ids {
            self.ctx.services.notifications.handle.dismiss(*id);
        }
        cx.notify();
    }
}

impl Panel for NotificationCenterPanel {
    const ID: PanelId = PanelId("notification-center");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle::PLAIN);
    const ANCHORS: &'static [&'static str] = &[ashd_shell_core::anchors::names::BELL];

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.services.notifications.state, |this: &mut Self, _, cx| {
            this.store_schedule(cx);
            // Changed elsewhere (quick settings): the fields follow, but not under the hand.
            let schedule = this.schedule(cx);
            for end in [End::From, End::To] {
                if this.state.typing != Some(end) {
                    this.show_time(end, schedule, cx);
                }
            }
            cx.notify();
        })
        .detach();
        // app glyphs in the group headers follow installs / icon-theme changes
        cx.observe(&ctx.services.apps.state, |_, _, cx| cx.notify()).detach();
        let reply = cx.new(|cx| TextInput::new("Reply", cx));
        cx.subscribe(&reply, |this: &mut Self, _, ev: &TextInputEvent, cx| this.on_reply_event(ev, cx)).detach();
        let time = |end: End, cx: &mut Context<Self>| {
            let input = cx.new(|cx| TextInput::new("00:00", cx));
            cx.subscribe(&input, move |this: &mut Self, _, ev: &TextInputEvent, cx| this.on_time_event(end, ev, cx)).detach();
            input
        };
        let state = NotificationCenterPanelState {
            focus: cx.focus_handle(),
            focus_next: None,
            stops: Stops {
                from: cx.focus_handle().tab_stop(true),
                to: cx.focus_handle().tab_stop(true),
                reply: cx.focus_handle().tab_stop(true),
            },
            stored: None,
            chosen: false,
            schedule_open: false,
            schedule_view: unfold(theme(cx).design),
            from: time(End::From, cx),
            to: time(End::To, cx),
            typing: None,
            ticker: None,
            reply,
            reply_for: None,
            hovered: None,
            hovered_group: None,
            expanded: HashSet::new(),
            reveal_note: None,
            scroll: ScrollHandle::new(),
            items: item_presence(theme(cx).design),
        };
        // The stored schedule is read off the main thread, then the service follows it.
        let path = schedule::path();
        let load = cx.background_executor().spawn(async move { schedule::load(&path) });
        cx.spawn(async move |this, cx| {
            let loaded = load.await;
            this.update(cx, |this, _| {
                this.state.chosen = loaded.is_some();
                let loaded = loaded.unwrap_or_default();
                this.state.stored = Some(loaded);
                this.ctx.services.notifications.handle.set_schedule(loaded);
            })
            .ok();
        })
        .detach();
        Self { ctx, state }
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        let Request::Notifications { op } = request else { return None };
        let open = self.is_open(cx);
        match (op, open) {
            (PanelOp::Open, _) | (PanelOp::Toggle, false) => {
                let anchor = self.ctx.shell.request_anchor(cx);
                self.ctx.shell.open_modal(Self::ID, anchor, cx);
            }
            (PanelOp::Close, _) | (PanelOp::Toggle, true) => self.ctx.shell.close_modal(cx),
        }
        Some(Response::Ok)
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.focus.focus(window, cx);
        self.state.items = item_presence(theme(cx).design);
        self.state.scroll = ScrollHandle::new();
        self.state.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(AGE_REFRESH).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        }));
        if let Some(target) = notes::take(cx) {
            self.go_to(target, window, cx);
        }
    }

    /// Escape in the reply field or a time field ends the typing first (the field does that
    /// itself); here only a schedule or a reply left open without the keyboard.
    fn on_escape(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.state.reply_for.is_none() {
            return false;
        }
        self.end_reply(cx);
        true
    }

    fn on_design(&mut self, design: Design, _: Option<&mut Window>, _: &mut Context<Self>) {
        self.state.items = item_presence(design);
        self.state.schedule_view = unfold(design);
    }

    fn on_close(&mut self, cx: &mut Context<Self>) {
        if let Some(end) = self.state.typing.take() {
            self.commit_time(end, cx);
        }
        self.state.ticker = None;
        self.state.schedule_open = false;
        self.state.schedule_view = unfold(theme(cx).design);
        self.state.reply_for = None;
        self.state.hovered = None;
        self.state.hovered_group = None;
        self.state.expanded.clear();
        self.state.reveal_note = None;
        cx.notify();
    }
}

// ── view ──────────────────────────────────────────────────────────────────────

/// A row as drawn: how visible it is, how far it is unfolded, and whether it is still there.
#[derive(Clone, Copy)]
struct Shown {
    fade: f32,
    unfolded: f32,
    here: bool,
}

/// The × of a note or a group: there under the pointer and with the keyboard on it.
fn fading_close(id: ElementId, on: bool, top: f32, close: kit::Button, window: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
    let inside = window.use_keyed_state(ElementId::NamedChild(std::sync::Arc::new(id.clone()), "inside".into()), cx, |_, cx| cx.focus_handle());
    let inside = inside.read(cx).clone();
    let on = on || (inside.contains_focused(window, cx) && window.last_input_was_keyboard());
    let close = div().track_focus(&inside).child(close);
    follow(id, if on { 1. } else { 0. }, Timing::new(lumen::HOVER, motion::EASE_MOVE), move |p| {
        div().absolute().right(px(-6.)).top(px(top)).opacity(p).child(close)
    })
    .fade()
}

impl NotificationCenterPanel {
    fn header(&self, empty: bool, cx: &mut Context<Self>) -> Div {
        kit::head("Notifications", cx).when(!empty, |d| {
            d.child(kit::link("nc-clear-all", "Clear all").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.ctx.services.notifications.handle.dismiss_all();
                this.state.items = item_presence(theme(cx).design);
                cx.notify();
            })))
        })
    }

    /// One note: title, text, progress, then its buttons or the reply field.
    fn note(&self, n: &Notification, here: bool, old: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let id = n.id;
        let now = n.needs_you_now();
        let (title_ink, text_ink) = match (now, old) {
            (true, _) => (t.on_accent, t.now_muted),
            (_, true) => (t.fg_muted, t.subtle),
            _ => (t.strong, t.fg_muted),
        };
        let own = |what: &str| ElementId::from(SharedString::from(format!("nc-{id}-{what}")));
        let small = |b: kit::Button| if now { b.small().on_white() } else { b.small() };

        let close = kit::close_button(own("close"));
        let close = if now { close.on_white() } else { close }.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.dismiss(id, cx);
        }));

        let title = if n.summary.trim().is_empty() { n.app_name.clone() } else { n.summary.clone() };
        let mut el = div()
            .id(ElementId::from(("nc-item", id)))
            .relative()
            .cursor_pointer()
            .map(|d| {
                // The white card inside the list keeps the text where the other notes have it.
                if now {
                    d.ml(px(geom::NOTE_INDENT - 12.)).mt(px(4.)).mb(px(10.)).py(px(8.)).px(px(12.)).rounded(px(radius::control())).bg(t.accent)
                } else {
                    d.pt(px(6.)).pb(px(10.)).pl(px(geom::NOTE_INDENT))
                }
            })
            .child(
                kit::clip(kit::body(title, cx))
                    .pr(px(28.))
                    .font_weight(if old && !now { FontWeight::NORMAL } else { FontWeight::MEDIUM })
                    .text_color(title_ink),
            );
        if !n.body.trim().is_empty() {
            el = el.child(kit::body(n.body.clone(), cx).text_color(text_ink).line_clamp(3).text_ellipsis());
        }
        if let Some(p) = n.progress {
            let line = light_line(f32::from(p) / 100.0).key("progress");
            el = el.child(div().mt(px(10.)).mb(px(2.)).child(if now { line.on_white() } else { line }));
        }
        if self.state.reply_for == Some(id) {
            // Clicks inside the field must not reach the note (that would dismiss it).
            el = el.child(
                div()
                    .id(own("reply-row"))
                    .mt(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_default()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        kit::field(self.state.reply.read(cx).is_focused(window), cx)
                            .flex_1()
                            .min_w_0()
                            .track_focus(&self.state.stops.reply)
                            .child(div().flex_1().min_w_0().child(self.state.reply.clone())),
                    )
                    .child(small_send(own("send"), now).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.send_reply(cx);
                    }))),
            );
        } else {
            let reply = n.reply_placeholder.clone().map(|placeholder| {
                small(kit::button(own("reply"), "Reply")).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.begin_reply(id, &placeholder, window, cx);
                }))
            });
            let mut buttons: Vec<kit::Button> = reply.into_iter().collect();
            for (ix, a) in n.button_actions().enumerate() {
                let key = a.key.clone();
                let b = kit::button(own(&format!("action-{ix}")), a.label.clone());
                let b = if now && buttons.is_empty() { b.primary() } else { b };
                buttons.push(small(b).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.invoke(id, &key, cx);
                })));
            }
            if !buttons.is_empty() {
                el = el.child(div().flex().flex_wrap().gap(px(8.)).mt(px(10.)).children(buttons));
            }
        }
        let close = fading_close(own("x"), self.state.hovered == Some(id), 2., close, window, cx);
        let n = n.clone();
        el.child(close)
            .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                if *on {
                    this.state.hovered = Some(id);
                } else if this.state.hovered == Some(id) {
                    this.state.hovered = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                // A row that is fading out is already gone.
                if here {
                    this.activate(&n, cx)
                }
            }))
            .into_any_element()
    }

    /// The sender's glyph, 18 px: the line glyph of an app that has one, else the app's own
    /// icon, else a guess.
    fn group_icon(&self, group: &Group, cx: &gpui::App) -> AnyElement {
        let muted = theme(cx).fg_muted;
        let glyph = |ic: Icon| icon(ic, geom::GLYPH).text_color(muted).into_any_element();
        let Some(newest) = group.items.first() else { return glyph(Icon::Chat) };
        let apps = &self.ctx.services.apps.state.read(cx).apps;
        if let Some(ic) = groups::own_glyph(newest, groups::sender_app(apps, newest)) {
            return glyph(ic);
        }
        let guess = groups::guessed_glyph(newest);
        match group.items.iter().find_map(|n| groups::app_icon_path(apps, n)) {
            Some(path) => ashd_ui::theme_icon(path, geom::GLYPH)
                .with_fallback(move || icon(guess, geom::GLYPH).text_color(muted).into_any_element())
                .into_any_element(),
            None => glyph(guess),
        }
    }

    /// The right end of a group's header: its time, and under the pointer a × that clears the
    /// app (a single note has its own).
    fn group_end(&self, key: &str, group: &Group, time: String, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let time = kit::num(time, cx).text_color(theme(cx).subtle);
        if group.items.len() < 2 {
            return time;
        }
        let on = self.state.hovered_group.as_deref() == Some(key);
        let own = |what: &str| ElementId::from(SharedString::from(format!("nc-group-{key}-{what}")));
        let ids: Vec<u32> = group.items.iter().map(|n| n.id).collect();
        let close = kit::close_button(own("close")).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.clear_group(&ids, cx)));
        div()
            .relative()
            .flex_none()
            .child(follow(own("time"), if on { 0. } else { 1. }, Timing::new(lumen::HOVER, motion::EASE_MOVE), move |p| div().opacity(p).child(time)).fade())
            .child(fading_close(own("x"), on, -6., close, window, cx))
    }

    fn group(&self, group: &Group, rows: &HashMap<u32, Shown>, now: chrono::DateTime<Local>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let key = app_key(&group.app);
        let own = |what: &str| ElementId::from(SharedString::from(format!("nc-group-{key}-{what}")));
        let shown = |id: u32| rows.get(&id).copied().unwrap_or(Shown { fade: 1., unfolded: 1., here: true });
        let title = group.title().to_string();
        let app_id = group.items.first().and_then(|n| {
            groups::sender_app(&self.ctx.services.apps.state.read(cx).apps, n).map(|a| a.id.clone())
        });
        let name: AnyElement = match app_id {
            // The app's name goes to the app.
            Some(id) => {
                let (muted, strong, text) = (t.fg_muted, t.strong, title.clone());
                div()
                    .id(own("open"))
                    .min_w_0()
                    .cursor_pointer()
                    .child(ashd_ui::hovered("name", move |p| {
                        div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(ashd_ui::mix(muted, strong, p)).child(text)
                    }))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_app(&id, cx)))
                    .into_any_element()
            }
            None => kit::clip(div()).child(title.clone()).into_any_element(),
        };
        let time = group.items.first().map(|n| groups::time_label(n.received, now)).unwrap_or_default();
        let header = div()
            .relative()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_h(px(24.))
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(t.fg_muted)
            .child(self.group_icon(group, cx))
            .child(div().flex_1().min_w_0().flex().child(name))
            .child(self.group_end(&key, group, time, window, cx))
            .id(own("head"))
            .on_hover(cx.listener({
                let key = key.clone();
                move |this, on: &bool, _, cx| {
                    this.state.hovered_group = on.then(|| key.clone());
                    cx.notify();
                }
            }));

        let present: Vec<bool> = group.items.iter().map(|n| shown(n.id).here).collect();
        let (visible, more) = groups::visible(&present, self.state.expanded.contains(&key));
        // The last note takes its header with it.
        let whole = group.items.iter().map(|n| shown(n.id)).fold((0f32, 0f32), |(f, u), s| (f.max(s.fade), u.max(s.unfolded)));
        let going = !present.contains(&true);
        let mut col = div().w_full().flex().flex_col().opacity(whole.0).border_t_1().border_color(t.line).pt(px(14.)).px(px(popup::PAD)).pb(px(4.)).child(header);
        for ix in visible {
            let n = &group.items[ix];
            let s = shown(n.id);
            let note = self.note(n, s.here, groups::is_old(n.received, now), window, cx);
            let (fade, open) = if going { (1., 1.) } else { (s.fade, s.unfolded) };
            col = col.child(reveal(ElementId::from(("nc-row", n.id)), open, move |_| div().w_full().opacity(fade).child(note)));
        }
        if more > 0 {
            let key = key.clone();
            let link = kit::link(own("more"), format!("{more} more from {title}")).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.state.expanded.insert(key.clone());
                cx.notify();
            }));
            col = col.child(div().flex().ml(px(geom::NOTE_INDENT)).mb(px(12.)).child(link));
        }
        reveal(own("fold"), whole.1, move |_| col).into_any_element()
    }

    /// "Do not disturb": the switch, what it does in words, and the schedule under it.
    fn quiet_block(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let st = self.ctx.services.notifications.state.read(cx);
        let (dnd, line, schedule) = (st.dnd, st.dnd_line(), st.schedule);
        let handle = self.ctx.services.notifications.handle.clone();
        let plan_focus = window.use_keyed_state("nc-plan-focus", cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone();
        let row = div()
            .id("nc-dnd-text")
            .relative()
            .cursor_pointer()
            .track_focus(&plan_focus)
            .child(kit::focus_mark(&plan_focus, radius::row()))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_plan(cx)))
            .child(
                kit::setting("nc-dnd-row", "Do not disturb")
                    .icon(if dnd { Icon::BellOff } else { Icon::Bell })
                    .sub(line)
                    .line(false)
                    .focusable(false)
                    .control(kit::toggle("nc-dnd", dnd).on_change(move |on, _, _| handle.set_dnd(*on))),
            );
        let mut block = div().flex_none().border_t_1().border_color(t.line).child(row);

        let at = Instant::now();
        let view = self.state.schedule_view;
        if view.is_gone(at) {
            return block;
        }
        let (fade, open) = (view.value(at), view.movement(at));
        let days = (0..7).map(|day| {
            let on = schedule.days.has(day);
            let (ink, edge) = if on { (t.strong, t.subtle) } else { (t.subtle, t.line_2) };
            let name = Days::NAMES[day];
            let focus = window.use_keyed_state(ElementId::from(("nc-day-focus", day)), cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone();
            div()
                .id(ElementId::from(("nc-day", day)))
                .relative()
                .track_focus(&focus)
                .child(kit::focus_mark(&focus, radius::round(geom::DAY)))
                .size(px(geom::DAY))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::round(geom::DAY)))
                .border_1()
                .border_color(edge)
                .text_size(px(13.))
                .text_color(ink)
                .cursor_pointer()
                .child(SharedString::from(&name[..1]))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.edit_schedule(|s| s.days = s.days.with(day, !s.days.has(day)), cx)
                }))
        });
        let days = div().flex().gap(px(6.)).mb(px(14.)).children(days.collect::<Vec<_>>());
        let time = |input: &Entity<TextInput>, stop: &FocusHandle, cx: &gpui::App| {
            // `.s-field.s-num`: the mono face at the field's own 14 px.
            kit::field_small(input.read(cx).is_focused(window), cx)
                .w(px(geom::TIME_W))
                .px(px(11.))
                .text_size(px(14.))
                .line_height(px(20.))
                .track_focus(stop)
                .child(div().flex_1().min_w_0().child(input.clone()))
        };
        let times = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .text_size(px(13.))
            .text_color(t.fg_muted)
            .child("From")
            .child(time(&self.state.from, &self.state.stops.from, cx))
            .child("to")
            .child(time(&self.state.to, &self.state.stops.to, cx));
        let plan = div()
            .w_full()
            .opacity(fade)
            .pl(px(geom::PLAN_INDENT))
            .pr(px(popup::PAD))
            .pb(px(20.))
            .child(
                div().flex().items_center().mb(px(14.)).child(kit::small("Turn on by itself", cx).flex_1()).child(
                    kit::toggle("nc-schedule", schedule.enabled).on_change(cx.listener(|this, on: &bool, _, cx| {
                        let on = *on;
                        this.edit_schedule(|s| s.enabled = on, cx);
                    })),
                ),
            )
            .child(days)
            .child(times);
        block = block.child(reveal("nc-schedule-reveal", open, move |_| plan));
        block
    }
}

/// The white arrow that sends a reply (40×40).
fn small_send(id: ElementId, on_white: bool) -> kit::Button {
    let b = kit::icon_button(id, Icon::ArrowUp).primary();
    if on_white { b.on_white() } else { b }
}

impl Render for NotificationCenterPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl NotificationCenterPanel {
    /// Every frame, in both designs.
    pub(crate) fn keep_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The keyboard: where a text field sent it, and a time field that lost it takes its time.
        if let Some(next) = self.state.focus_next.take() {
            let panel = self.state.focus.clone();
            window.defer(cx, move |window, cx| match next {
                FocusNext::Panel => panel.focus(window, cx),
                FocusNext::After(stop) => {
                    stop.focus(window, cx);
                    window.focus_next(cx);
                }
            });
        }
        // A control that had the focus may be gone with its note ("Clear all"): the panel takes
        // it back, or Escape would reach nobody.
        let (panel, this) = (self.state.focus.clone(), cx.entity());
        window.on_next_frame(move |window, cx| {
            let me = this.read(cx);
            // A field that was just given the focus is not drawn yet.
            let field = [&me.state.reply, &me.state.from, &me.state.to].into_iter().any(|i| i.read(cx).is_focused(window));
            if me.is_open(cx) && !field && !panel.contains_focused(window, cx) {
                panel.focus(window, cx);
            }
        });
        for (stop, input) in [
            (&self.state.stops.from, &self.state.from),
            (&self.state.stops.to, &self.state.to),
            (&self.state.stops.reply, &self.state.reply),
        ] {
            if stop.is_focused(window) {
                let input = input.focus_handle(cx);
                window.defer(cx, move |window, cx| input.focus(window, cx));
            }
        }
        let typing = [End::From, End::To].into_iter().find(|e| self.time_field(*e).read(cx).is_focused(window));
        if let Some(left) = self.state.typing.filter(|was| Some(*was) != typing) {
            let this = cx.entity();
            window.defer(cx, move |_, cx| this.update(cx, |this, cx| this.commit_time(left, cx)));
        }
        self.state.typing = typing;
        // The note went (its app withdrew it) while a reply was being typed.
        if self.state.reply_for.is_some_and(|id| !self.ctx.services.notifications.state.read(cx).notifications.iter().any(|n| n.id == id)) {
            self.state.reply_for = None;
            self.state.focus.clone().focus(window, cx);
        }
    }

    pub(crate) fn render_lumen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.keep_keyboard(window, cx);
        let st = self.ctx.services.notifications.state.read(cx).clone();
        let tick = Instant::now();
        self.state.items.sync(tick, st.notifications.iter().map(|n| (n.id, n.clone())));
        if self.state.items.is_animating(tick) || self.state.schedule_view.is_animating(tick) {
            window.request_animation_frame();
        }
        // Present and still-leaving rows (the latter fade and fold in place).
        let entries = self.state.items.entries(tick).to_vec();
        let rows: HashMap<u32, Shown> = entries
            .iter()
            .map(|e| (e.key, Shown { fade: e.presence.value(tick), unfolded: e.presence.movement(tick), here: e.is_present() }))
            .collect();
        let displayed: Vec<Notification> = entries.into_iter().map(|e| e.value).collect();
        let empty = displayed.is_empty();
        let groups = group_by_app(&displayed);
        if let Some(id) = self.state.reveal_note.take()
            && let Some(ix) = groups.iter().position(|g| g.items.iter().any(|n| n.id == id))
        {
            self.state.scroll.scroll_to_item(ix);
        }

        let now = Local::now();
        let list = if empty {
            let t = theme(cx);
            div()
                .flex_none()
                .border_t_1()
                .border_color(t.line)
                .child(kit::empty("All caught up", "Notifications from your apps show up here.", cx).pt(px(28.)).pb(px(36.)))
                .into_any_element()
        } else {
            let mut list = div()
                .id("nc-list")
                .min_h(px(0.))
                .max_h(px(geom::LIST_MAX_H))
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .track_scroll(&self.state.scroll);
            for g in &groups {
                list = list.child(div().flex_none().child(self.group(g, &rows, now, window, cx)));
            }
            list.into_any_element()
        };
        let quiet = st.dnd.then(|| kit::small("New ones arrive silently and wait here.", cx).px(px(popup::PAD)).pb(px(14.)));

        let place = self.ctx.shell.popup_place(Spot::Left, popup::NOTIFICATIONS_W, cx);
        let panel = kit::focus_scope(
            place.put(kit::popup(cx)).track_focus(&self.state.focus).key_context("NotificationCenter").overflow_hidden(),
        )
        .child(self.header(empty, cx).flex_none())
        .children(quiet)
        .child(list)
        .child(self.quiet_block(window, cx));
        div().size_full().relative().child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The switch turned on for the first time: every night in the old centre, Monday to Friday in
    /// Lumen's; days that were chosen stay in both.
    #[test]
    fn the_first_turn_on_in_both_designs() {
        let on = |from, chosen, design| Schedule { enabled: true, ..first_days(from, chosen, design) };
        let new = Schedule::default();
        assert_eq!(on(new, false, Design::Classic), Schedule { enabled: true, days: Days::ALL, ..new });
        assert_eq!(on(new, false, Design::Lumen), Schedule { enabled: true, days: Days::WEEKDAYS, ..new });
        // Monday to Friday chosen in Lumen's centre is a choice, though it looks like the default
        assert_eq!(on(new, true, Design::Classic).days, Days::WEEKDAYS);
        let weekend = Schedule { days: Days::WEEKEND, ..new };
        assert_eq!(on(weekend, true, Design::Classic).days, Days::WEEKEND);
    }
}
