//! The windows of a dock button (`DockPeek.dc.html`): hovering a button of an app with two or more
//! windows for 300 ms opens them above the button (the overlay host's popup motion).
//!
//! - **Up to five windows: cards**, the most recently used first: title, age, picture
//!   ([`crate::thumbs`]; the app's mark until it arrives). ← → or the pointer choose, ↵ or a click
//!   goes there (niri switches workspace; on a canvas the view flies to it), `w` closes the chosen
//!   window, as does the × a card shows in place of its age under the pointer.
//! - **Six or more: a list** with a search field that has the keyboard as soon as it opens; the
//!   filter matches the title (and the app id), case-insensitively. Rows are grouped by age
//!   ("Last hour", "Today", "Earlier"); the caption of the rows in view stays on top, and the
//!   popup never changes its size. ↑ ↓ or the pointer choose. The rest has no button of its own:
//!   a right click on a row opens its menu, which names the keys: go (↵), move the window to this
//!   desk (shift ↵), tick it (space; ctrl space while something is typed), tick everything listed
//!   (ctrl shift A), close it (ctrl W). The footer closes what is listed, or what is ticked;
//!   more than ten at once asks once.
//!
//! Both open on the window used before the one in focus, so hover and ↵ switch like Alt+Tab.
//! Order and groups are those of the moment it opened ([`model::Snapshot`]).
//!
//! The popup is a `Modal` of the shell's overlay host (like the dock menu): it needs the
//! keyboard. The modal surface covers the bar, so the panel draws a transparent stand-in over
//! the dock button that keeps the button's click (cycle), middle click (new window), wheel
//! (cycle) and right click (the dock menu). The pointer may travel from the button into the
//! popup; leaving both closes it after 200 ms. When it closes with the pointer on the button
//! (Escape, a key), the button does not reopen it until the pointer has left it. A list with
//! something typed or ticked stays open when the pointer wanders off (Escape or a click outside
//! close it).

use std::{cell::Cell, collections::HashSet, rc::Rc, sync::Arc, time::{Duration, Instant}};

use ashd_niri::niri_ipc::{Action, WorkspaceReferenceArg};
use ashd_shell_core::{ModalAnchor, ModalStyle, Panel, PanelContext, PanelId, Placement, ShellHandle, Spot};
use ashd_tokens::metrics::{self, popup, radius};
use ashd_ui::{
    Design, Icon, TextInput, TextInputEvent, alpha,
    anim::motion,
    fx::follow,
    icon, kit,
    presence::Timing,
    theme,
};
use chrono::Timelike as _;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, DispatchPhase, DisplayId, Entity, FocusHandle, Focusable as _, Global,
    InteractiveElement as _, IntoElement, KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    ObjectFit, ParentElement as _, Pixels, Point, Render, RenderImage, ScrollEvent, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, actions, canvas, div, img, point,
    prelude::*, px,
};

use crate::{
    DockItem, Mark, classic, cycle, geom, menu,
    model::{self, Entry, Snapshot},
    scroll_steps, thumbs, visible_windows_mru,
};

actions!(dock_windows, [CloseRow, MoveRowHere, TickAll, CloseListed]);

/// What the preview is for (set by the dock right before it opens the modal).
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub item: DockItem,
    /// The display of the dock that was hovered.
    pub display: Option<DisplayId>,
    /// Its niri output ("here" is the desk it shows).
    pub output: Option<String>,
    /// The dock button, output-local.
    pub icon: Option<ModalAnchor>,
}

#[derive(Default)]
struct Pending(Option<Target>);

impl Global for Pending {}

/// The key of a button whose preview just closed under the pointer, and when.
#[derive(Default)]
struct Suppressed(Option<(String, Instant)>);

impl Global for Suppressed {}

/// Open the preview for `target`.
pub fn begin(target: Target, shell: &ShellHandle, cx: &mut App) {
    let (display, anchor) = (target.display, target.icon);
    crate::set_opened(&target.item.key, display, cx);
    cx.set_global(Pending(Some(target)));
    match display {
        Some(d) => shell.open_modal_on(DockWindowsPanel::ID, d, anchor, cx),
        None => shell.open_modal(DockWindowsPanel::ID, anchor, cx),
    }
}

/// The preview of `key` closed while the pointer was on its button: hovering on does not
/// open it again.
pub fn suppressed(key: &str, cx: &App) -> bool {
    cx.try_global::<Suppressed>().and_then(|s| s.0.as_ref()).is_some_and(|(k, _)| k == key)
}

/// The windows or the menu of `key` closed: its button does not open its windows until the
/// pointer has left it.
pub fn suppress(key: String, cx: &mut App) {
    cx.set_global(Suppressed(Some((key, Instant::now()))));
}

/// The pointer left the button of `key`, or came to it. Neither counts right after the close: the
/// bar sees the pointer leave and come back while the leaving surface goes away. But it does not
/// always see it come back (nor leave then), so a later arrival is a new one and counts as well.
pub fn clear_suppressed(key: &str, cx: &mut App) {
    let settled = cx
        .try_global::<Suppressed>()
        .and_then(|s| s.0.as_ref())
        .is_some_and(|(k, at)| k == key && at.elapsed() >= geom::SUPPRESS_SETTLE);
    if settled {
        cx.set_global(Suppressed(None));
    }
}

/// Cards up to [`geom::MAX_CARDS`] windows, the list from there on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Cards,
    List,
}

pub fn mode_for(windows: usize) -> Mode {
    if windows > geom::MAX_CARDS { Mode::List } else { Mode::Cards }
}

/// Width of the popup of `n` cards, its border included (810 for the board's four).
pub fn cards_width(n: usize) -> f32 {
    let n = n.max(1) as f32;
    n * geom::CARD_W + (n - 1.0) * geom::CARD_GAP + 2.0 * geom::CARD_GAP + 2.0
}

/// The empty search field.
pub fn placeholder(windows: usize) -> String {
    format!("Find among {windows} window{}", if windows == 1 { "" } else { "s" })
}

/// The footer's right end: what it closes, and the question before more than ten go.
pub fn close_label(ticked: usize, listed: usize, ask: bool) -> Option<String> {
    match (ticked, listed) {
        (0, 0) => None,
        (0, n) | (n, _) if ask => Some(format!("Close {n} windows?")),
        (0, n) => Some(format!("Close all {n}")),
        (n, _) => Some(format!("Close {n}")),
    }
}

/// A row of a list row's own menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowAct {
    Go,
    MoveHere,
    Tick,
    TickAll,
    Close,
}

/// The menu of a list row (right click): it acts on the row under the cursor.
#[derive(Clone, Debug)]
pub(crate) struct RowMenu {
    at: Point<Pixels>,
    on: usize,
    acts: Vec<RowAct>,
}

/// Top left corner of a menu `w`×`h` opened at `at`: below and right of the pointer, on the other
/// side of it where the output ends, never outside.
fn menu_origin(at: (f32, f32), (w, h): (f32, f32), output: (f32, f32)) -> (f32, f32) {
    let fit = |at: f32, len: f32, room: f32| {
        let v = if at + len > room - popup::GAP { at - len } else { at };
        v.min(room - popup::GAP - len).max(popup::GAP)
    };
    (fit(at.0, w, output.0), fit(at.1, h, output.1))
}

pub struct DockWindowsPanel {
    pub(crate) ctx: PanelContext,
    pub(crate) target: Option<Target>,
    /// Between `on_open` and `on_close`.
    pub(crate) open: bool,
    pub(crate) open_seq: u64,
    pub(crate) mode: Mode,
    /// The app's windows, most recently used first, when the popup opened: the order of the cards
    /// and rows (a focus change while it is open moves nothing).
    pub(crate) order: Snapshot,
    /// How far into the day it opened.
    pub(crate) since_midnight: Duration,
    /// Cards: the chosen window.
    pub(crate) pick: Option<u64>,
    /// The card or row under the pointer: it shows a × in place of its age.
    pub(crate) under: Option<u64>,
    // list
    pub(crate) input: Entity<TextInput>,
    placeholder: String,
    pub(crate) query: String,
    pub(crate) cursor: usize,
    pub(crate) ticked: HashSet<u64>,
    pub(crate) row_menu: Option<RowMenu>,
    /// "Close N" for more than ten windows was pressed once.
    pub(crate) confirm: bool,
    pub(crate) scroll: ScrollHandle,
    pub(crate) focus: FocusHandle,
    // pointer
    /// Its last position on the surface (`None`: not moved since the preview opened, i.e.
    /// still on the button).
    pub(crate) pointer: Option<Point<Pixels>>,
    pub(crate) inside: bool,
    pub(crate) leave_seq: u64,
    pub(crate) card: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(crate) scroll_acc: f32,
    // pictures
    pub(crate) thumbs: thumbs::Thumbs,
    pub(crate) scale: f32,
}

impl DockWindowsPanel {
    fn entries(&self, cx: &App) -> Vec<Entry> {
        let Some(t) = &self.target else { return Vec::new() };
        let niri = self.ctx.niri.read(cx);
        let here = model::here_desk(niri, t.output.as_deref());
        model::entries(niri, &t.item.app_id, here, &self.order, self.since_midnight)
    }

    /// The windows in the order the face shows them, before any filter.
    fn shown(&self, cx: &App) -> Vec<u64> {
        match theme(cx).design {
            Design::Classic => self.classic_entries(cx).iter().map(|e| e.id).collect(),
            Design::Lumen => self.entries(cx).iter().map(|e| e.id).collect(),
        }
    }

    /// The desk "here" is (the workspace "Move here" moves to).
    pub(crate) fn here(&self, cx: &App) -> Option<u64> {
        let t = self.target.as_ref()?;
        model::here_desk(self.ctx.niri.read(cx), t.output.as_deref())
    }

    fn is_open(&self, cx: &App) -> bool {
        self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID)
    }

    /// Close the preview, if it is still the open modal (never another one).
    pub(crate) fn close(&self, cx: &mut App) {
        if self.is_open(cx) {
            self.ctx.shell.close_modal(cx);
        }
    }

    pub(crate) fn go(&mut self, id: u64, cx: &mut Context<Self>) {
        cycle::focus_window(&self.ctx.shell, self.ctx.niri.read(cx), id, cx);
        self.close(cx);
    }

    pub(crate) fn close_window(&mut self, id: u64, cx: &mut Context<Self>) {
        self.ctx.shell.niri_action(Action::CloseWindow { id: Some(id) }, cx);
        self.ticked.remove(&id);
        cx.notify();
    }

    pub(crate) fn move_here(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(here) = self.here(cx) else { return };
        let action = Action::MoveWindowToWorkspace {
            window_id: Some(id),
            reference: WorkspaceReferenceArg::Id(here),
            focus: false,
        };
        self.ctx.shell.niri_action(action, cx);
    }

    pub(crate) fn new_window(&mut self, cx: &mut Context<Self>) {
        // (nothing twice while the popup fades out)
        if let Some(t) = self.target.as_ref().filter(|_| self.is_open(cx)) {
            let what = t.item.app.as_ref().map(|a| a.id.clone()).unwrap_or_else(|| t.item.app_id.clone());
            self.ctx.shell.launch(&what, cx);
        }
        self.close(cx);
    }

    /// The dock button's click / wheel (the stand-in over it).
    pub(crate) fn cycle(&mut self, steps: i32, cx: &mut Context<Self>) {
        let Some(t) = self.target.clone() else { return };
        let mru = visible_windows_mru(self.ctx.niri.read(cx), &t.item.app_id);
        cycle::cycle(&self.ctx.shell, &self.ctx.niri, &t.item.key, &mru, steps, cx);
        self.pick = None;
        cx.notify();
    }

    // ── pointer ───────────────────────────────────────────────────────────────

    fn on_icon(&self, p: Point<Pixels>) -> bool {
        self.target.as_ref().and_then(|t| t.icon).is_some_and(|b| b.contains(&p))
    }

    /// Inside the popup, on the button, or in the corridor between them.
    fn hit(&self, p: Point<Pixels>) -> bool {
        if self.row_menu.is_some() || self.on_icon(p) || self.card.get().is_some_and(|b| b.contains(&p)) {
            return true;
        }
        match (self.target.as_ref().and_then(|t| t.icon), self.card.get()) {
            (Some(icon), Some(card)) => {
                p.x >= icon.left() && p.x <= icon.right() && p.y >= card.bottom() - px(1.) && p.y <= icon.top() + px(1.)
            }
            _ => false,
        }
    }

    pub(crate) fn pointer_moved(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        // The pointer leaving the surface arrives as a move far outside it (shell-core's
        // `pointer_exit_reset`): it counts as outside, but it is not where the pointer is.
        if p.x >= px(0.) && p.y >= px(0.) {
            self.pointer = Some(p);
        }
        let inside = self.hit(p);
        if inside == self.inside {
            return;
        }
        self.inside = inside;
        self.leave_seq += 1;
        if inside || !self.open {
            return;
        }
        let seq = self.leave_seq;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(geom::LEAVE_DELAY).await;
            this.update(cx, |this, cx| {
                if this.leave_seq == seq && !this.inside && this.open && !this.in_use() {
                    this.close(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The list is being worked with (something typed or ticked): the pointer wandering off
    /// does not throw that away; Escape, a click outside or going to a window still close it.
    fn in_use(&self) -> bool {
        self.mode == Mode::List && (!self.query.is_empty() || !self.ticked.is_empty() || self.row_menu.is_some())
    }

    // ── keyboard ──────────────────────────────────────────────────────────────

    pub(crate) fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = k.modifiers;
        let plain = !(m.control || m.alt || m.platform || m.function || m.shift);
        match self.mode {
            Mode::Cards => {
                let ids = self.shown(cx);
                // (both faces mark the same window: the picked one, else the one in focus)
                let current = self.highlighted(&self.entries(cx)).and_then(|id| ids.iter().position(|x| *x == id));
                match k.key.as_str() {
                    "left" | "right" if plain && !ids.is_empty() => {
                        let n = ids.len() as i32;
                        let d = if k.key == "left" { -1 } else { 1 };
                        let next = match current {
                            Some(c) => (c as i32 + d).rem_euclid(n),
                            None if d > 0 => 0,
                            None => n - 1,
                        };
                        self.pick = Some(ids[next as usize]);
                        cx.notify();
                    }
                    "enter" => {
                        if let Some(id) = current.map(|c| ids[c]).or(ids.first().copied()) {
                            self.go(id, cx);
                        }
                    }
                    "w" if plain => {
                        if let Some(id) = current.map(|c| ids[c]) {
                            self.close_window(id, cx);
                        }
                    }
                    _ => {}
                }
            }
            Mode::List => {
                // space ticks the cursor row while nothing is typed (else it is a space; ctrl+space
                // always ticks)
                let ctrl = m.control && !(m.alt || m.platform || m.function || m.shift);
                if k.key == "space" && self.row_menu.is_none() && (ctrl || plain && self.query.is_empty()) {
                    if let Some(id) = self.cursor_id(cx) {
                        self.toggle_tick(id, cx);
                    }
                    cx.stop_propagation();
                }
            }
        }
    }

    /// Cards: the chosen one (else, after a cycle on the button, the app's focused window).
    fn highlighted(&self, entries: &[Entry]) -> Option<u64> {
        self.pick.filter(|p| entries.iter().any(|e| e.id == *p)).or_else(|| entries.iter().find(|e| e.focused).map(|e| e.id))
    }

    fn on_input(&mut self, ev: &TextInputEvent, cx: &mut Context<Self>) {
        match ev {
            TextInputEvent::Changed => {
                self.query = self.input.read(cx).text().to_string();
                self.cursor = 0;
                self.confirm = false;
                self.row_menu = None;
                self.scroll.set_offset(point(px(0.), px(0.)));
                self.want_thumbs(cx);
                cx.notify();
            }
            TextInputEvent::Up => self.step(-1, cx),
            TextInputEvent::Down => self.step(1, cx),
            TextInputEvent::Submit => {
                if let Some(act) = self.row_menu.as_ref().and_then(|m| m.acts.get(m.on).copied()) {
                    self.act(act, cx);
                } else if let Some(id) = self.cursor_id(cx) {
                    self.go(id, cx);
                }
            }
            TextInputEvent::Cancel => {
                // one thing at a time: the row's menu, what is typed, what is ticked, the popup
                if self.row_menu.take().is_some() {
                } else if !self.query.is_empty() {
                    self.input.update(cx, |i, cx| i.clear(cx));
                    self.query.clear();
                    self.cursor = self.first_row(cx);
                    self.scroll.set_offset(point(px(0.), px(0.)));
                    self.want_thumbs(cx);
                } else if !self.ticked.is_empty() {
                    self.ticked.clear();
                } else {
                    self.close(cx);
                }
                self.confirm = false;
                cx.notify();
            }
            TextInputEvent::Tab | TextInputEvent::Blur => {}
        }
    }

    /// The window under the list cursor.
    pub(crate) fn cursor_id(&self, cx: &App) -> Option<u64> {
        let rows = self.listed(cx);
        rows.get(self.cursor.min(rows.len().saturating_sub(1))).copied()
    }

    /// The row the list starts on: Lumen the window used before the one in focus, the old list its
    /// first one.
    fn first_row(&self, cx: &App) -> usize {
        match theme(cx).design {
            Design::Classic => 0,
            Design::Lumen => model::first_choice(&self.entries(cx)),
        }
    }

    pub(crate) fn app_id(&self) -> &str {
        self.target.as_ref().map_or("", |t| t.item.app_id.as_str())
    }

    /// ↑ ↓: in the row's menu when it is open, else in the list.
    fn step(&mut self, d: i32, cx: &mut Context<Self>) {
        match &mut self.row_menu {
            Some(m) => {
                m.on = (m.on as i32 + d).rem_euclid(m.acts.len() as i32) as usize;
                cx.notify();
            }
            None => self.move_cursor(d, cx),
        }
    }

    fn move_cursor(&mut self, d: i32, cx: &mut Context<Self>) {
        let n = self.listed(cx).len();
        if n == 0 {
            return;
        }
        self.cursor = (self.cursor as i32 + d).clamp(0, n as i32 - 1) as usize;
        let offset = -f32::from(self.scroll.offset().y);
        let o = match theme(cx).design {
            Design::Classic => {
                let entries = self.classic_entries(cx);
                classic::scroll_to(&self.classic_rows(&entries), self.cursor, offset)
            }
            Design::Lumen => {
                let entries = self.entries(cx);
                let groups = model::groups(&model::filter(&entries, &self.query, self.app_id()));
                let (tops, total) = model::layout(&groups);
                model::scroll_to_row(&groups, &tops, total, self.cursor, offset, geom::LIST_H)
            }
        };
        self.scroll.set_offset(point(px(0.), px(-o)));
        self.want_thumbs(cx);
        cx.notify();
    }

    pub(crate) fn set_cursor(&mut self, row: usize, cx: &mut Context<Self>) {
        if self.cursor != row {
            self.cursor = row;
            self.want_thumbs(cx);
            cx.notify();
        }
    }

    /// A click in the list that does not close it moved the keyboard focus off the field
    /// (GPUI focuses the nearest focusable ancestor on mouse down): give it back.
    pub(crate) fn refocus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == Mode::List {
            let h = self.input.read(cx).focus_handle(cx);
            h.focus(window, cx);
        }
    }

    pub(crate) fn toggle_tick(&mut self, id: u64, cx: &mut Context<Self>) {
        if !self.ticked.remove(&id) {
            self.ticked.insert(id);
        }
        self.confirm = false;
        cx.notify();
    }

    /// The windows the list shows now (what the filter leaves).
    fn listed(&self, cx: &App) -> Vec<u64> {
        match theme(cx).design {
            Design::Classic => self.classic_rows(&self.classic_entries(cx)).iter().map(|e| e.id).collect(),
            Design::Lumen => model::filter(&self.entries(cx), &self.query, self.app_id()).iter().map(|e| e.id).collect(),
        }
    }

    pub(crate) fn tick_all(&mut self, cx: &mut Context<Self>) {
        self.ticked.extend(self.listed(cx));
        self.confirm = false;
        cx.notify();
    }

    /// The footer's "Close all N" / "Close N": the ticked windows, else all that are listed.
    pub(crate) fn close_listed(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<u64> = if self.ticked.is_empty() { self.listed(cx) } else { self.ticked.iter().copied().collect() };
        if ids.len() > geom::CONFIRM_OVER && !self.confirm {
            self.confirm = true;
        } else {
            for id in ids {
                self.ctx.shell.niri_action(Action::CloseWindow { id: Some(id) }, cx);
            }
            self.ticked.clear();
            self.confirm = false;
        }
        cx.notify();
    }

    // ── a row's menu ──────────────────────────────────────────────────────────

    /// Right click on row `row`.
    fn open_row_menu(&mut self, row: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.set_cursor(row, cx);
        let here = self.cursor_id(cx).is_some_and(|id| self.entries(cx).iter().any(|e| e.id == id && e.here));
        let acts = [RowAct::Go, RowAct::MoveHere, RowAct::Tick, RowAct::TickAll, RowAct::Close];
        let acts = acts.into_iter().filter(|a| *a != RowAct::MoveHere || !here).collect();
        self.row_menu = Some(RowMenu { at, on: 0, acts });
        self.under = None;
        cx.notify();
    }

    pub(crate) fn act(&mut self, act: RowAct, cx: &mut Context<Self>) {
        self.row_menu = None;
        cx.notify();
        let Some(id) = self.cursor_id(cx) else { return };
        match act {
            RowAct::Go => self.go(id, cx),
            RowAct::MoveHere => self.move_here(id, cx),
            RowAct::Tick => self.toggle_tick(id, cx),
            RowAct::TickAll => self.tick_all(cx),
            RowAct::Close => self.close_window(id, cx),
        }
    }

    // ── pictures ──────────────────────────────────────────────────────────────

    /// Queue pictures of what is on screen: every card; of the list the old one's cursor row (it
    /// stands in a pane beside it), Lumen's has none.
    fn want_thumbs(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let ids: Vec<u64> = match (self.mode, theme(cx).design) {
            (Mode::Cards, _) => self.shown(cx),
            (Mode::List, Design::Classic) => self.cursor_id(cx).into_iter().collect(),
            (Mode::List, Design::Lumen) => return,
        };
        self.thumbs.want(ids, Instant::now());
        self.pump(cx);
    }

    /// Take the next queued picture (one at a time).
    fn pump(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.thumbs.start_next() else { return };
        let (path, action) = thumbs::request(id);
        let handle = self.ctx.niri_handle.clone();
        let s = self.scale.max(1.0);
        let (w, h) = match theme(cx).design {
            Design::Classic => classic::PICTURE,
            Design::Lumen => (geom::VIEW_W - 2.0, geom::VIEW_H - 2.0),
        };
        let max = ((w * s).round() as u32, (h * s).round() as u32);
        cx.spawn(async move |this, cx| {
            let ok = handle.action(action).await.is_ok();
            let image: Option<Arc<RenderImage>> =
                if ok { cx.background_executor().spawn(async move { thumbs::load(&path, max) }).await } else { None };
            this.update(cx, |this, cx| {
                if let Some(old) = this.thumbs.finish(id, image, Instant::now()) {
                    cx.drop_image(old, None);
                }
                cx.notify();
                if this.open {
                    this.pump(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Retake the pictures every `thumbs::REFRESH` while this opening lasts.
    fn refresh_loop(&mut self, cx: &mut Context<Self>) {
        let seq = self.open_seq;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(thumbs::REFRESH).await;
                let go = this
                    .update(cx, |this, cx| {
                        let live = this.open && this.open_seq == seq;
                        if live {
                            this.want_thumbs(cx);
                        }
                        live
                    })
                    .unwrap_or(false);
                if !go {
                    break;
                }
            }
        })
        .detach();
    }

    fn niri_changed(&mut self, cx: &mut Context<Self>) {
        let niri = self.ctx.niri.read(cx);
        let alive: HashSet<u64> = niri.windows.keys().copied().collect();
        for img in self.thumbs.retain(|id| alive.contains(&id)) {
            cx.drop_image(img, None);
        }
        self.ticked.retain(|id| alive.contains(id));
        if let Some(gone) = self.pick.filter(|id| !alive.contains(id)) {
            let order: Vec<u64> = self.order.iter().map(|o| o.0).collect();
            // (the old cards went back to the window in focus)
            self.pick = match theme(cx).design {
                Design::Classic => None,
                Design::Lumen => model::neighbour(&order, gone, |id| alive.contains(&id)),
            };
        }
        match self.mode {
            Mode::Cards => self.want_thumbs(cx),
            Mode::List => self.update_placeholder(cx),
        }
        cx.notify();
    }

    /// The search field names the number of windows there are now (the old one what it matches).
    fn update_placeholder(&mut self, cx: &mut Context<Self>) {
        let text = match theme(cx).design {
            Design::Classic => "type to filter · title or app id".to_string(),
            Design::Lumen => placeholder(self.entries(cx).len()),
        };
        if text != self.placeholder {
            self.placeholder = text.clone();
            self.input.update(cx, |i, cx| i.set_placeholder(text, cx));
        }
    }
}

impl Panel for DockWindowsPanel {
    const ID: PanelId = PanelId("dock-windows");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle::PLAIN);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("Find a window", cx));
        cx.subscribe(&input, |this, _, ev: &TextInputEvent, cx| this.on_input(ev, cx)).detach();
        cx.observe(&ctx.niri, |this, _, cx| {
            if this.target.is_some() {
                this.niri_changed(cx);
            }
        })
        .detach();
        // ctrl+w closes the cursor row; the field's own ctrl+w (delete a word) gives way
        // (same depth as `TextInput`'s binding, bound later: this one wins).
        let field = Some("DockWindows > TextInput");
        cx.bind_keys([
            KeyBinding::new("ctrl-w", CloseRow, field),
            KeyBinding::new("shift-enter", MoveRowHere, field),
            KeyBinding::new("ctrl-shift-a", TickAll, field),
            KeyBinding::new("ctrl-shift-w", CloseListed, field),
        ]);
        Self {
            ctx,
            target: None,
            open: false,
            open_seq: 0,
            mode: Mode::Cards,
            order: Vec::new(),
            since_midnight: Duration::ZERO,
            pick: None,
            under: None,
            input,
            placeholder: String::new(),
            query: String::new(),
            cursor: 0,
            ticked: HashSet::new(),
            row_menu: None,
            confirm: false,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            pointer: None,
            inside: true,
            leave_seq: 0,
            card: Default::default(),
            scroll_acc: 0.0,
            thumbs: Default::default(),
            scale: 1.0,
        }
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.target = cx.try_global::<Pending>().and_then(|p| p.0.clone());
        cx.set_global(Pending(None));
        self.open = true;
        self.open_seq += 1;
        self.scale = window.scale_factor();
        self.order = match &self.target {
            Some(t) => model::snapshot(self.ctx.niri.read(cx), &t.item.app_id),
            None => Vec::new(),
        };
        if let Ok(ages) = std::env::var("ASHD_DOCK_AGES") {
            self.order = model::with_ages(std::mem::take(&mut self.order), &ages);
        }
        self.since_midnight = Duration::from_secs(chrono::Local::now().num_seconds_from_midnight().into());
        let n = self.order.len();
        self.mode = mode_for(n);
        let first = self.first_row(cx);
        // (the old cards start on the window in focus: nothing is picked)
        self.pick = match theme(cx).design {
            Design::Classic => None,
            Design::Lumen => self.entries(cx).get(first).map(|e| e.id),
        };
        self.under = None;
        self.row_menu = None;
        self.query.clear();
        self.input.update(cx, |i, cx| i.clear(cx));
        self.update_placeholder(cx);
        self.cursor = first;
        self.ticked.clear();
        self.confirm = false;
        self.scroll.set_offset(point(px(0.), px(0.)));
        // opened from a hover: the pointer is on the button
        self.pointer = None;
        self.inside = true;
        self.leave_seq += 1;
        self.card.set(None);
        let focus = match self.mode {
            Mode::List => self.input.read(cx).focus_handle(cx),
            Mode::Cards => self.focus.clone(),
        };
        focus.focus(window, cx);
        cx.background_spawn(async { thumbs::prepare() }).detach();
        self.want_thumbs(cx);
        self.refresh_loop(cx);
        cx.notify();
    }

    fn on_close(&mut self, cx: &mut Context<Self>) {
        // Closed with the pointer (still) on the button: no reopening until it leaves.
        let on_icon = self.pointer.is_none_or(|p| self.on_icon(p));
        if let Some(t) = self.target.take().filter(|_| on_icon) {
            suppress(t.item.key, cx);
        }
        self.open = false;
        self.thumbs.cancel();
        self.ticked.clear();
        self.query.clear();
        self.input.update(cx, |i, cx| i.clear(cx));
        cx.notify();
    }
}

// ── view ──────────────────────────────────────────────────────────────────────

const FADE: Timing = Timing::new(motion::lumen::HOVER, motion::EASE_MOVE);

/// The plate of the chosen card.
fn plate(on: bool, cx: &App) -> impl IntoElement + use<> {
    let line = theme(cx).line;
    follow("plate", if on { 1. } else { 0. }, FADE, move |p| {
        div().absolute().top_0().left_0().size_full().rounded(px(radius::row())).bg(alpha(line, p))
    })
    .fade()
}

impl DockWindowsPanel {
    /// The age of a card or row, or a × while the pointer is on it.
    fn age_or_close(&self, e: &Entry, cx: &mut Context<Self>) -> gpui::Div {
        let id = e.id;
        if self.under != Some(id) {
            return kit::meta(e.age_text(), cx).flex_none().whitespace_nowrap();
        }
        // The 28 px button does not make the 18 px line any higher. (The press stops here: the
        // card or row under it is not clicked.)
        div()
            .flex_none()
            .my(px((metrics::text::SMALL.1 - metrics::control::CLOSE) / 2.))
            .mr(px(-5.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(kit::close_button(("dock-window-close", id)).focusable(false).on_click(cx.listener(
                move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.refocus(window, cx);
                    this.close_window(id, cx);
                },
            )))
    }

    fn pointer_on(&mut self, id: u64, over: bool, cx: &mut Context<Self>) {
        let under = if over { Some(id) } else { self.under.filter(|u| *u != id) };
        if under != self.under {
            self.under = under;
            cx.notify();
        }
    }

    fn cards(&self, entries: &[Entry], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = theme(cx).clone();
        let mark = self.target.as_ref().map_or(Mark::Glyph(Icon::Window), |t| Mark::of(&t.item));
        let chosen = self.highlighted(entries);
        let mut cards = Vec::with_capacity(entries.len());
        for e in entries {
            let id = e.id;
            let on = chosen == Some(id);
            let picture = match self.thumbs.image(id) {
                Some(i) => img(i).size_full().object_fit(ObjectFit::Contain).into_any_element(),
                None => mark.clone().draw(geom::VIEW_MARK, t.fg_muted, 1.0),
            };
            let light = t.light();
            let view = div()
                .id("view")
                .relative()
                .mt(px(geom::VIEW_TOP))
                .w(px(geom::VIEW_W))
                .h(px(geom::VIEW_H))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .bg(t.bg)
                .border_1()
                .border_color(t.line_2)
                .child(picture)
                .child(
                    follow("top-light", if on { 1. } else { 0. }, FADE, move |p| {
                        div().absolute().top_0().left_0().right_0().h(px(1.)).bg(alpha(light, p))
                    })
                    .fade(),
                );
            let title = div()
                .relative()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(kit::clip(kit::small(e.title.clone(), cx).text_color(t.strong)).flex_1())
                .child(self.age_or_close(e, cx));
            cards.push(
                div()
                    .id(("dock-card", id))
                    .relative()
                    .flex_none()
                    .w(px(geom::CARD_W))
                    .p(px(geom::CARD_PAD))
                    .cursor_pointer()
                    .child(plate(on, cx))
                    .child(title)
                    .child(view)
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        if *over && this.pick != Some(id) {
                            this.pick = Some(id);
                            cx.notify();
                        }
                        this.pointer_on(id, *over, cx);
                    }))
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                        if ev.standard_click() {
                            this.go(id, cx);
                        }
                    }))
                    .into_any_element(),
            );
        }
        cards
    }

    /// Search row, scrolling rows, footer.
    fn list(&self, entries: &[Entry], cx: &mut Context<Self>) -> [AnyElement; 3] {
        let t = theme(cx).clone();
        let rows = model::filter(entries, &self.query, self.app_id());
        let cursor = self.cursor.min(rows.len().saturating_sub(1));
        let groups = model::groups(&rows);
        let (tops, _) = model::layout(&groups);
        let q = self.query.trim().to_string();

        let search = div()
            .h(px(geom::SEARCH_H))
            .px(px(geom::SIDE))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(t.line)
            .child(icon(Icon::Search, 18.).text_color(t.fg))
            .child(div().flex_1().min_w_0().text_color(t.strong).child(self.input.clone()));

        let caption = |age: model::Age, cx: &App| {
            div().h(px(geom::GROUP_H)).flex_none().pt(px(11.)).px(px(geom::ROW_PAD_X)).child(kit::label(age.label(), cx))
        };
        let mut children: Vec<AnyElement> = Vec::new();
        for g in &groups {
            children.push(caption(g.age, cx).into_any_element());
            for (k, e) in rows.iter().enumerate().take(g.rows.end).skip(g.rows.start) {
                children.push(self.row(e, k, k == cursor, &q, cx));
            }
        }
        let offset = -f32::from(self.scroll.offset().y);
        let sticky = model::sticky(&tops, offset).and_then(|(g, push)| {
            // (as wide as the rows, on the popup's own fill: rows go under it)
            groups.get(g).map(|g| {
                div().absolute().top(px(push)).left_0().right_0().px(px(geom::LIST_PAD)).bg(t.surface).child(caption(g.age, cx))
            })
        });
        let empty = rows.is_empty().then(|| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .px(px(geom::SIDE))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(kit::clip(kit::body(format!("Nothing matches “{q}”"), cx).text_color(t.strong)).max_w_full())
                .child(kit::meta("Esc clears the filter", cx))
        });
        let list = div()
            .relative()
            .h(px(geom::LIST_H))
            .flex_none()
            .overflow_hidden()
            .child(
                div()
                    .id("dock-windows-list")
                    .size_full()
                    .p(px(geom::LIST_PAD))
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .on_scroll(cx.listener(|_, _: &ScrollEvent, _, cx| cx.notify()))
                    .children(children),
            )
            .children(sticky)
            .children(empty);

        let known = self.target.as_ref().is_some_and(|t| t.item.app.is_some());
        let foot = div()
            .h(px(geom::FOOT_H))
            .px(px(geom::SIDE))
            .flex()
            .flex_none()
            .items_center()
            .border_t_1()
            .border_color(t.line)
            .when(known, |d| {
                d.child(kit::link("dock-windows-new", "New window").focusable(false).on_click(cx.listener(
                    |this, _: &ClickEvent, _, cx| this.new_window(cx),
                )))
            })
            .children(close_label(self.ticked.len(), rows.len(), self.confirm).map(|label| {
                kit::link("dock-windows-close-all", label).focusable(false).ml_auto().on_click(cx.listener(
                    |this, _: &ClickEvent, window, cx| {
                        this.refocus(window, cx);
                        this.close_listed(cx);
                    },
                ))
            }));
        [search.into_any_element(), list.into_any_element(), foot.into_any_element()]
    }

    fn row(&self, e: &Entry, k: usize, on: bool, q: &str, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let id = e.id;
        let hit = model::find_ci(&e.title, q);
        let title = kit::matched(e.title.clone(), hit.as_slice(), cx);
        let mut item = kit::item(("dock-row", id), on).min_h(px(geom::ROW_H)).py(px(4.)).px(px(geom::ROW_PAD_X));
        if self.ticked.contains(&id) {
            item = item.lead(icon(Icon::Check, 14.).text_color(t.light()));
        }
        let item = item
            .child(kit::clip(div()).flex_1().child(title))
            .child(self.age_or_close(e, cx))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if *over {
                    this.set_cursor(k, cx);
                }
                this.pointer_on(id, *over, cx);
            }))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.standard_click() {
                    this.go(id, cx);
                }
            }));
        div()
            .flex_none()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.refocus(window, cx);
                    this.open_row_menu(k, ev.position, cx);
                }),
            )
            .child(item)
            .into_any_element()
    }

    /// The menu of the row under the cursor, over everything else on the surface.
    fn row_menu(&self, m: &RowMenu, output: (f32, f32), cx: &mut Context<Self>) -> gpui::Div {
        let ticked = self.cursor_id(cx).is_some_and(|id| self.ticked.contains(&id));
        let typed = !self.query.is_empty();
        let mut rows = Vec::with_capacity(m.acts.len());
        for (i, act) in m.acts.iter().copied().enumerate() {
            let (glyph, label, key) = match act {
                RowAct::Go => (Icon::ArrowRight, "Go", "Enter"),
                RowAct::MoveHere => (Icon::Download, "Move here", "Shift+Enter"),
                RowAct::Tick => {
                    (Icon::Check, if ticked { "Deselect" } else { "Select" }, if typed { "Ctrl+Space" } else { "Space" })
                }
                RowAct::TickAll => (Icon::List, "Select all", "Ctrl+Shift+A"),
                RowAct::Close => (Icon::Close, "Close window", "Ctrl+W"),
            };
            rows.push(
                menu::row(i, m.on == i, glyph, label, Some(key))
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        if let Some(m) = this.row_menu.as_mut().filter(|m| *over && m.on != i) {
                            m.on = i;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                        if ev.standard_click() {
                            this.refocus(window, cx);
                            this.act(act, cx);
                        }
                    })),
            );
        }
        let size = (metrics::MENU_W, menu::height(rows.len()));
        let (left, top) = menu_origin((f32::from(m.at.x), f32::from(m.at.y)), size, output);
        let dismiss = cx.listener(|this, _: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            this.refocus(window, cx);
            this.row_menu = None;
            cx.notify();
        });
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_any_mouse_down(dismiss)
            .child(
                kit::menu(cx)
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    // a press inside is not one beside it
                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                    .children(rows),
            )
    }
}

impl Render for DockWindowsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl DockWindowsPanel {
    pub(crate) fn render_lumen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = div().size_full().relative();
        let Some(target) = self.target.clone() else { return root };
        self.scale = window.scale_factor();
        let entries = self.entries(cx);
        if entries.is_empty() {
            // every window closed: nothing left to pick from
            if self.open {
                self.close(cx);
            }
            return root;
        }

        let output = self.ctx.shell.modal_display(cx).map_or((1920., 1080.), |d| {
            let s = d.size();
            (f32::from(s.width), f32::from(s.height))
        });
        let width = match self.mode {
            Mode::Cards => cards_width(entries.len()),
            Mode::List => popup::DOCK_LIST_W,
        };
        let place = self.ctx.shell.popup_place(target.icon.map_or(Spot::Middle, Spot::Over), width, cx);
        let bounds = self.card.clone();
        let measure = canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {}).absolute().top_0().left_0().size_full();
        let card = place.put(kit::popup(cx).lit(self.row_menu.is_none()));
        let card = match self.mode {
            Mode::Cards => card.flex_row().gap(px(geom::CARD_GAP)).p(px(geom::CARD_GAP)).children(self.cards(&entries, cx)),
            Mode::List => card.children(self.list(&entries, cx)),
        }
        .child(measure);
        let row_menu = self.row_menu.clone().map(|m| self.row_menu(&m, output, cx));

        // The stand-in over the dock button (the bar is under this surface).
        let stand_in = target.icon.map(|b| {
            div()
                .id("dock-windows-button")
                .absolute()
                .left(b.origin.x)
                .top(b.origin.y)
                .w(b.size.width)
                .h(b.size.height)
                .occlude()
                .cursor_pointer()
                .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                    if ev.standard_click() {
                        this.cycle(1, cx);
                    }
                }))
                .on_aux_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                    if ev.is_middle_click() {
                        this.new_window(cx);
                    } else if ev.is_right_click()
                        && let Some(t) = this.target.clone()
                    {
                        menu::begin(menu::MenuTarget::new(&t.item, t.display), t.icon, &this.ctx.shell, cx);
                    }
                }))
                .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                    let steps = scroll_steps(ev, &mut this.scroll_acc);
                    if steps != 0 {
                        this.cycle(steps, cx);
                    }
                }))
        });

        // Every pointer move on the surface (also over the occluding card).
        let this = cx.entity().downgrade();
        let tracker = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let this = this.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        this.update(cx, |this, cx| this.pointer_moved(ev.position, cx)).ok();
                    }
                });
            },
        )
        .absolute()
        .size_0();

        // Cards take the keys on the root; the list's field has them (a click elsewhere in
        // the list gives them back to it, see `refocus`).
        root.when(self.mode == Mode::Cards, |d| d.track_focus(&self.focus))
            .key_context("DockWindows")
            .on_key_down(cx.listener(Self::on_key_down))
            .on_action(cx.listener(|this, _: &CloseRow, _, cx| {
                this.act(RowAct::Close, cx);
            }))
            .on_action(cx.listener(|this, _: &MoveRowHere, _, cx| this.act(RowAct::MoveHere, cx)))
            .on_action(cx.listener(|this, _: &TickAll, _, cx| this.act(RowAct::TickAll, cx)))
            .on_action(cx.listener(|this, _: &CloseListed, _, cx| this.close_listed(cx)))
            .child(card)
            .children(stand_in)
            .children(row_menu)
            .child(tracker)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_windows_are_cards_six_are_the_list() {
        assert_eq!(mode_for(2), Mode::Cards);
        assert_eq!(mode_for(5), Mode::Cards);
        assert_eq!(mode_for(6), Mode::List);
        assert_eq!(mode_for(42), Mode::List);
    }

    /// DockStates.dc.html: `hint-size="810px,172px"` for four cards.
    #[test]
    fn the_cards_popup_grows_with_its_cards() {
        assert_eq!(cards_width(4), 810.0);
        assert_eq!(cards_width(2), 410.0);
        assert_eq!(cards_width(5), 1010.0);
        // the title line and the picture inside a card
        assert_eq!(geom::CARD_W, geom::VIEW_W + 2.0 * geom::CARD_PAD);
        // `hint-size="340px,426px"` for the list
        assert_eq!(geom::SEARCH_H + geom::LIST_H + geom::FOOT_H + 2.0, 426.0);
    }

    #[test]
    fn the_footer_closes_what_is_listed_or_ticked_and_asks_in_words() {
        assert_eq!(close_label(0, 42, false).as_deref(), Some("Close all 42"));
        assert_eq!(close_label(0, 42, true).as_deref(), Some("Close 42 windows?"));
        assert_eq!(close_label(3, 42, false).as_deref(), Some("Close 3"));
        assert_eq!(close_label(12, 42, true).as_deref(), Some("Close 12 windows?"));
        assert_eq!(close_label(0, 0, false), None);
    }

    #[test]
    fn the_search_field_names_the_number_of_windows() {
        assert_eq!(placeholder(42), "Find among 42 windows");
        // closed down to one while it is open (the popup stays a list)
        assert_eq!(placeholder(1), "Find among 1 window");
    }

    #[test]
    fn a_rows_menu_stays_on_the_output() {
        let full = (1920., 1080.);
        assert_eq!(menu_origin((900., 600.), (240., 214.), full), (900., 600.));
        // no room below or to the right: the other side of the pointer
        assert_eq!(menu_origin((900., 980.), (240., 214.), full), (900., 766.));
        assert_eq!(menu_origin((1800., 600.), (240., 214.), full), (1560., 600.));
        assert_eq!(menu_origin((100., 100.), (240., 214.), (200., 200.)), (12., 12.));
    }
}
