//! The window preview of a dock button ("Dock — several windows of one app", "Dock — 40+
//! windows or tabs"): hovering a button of an app with two or more windows for 300 ms opens
//! it above the button (the overlay host's popup motion).
//!
//! - **Up to five windows: cards.** One 176 × 110 card per window with its picture
//!   ([`crate::thumbs`]; the app's mark on the card's surface until it arrives), the
//!   workspace chip (accent = this desk), the title and a close button; a header ("kitty ·
//!   4 windows · 2 here", "New window") and the key hints (←→ pick, ↵ focus, w close, scroll
//!   cycles on the icon). Click a card: focus that window (niri switches workspace; on a
//!   canvas the view flies to it).
//! - **Six or more: a searchable list** with a preview pane. The search field has the
//!   keyboard as soon as it opens; the filter matches the title (and the app id),
//!   case-insensitively, with the match in accent. Rows are grouped by desk, this one first,
//!   with sticky group headers; the list is a fixed 380 px and the panel never changes size.
//!   ↑↓ / hover move the cursor, ↵ / click go there, "Move here" pulls the window to this
//!   desk, space ticks a row, "Select all matching", then "Close N" (err); closing more than
//!   ten asks once. Browser tabs are not listed (no browser bridge): windows only.
//!
//! The popup is a `Modal` of the shell's overlay host (like the dock menu): it needs the
//! keyboard. The modal surface covers the bar, so the panel draws a transparent stand-in over
//! the dock button that keeps the button's click (cycle), middle click (new window), wheel
//! (cycle) and right click (the dock menu). The pointer may travel from the button into the
//! popup; leaving both closes it after 200 ms. When it closes with the pointer on the button
//! (Escape, a key), the button does not reopen it until the pointer has left it. A list with
//! something typed or ticked stays open when the pointer wanders off (Escape, a click outside
//! or "Go" close it).

use std::{cell::Cell, collections::HashSet, rc::Rc, sync::Arc, time::Instant};

use ashd_niri::niri_ipc::{Action, WorkspaceReferenceArg};
use ashd_shell_core::{ModalAnchor, ModalStyle, Panel, PanelContext, PanelId, Placement, ShellHandle};
use ashd_tokens::LayoutVariant;
use ashd_ui::{
    ButtonKind, CheckState, FieldState, Icon, TextInput, TextInputEvent, alpha, button_small, checkbox_box, field,
    fx::{hover_ring, hover_wash},
    icon, keycap, label, theme,
};
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, DisplayId, DispatchPhase, Entity, FocusHandle, Focusable as _,
    FontWeight, Global,
    HighlightStyle, InteractiveElement as _, IntoElement, KeyBinding, KeyDownEvent, MouseButton, MouseMoveEvent, ObjectFit,
    ParentElement as _, PathBuilder, Pixels, Point, Render, RenderImage, ScrollEvent, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, StyledText, Window, actions, canvas, div, img,
    point, prelude::*, px,
};

use crate::{
    DockItem, app_mark, cycle, geom,
    model::{self, Entry, Group},
    scroll_steps, thumbs, visible_windows_mru,
};

actions!(dock_windows, [CloseRow]);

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

/// The pointer left the button of `key`. A leave right after the close does not count: the
/// bar sees the pointer leave and come back while the leaving surface goes away.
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

/// Width of the cards popup for `n` cards (at least as wide as its key hints).
pub fn cards_width(n: usize) -> f32 {
    let n = n.max(1) as f32;
    let row = n * geom::CARD_W + (n - 1.0) * geom::CARD_GAP;
    row.max(geom::CARDS_MIN_INNER_W) + 2.0 * geom::CARDS_PAD + 2.0
}

pub struct DockWindowsPanel {
    ctx: PanelContext,
    target: Option<Target>,
    /// Between `on_open` and `on_close`.
    open: bool,
    open_seq: u64,
    mode: Mode,
    /// The app's windows, most recently used first, when the preview opened: the order of
    /// the cards and rows (a focus change while it is open moves nothing).
    order: Vec<u64>,
    /// Cards: the window picked with ←→.
    pick: Option<u64>,
    // list
    input: Entity<TextInput>,
    query: String,
    cursor: usize,
    ticked: HashSet<u64>,
    /// "Close N" for more than ten windows was pressed once.
    confirm: bool,
    scroll: ScrollHandle,
    focus: FocusHandle,
    // pointer
    /// Its last position on the surface (`None`: not moved since the preview opened, i.e.
    /// still on the button).
    pointer: Option<Point<Pixels>>,
    inside: bool,
    leave_seq: u64,
    card: Rc<Cell<Option<Bounds<Pixels>>>>,
    scroll_acc: f32,
    // pictures
    thumbs: thumbs::Thumbs,
    scale: f32,
}

impl DockWindowsPanel {
    fn entries(&self, cx: &App) -> Vec<Entry> {
        let Some(t) = &self.target else { return Vec::new() };
        let niri = self.ctx.niri.read(cx);
        let here = model::here_desk(niri, t.output.as_deref());
        model::entries(niri, &t.item.app_id, here, &self.order)
    }

    /// The desk "here" is (the workspace "Move here" moves to).
    fn here(&self, cx: &App) -> Option<u64> {
        let t = self.target.as_ref()?;
        model::here_desk(self.ctx.niri.read(cx), t.output.as_deref())
    }

    /// Close the preview, if it is still the open modal (never another one).
    fn close(&self, cx: &mut App) {
        if self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID) {
            self.ctx.shell.close_modal(cx);
        }
    }

    fn go(&mut self, id: u64, cx: &mut Context<Self>) {
        cycle::focus_window(&self.ctx.shell, self.ctx.niri.read(cx), id, cx);
        self.close(cx);
    }

    fn close_window(&mut self, id: u64, cx: &mut Context<Self>) {
        self.ctx.shell.niri_action(Action::CloseWindow { id: Some(id) }, cx);
        self.ticked.remove(&id);
        cx.notify();
    }

    fn move_here(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(here) = self.here(cx) else { return };
        let action = Action::MoveWindowToWorkspace {
            window_id: Some(id),
            reference: WorkspaceReferenceArg::Id(here),
            focus: false,
        };
        self.ctx.shell.niri_action(action, cx);
    }

    fn new_window(&mut self, cx: &mut Context<Self>) {
        if let Some(t) = &self.target {
            let what = t.item.app.as_ref().map(|a| a.id.clone()).unwrap_or_else(|| t.item.app_id.clone());
            self.ctx.shell.launch(&what, cx);
        }
        self.close(cx);
    }

    /// The dock button's click / wheel (the stand-in over it).
    fn cycle(&mut self, steps: i32, cx: &mut Context<Self>) {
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
        if self.on_icon(p) || self.card.get().is_some_and(|b| b.contains(&p)) {
            return true;
        }
        match (self.target.as_ref().and_then(|t| t.icon), self.card.get()) {
            (Some(icon), Some(card)) => {
                p.x >= icon.left() && p.x <= icon.right() && p.y >= card.bottom() - px(1.) && p.y <= icon.top() + px(1.)
            }
            _ => false,
        }
    }

    fn pointer_moved(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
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
    /// does not throw that away; Escape, a click outside or "Go" still close it.
    fn in_use(&self) -> bool {
        self.mode == Mode::List && (!self.query.is_empty() || !self.ticked.is_empty())
    }

    // ── keyboard ──────────────────────────────────────────────────────────────

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = k.modifiers;
        let plain = !(m.control || m.alt || m.platform || m.function || m.shift);
        match self.mode {
            Mode::Cards => {
                let entries = self.entries(cx);
                let ids: Vec<u64> = entries.iter().map(|e| e.id).collect();
                let current = self.highlighted(&entries).and_then(|id| ids.iter().position(|x| *x == id));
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
                // space ticks the cursor row while nothing is typed (else it is a space)
                if k.key == "space" && plain && self.query.is_empty() {
                    if let Some(id) = self.cursor_id(cx) {
                        if !self.ticked.remove(&id) {
                            self.ticked.insert(id);
                        }
                        self.confirm = false;
                        cx.notify();
                    }
                    cx.stop_propagation();
                }
            }
        }
    }

    /// Cards: the highlighted card (picked with ←→, else the app's focused window).
    fn highlighted(&self, entries: &[Entry]) -> Option<u64> {
        self.pick.filter(|p| entries.iter().any(|e| e.id == *p)).or_else(|| entries.iter().find(|e| e.focused).map(|e| e.id))
    }

    fn on_input(&mut self, ev: &TextInputEvent, cx: &mut Context<Self>) {
        match ev {
            TextInputEvent::Changed => {
                self.query = self.input.read(cx).text().to_string();
                self.cursor = 0;
                self.confirm = false;
                self.scroll.set_offset(point(px(0.), px(0.)));
                self.want_thumbs(cx);
                cx.notify();
            }
            TextInputEvent::Up => self.move_cursor(-1, cx),
            TextInputEvent::Down => self.move_cursor(1, cx),
            TextInputEvent::Submit => {
                if let Some(id) = self.cursor_id(cx) {
                    self.go(id, cx);
                }
            }
            TextInputEvent::Cancel => {
                if self.query.is_empty() {
                    self.close(cx);
                } else {
                    self.input.update(cx, |i, cx| i.clear(cx));
                    self.query.clear();
                    self.cursor = 0;
                    self.scroll.set_offset(point(px(0.), px(0.)));
                    self.want_thumbs(cx);
                    cx.notify();
                }
            }
            TextInputEvent::Tab | TextInputEvent::Blur => {}
        }
    }

    /// The window under the list cursor.
    fn cursor_id(&self, cx: &App) -> Option<u64> {
        let entries = self.entries(cx);
        let rows = model::filter(&entries, &self.query, self.app_id());
        rows.get(self.cursor.min(rows.len().saturating_sub(1))).map(|e| e.id)
    }

    fn app_id(&self) -> &str {
        self.target.as_ref().map_or("", |t| t.item.app_id.as_str())
    }

    fn move_cursor(&mut self, d: i32, cx: &mut Context<Self>) {
        let entries = self.entries(cx);
        let rows = model::filter(&entries, &self.query, self.app_id());
        if rows.is_empty() {
            return;
        }
        self.cursor = (self.cursor as i32 + d).clamp(0, rows.len() as i32 - 1) as usize;
        let groups = model::groups(&rows);
        let (tops, total) = model::layout(&groups);
        let offset = -f32::from(self.scroll.offset().y);
        let o = model::scroll_to_row(&groups, &tops, total, self.cursor, offset, geom::LIST_H - 2.0);
        self.scroll.set_offset(point(px(0.), px(-o)));
        self.want_thumbs(cx);
        cx.notify();
    }

    fn set_cursor(&mut self, row: usize, cx: &mut Context<Self>) {
        if self.cursor != row {
            self.cursor = row;
            self.want_thumbs(cx);
            cx.notify();
        }
    }

    /// A click in the list that does not close it moved the keyboard focus off the field
    /// (GPUI focuses the nearest focusable ancestor on mouse down): give it back.
    fn refocus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == Mode::List {
            let h = self.input.read(cx).focus_handle(cx);
            h.focus(window, cx);
        }
    }

    fn close_ticked(&mut self, cx: &mut Context<Self>) {
        let n = self.ticked.len();
        if n > geom::CONFIRM_OVER && !self.confirm {
            self.confirm = true;
            cx.notify();
            return;
        }
        for id in self.ticked.drain() {
            self.ctx.shell.niri_action(Action::CloseWindow { id: Some(id) }, cx);
        }
        self.confirm = false;
        cx.notify();
    }

    // ── pictures ──────────────────────────────────────────────────────────────

    /// Queue pictures of what is on screen: every card, or the list cursor's window.
    fn want_thumbs(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let ids: Vec<u64> = match self.mode {
            Mode::Cards => self.entries(cx).iter().map(|e| e.id).collect(),
            Mode::List => self.cursor_id(cx).into_iter().collect(),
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
        let max = (((geom::PANE_W - 2.0) * s).round() as u32, ((geom::PANE_H - 2.0) * s).round() as u32);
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
        if self.mode == Mode::Cards {
            self.want_thumbs(cx);
        }
        cx.notify();
    }
}

impl Panel for DockWindowsPanel {
    const ID: PanelId = PanelId("dock-windows");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle { scrim: false });

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("type to filter · title or app id", cx));
        cx.subscribe(&input, |this, _, ev: &TextInputEvent, cx| this.on_input(ev, cx)).detach();
        cx.observe(&ctx.niri, |this, _, cx| {
            if this.target.is_some() {
                this.niri_changed(cx);
            }
        })
        .detach();
        // ctrl+w closes the cursor row; the field's own ctrl+w (delete a word) gives way
        // (same depth as `TextInput`'s binding, bound later: this one wins).
        cx.bind_keys([KeyBinding::new("ctrl-w", CloseRow, Some("DockWindows > TextInput"))]);
        Self {
            ctx,
            target: None,
            open: false,
            open_seq: 0,
            mode: Mode::Cards,
            order: Vec::new(),
            pick: None,
            input,
            query: String::new(),
            cursor: 0,
            ticked: HashSet::new(),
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
        let (mru, n) = match &self.target {
            Some(t) => {
                let mru = visible_windows_mru(self.ctx.niri.read(cx), &t.item.app_id);
                let n = mru.len();
                (mru, n)
            }
            None => (Vec::new(), 0),
        };
        self.order = mru;
        self.mode = mode_for(n);
        self.pick = None;
        self.query.clear();
        self.input.update(cx, |i, cx| i.clear(cx));
        self.cursor = 0;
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
            cx.set_global(Suppressed(Some((t.item.key, Instant::now()))));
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

/// The workspace chip (`02`), accent when it is this desk.
fn chip(number: Option<usize>, here: bool, cx: &App) -> gpui::Div {
    let t = theme(cx);
    let c = if here { t.accent } else { t.fg_muted };
    div()
        .h(px(geom::CHIP_H))
        .px(px(4.))
        .flex()
        .flex_none()
        .items_center()
        .border_1()
        .border_color(if here { t.accent } else { t.line })
        .rounded(t.radius_control.min(px(2.)))
        .font_family(t.font_mono.clone())
        .text_size(px(geom::CHIP_TEXT))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c)
        .child(model::chip(number))
}

/// `[←][→] pick`.
fn hint(keys: &[&'static str], what: &'static str, cx: &App) -> gpui::Div {
    let t = theme(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .children(keys.iter().map(|k| keycap(*k, cx)))
        .child(div().text_size(px(geom::HINT_TEXT)).text_color(t.fg_muted).child(what))
}

/// A window's picture in a `w`×`h` box, or the app's mark on the surface.
fn picture(image: Option<Arc<RenderImage>>, mark: AnyElement, w: f32, h: f32) -> AnyElement {
    match image {
        Some(i) => img(i).w(px(w)).h(px(h)).object_fit(ObjectFit::Contain).into_any_element(),
        None => mark,
    }
}

impl DockWindowsPanel {
    fn header(&self, entries: &[Entry], cx: &mut Context<Self>) -> gpui::Div {
        let t = theme(cx).clone();
        let item = self.target.as_ref().map(|t| t.item.clone());
        let name = item.as_ref().map_or_else(String::new, crate::item_name);
        let new_window = div()
            .id("dock-windows-new")
            .relative()
            .h(px(geom::SMALL_BUTTON_H))
            .px(px(12.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .rounded(t.radius_control)
            .cursor_pointer()
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.fg)
            .child(hover_wash(t.surface_2, None, t.radius_control))
            .child(icon(Icon::Plus, 14.).text_color(t.fg))
            .child("New window")
            .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                if ev.standard_click() {
                    this.new_window(cx);
                }
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(if self.mode == Mode::List { 12. } else { 10. }))
            .when(self.mode == Mode::List, |d| {
                d.children(item.as_ref().map(|i| app_mark(i, true, geom::LIST_MARK, cx)))
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(t.font_sans.clone())
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.fg)
                    .child(name),
            )
            .child(label(model::count_label(entries), cx))
            .child(div().flex_1())
            .child(new_window)
    }

    fn cards(&self, entries: &[Entry], cx: &mut Context<Self>) -> gpui::Div {
        let t = theme(cx).clone();
        let item = self.target.as_ref().map(|t| t.item.clone());
        let selected = self.highlighted(entries);
        let cards = entries.iter().map(|e| {
            let id = e.id;
            let sel = selected == Some(id);
            let mark = match &item {
                Some(i) => app_mark(i, true, geom::CARD_MARK, cx),
                None => icon(Icon::Window, geom::CARD_MARK).text_color(t.fg_muted).into_any_element(),
            };
            let thumb = div()
                .id(("dock-card", id))
                .relative()
                .w(px(geom::CARD_W))
                .h(px(geom::CARD_H))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .bg(t.surface_2)
                .border_1()
                .border_color(if sel { t.accent } else { t.line })
                .rounded(t.radius_control)
                .cursor_pointer()
                .when(sel, |d| d.shadow(ring(t.accent)))
                .when(!sel, |d| d.child(hover_ring(alpha(t.accent, 0.55), px(1.), t.radius_control)))
                .child(picture(self.thumbs.image(id), mark, geom::CARD_W - 2.0, geom::CARD_H - 2.0))
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    if ev.standard_click() {
                        this.go(id, cx);
                    }
                }));
            let close = div()
                .id(("dock-card-close", id))
                .relative()
                .size(px(geom::CLOSE_BOX))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(t.radius_control)
                .cursor_pointer()
                .child(hover_wash(t.surface_2, None, t.radius_control))
                .child(icon(Icon::Close, geom::CLOSE_ICON).text_color(t.fg_muted))
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    if ev.standard_click() {
                        this.close_window(id, cx);
                    }
                }));
            div()
                .w(px(geom::CARD_W))
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(6.))
                .child(thumb)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .min_w_0()
                        .child(chip(e.number, e.here, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_family(t.font_mono.clone())
                                .text_size(px(11.5))
                                .text_color(if sel { t.fg } else { t.fg_muted })
                                .child(e.title.clone()),
                        )
                        .child(close),
                )
        });
        let cards: Vec<_> = cards.collect();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(geom::CARDS_PAD))
            .child(self.header(entries, cx).pb(px(10.)).border_b_1().border_color(t.line))
            .child(div().flex().gap(px(geom::CARD_GAP)).children(cards))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(16.))
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(t.line)
                    .child(hint(&["←", "→"], "pick", cx))
                    .child(hint(&["↵"], "focus", cx))
                    .child(hint(&["w"], "close", cx))
                    .child(hint(&["scroll"], "cycle on the icon", cx)),
            )
    }

    fn list(&self, entries: &[Entry], cx: &mut Context<Self>) -> gpui::Div {
        let t = theme(cx).clone();
        let item = self.target.as_ref().map(|t| t.item.clone());
        let rows = model::filter(entries, &self.query, self.app_id());
        let cursor = self.cursor.min(rows.len().saturating_sub(1));
        let groups = model::groups(&rows);
        let (tops, _) = model::layout(&groups);
        let q = self.query.trim().to_string();

        let field = field(FieldState::Focus, cx)
            .bg(t.bg)
            .child(icon(Icon::Search, 14.).text_color(t.fg_muted))
            .child(div().flex_1().min_w_0().text_size(px(12.5)).child(self.input.clone()))
            .child(
                div()
                    .flex_none()
                    .font_family(t.font_mono.clone())
                    .text_size(px(11.))
                    .text_color(t.fg_muted)
                    .child(model::shown_label(rows.len(), entries.len(), &q)),
            );

        let group_header = |g: &Group, cx: &App| {
            div()
                .h(px(geom::GROUP_H))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .bg(t.surface)
                .child(chip(g.number, g.here, cx))
                .child(label(g.label(), cx))
                .child(div().flex_1().h(px(1.)).bg(t.line))
        };
        let mut children: Vec<AnyElement> = Vec::new();
        for g in &groups {
            children.push(group_header(g, cx).into_any_element());
            for (k, e) in rows.iter().enumerate().take(g.rows.end).skip(g.rows.start) {
                children.push(self.row(e, k, k == cursor, &q, cx));
            }
        }
        let offset = -f32::from(self.scroll.offset().y);
        let sticky = model::sticky(&tops, offset).and_then(|(g, push)| {
            groups.get(g).map(|g| div().absolute().top(px(push)).left_0().right_0().child(group_header(g, cx)))
        });
        let empty = rows.is_empty().then(|| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .child(icon(Icon::Search, 20.).text_color(t.fg_muted))
                .child(
                    div()
                        .font_family(t.font_sans.clone())
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.fg)
                        .child(format!("Nothing matches “{q}”")),
                )
                .child(div().text_size(px(12.)).text_color(t.fg_muted).child("Esc clears the filter"))
        });
        let list = div().h(px(geom::LIST_H)).flex_none().border_1().border_color(t.line).rounded(t.radius_control).child(
            div()
                .relative()
                .size_full()
                .overflow_hidden()
                .child(
                    div()
                        .id("dock-windows-list")
                        .size_full()
                        .flex()
                        .flex_col()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .on_scroll(cx.listener(|_, _: &ScrollEvent, _, cx| cx.notify()))
                        .children(children),
                )
                .children(sticky)
                .children(empty),
        );

        // The slot under the list: selection bar, "select all matching", or nothing (the
        // panel keeps its size).
        let n_ticked = self.ticked.len();
        let bar = div().h(px(geom::BAR_SLOT_H)).flex_none().flex().items_center().gap(px(10.)).px(px(10.));
        let slot = if n_ticked > 0 {
            let what = if self.confirm { format!("close {n_ticked} windows?") } else { format!("{n_ticked} selected") };
            let close_label = if self.confirm { format!("Close {n_ticked} — sure") } else { format!("Close {n_ticked}") };
            bar.border_1()
                .border_color(t.accent)
                .rounded(t.radius_control)
                .child(
                    div()
                        .font_family(t.font_mono.clone())
                        .text_size(px(12.))
                        .text_color(if self.confirm { t.err } else { t.accent })
                        .child(what),
                )
                .child(div().flex_1())
                .child(button_small("dock-windows-clear", "Clear", ButtonKind::Ghost, cx).text_color(t.fg_muted).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.refocus(window, cx);
                        this.ticked.clear();
                        this.confirm = false;
                        cx.notify();
                    }),
                ))
                .child(
                    button_small("dock-windows-close-n", close_label, ButtonKind::Danger, cx)
                        .border_color(t.err)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.refocus(window, cx);
                            this.close_ticked(cx);
                        })),
                )
                .into_any_element()
        } else if !q.is_empty() && !rows.is_empty() {
            let ids: Vec<u64> = rows.iter().map(|e| e.id).collect();
            bar.border_1()
                .border_color(t.line)
                .rounded(t.radius_control)
                .child(label(format!("{} match", model::shown_label(rows.len(), entries.len(), &q)), cx))
                .child(div().flex_1())
                .child(button_small("dock-windows-select-all", "Select all matching", ButtonKind::Secondary, cx).on_click(
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.refocus(window, cx);
                        this.ticked.extend(ids.iter().copied());
                        this.confirm = false;
                        cx.notify();
                    }),
                ))
                .into_any_element()
        } else {
            bar.into_any_element()
        };

        let pane = self.pane(rows.get(cursor).copied(), item.as_ref(), cx);
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(geom::LIST_PAD))
            .child(self.header(entries, cx))
            .child(field)
            .child(
                div()
                    .flex()
                    .gap(px(14.))
                    .child(div().flex_1().min_w_0().flex().flex_col().gap(px(8.)).child(list).child(slot))
                    .child(pane),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(16.))
                    .child(hint(&["↑", "↓"], "move", cx))
                    .child(hint(&["↵"], "go", cx))
                    .child(hint(&["space"], "select", cx))
                    .child(hint(&["ctrl", "w"], "close", cx))
                    .child(hint(&["esc"], "clear", cx)),
            )
    }

    fn row(&self, e: &Entry, k: usize, on: bool, q: &str, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let id = e.id;
        let ticked = self.ticked.contains(&id);
        let mut title = StyledText::new(e.title.clone());
        if let Some(r) = (!q.is_empty()).then(|| model::find_ci(&e.title, q)).flatten() {
            title = title.with_highlights([(
                r,
                HighlightStyle { color: Some(t.accent), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() },
            )]);
        }
        let tick = div()
            .id(("dock-row-tick", id))
            .flex_none()
            .cursor_pointer()
            .child(checkbox_box(if ticked { CheckState::Checked } else { CheckState::Unchecked }, cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.refocus(window, cx);
                if !this.ticked.remove(&id) {
                    this.ticked.insert(id);
                }
                this.confirm = false;
                cx.notify();
            }));
        let close = div()
            .id(("dock-row-close", id))
            .relative()
            .size(px(geom::CLOSE_BOX))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(t.radius_control)
            .cursor_pointer()
            .child(hover_wash(t.surface, None, t.radius_control))
            .child(icon(Icon::Close, geom::CLOSE_ICON).text_color(t.fg_muted))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.refocus(window, cx);
                this.close_window(id, cx);
            }));
        div()
            .id(("dock-row", id))
            .h(px(geom::ROW_H))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .pl(px(8.))
            .pr(px(10.))
            .border_l_2()
            .border_color(if on { t.accent } else { gpui::transparent_black() })
            .when(on, |d| d.bg(t.surface_2))
            .cursor_pointer()
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.set_cursor(k, cx);
                }
            }))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.standard_click() {
                    this.go(id, cx);
                }
            }))
            .child(tick)
            .child(icon(Icon::Window, 14.).text_color(if on { t.accent } else { t.fg_muted }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(t.font_sans.clone())
                    .text_size(px(12.5))
                    .text_color(t.fg)
                    .child(title),
            )
            .child(close)
            .into_any_element()
    }

    /// The preview pane right of the list: the cursor row's picture, title, where, Go / Move here.
    fn pane(&self, e: Option<&Entry>, item: Option<&DockItem>, cx: &mut Context<Self>) -> gpui::Div {
        let t = theme(cx).clone();
        let mark = match item {
            Some(i) => app_mark(i, true, geom::PANE_MARK, cx),
            None => icon(Icon::Window, geom::PANE_MARK).text_color(t.fg_muted).into_any_element(),
        };
        let pic = div()
            .w(px(geom::PANE_W))
            .h(px(geom::PANE_H))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .bg(t.surface_2)
            .border_1()
            .border_color(t.accent)
            .rounded(t.radius_control)
            .child(picture(e.and_then(|e| self.thumbs.image(e.id)), mark, geom::PANE_W - 2.0, geom::PANE_H - 2.0));
        let col = div().w(px(geom::PANE_W)).flex_none().flex().flex_col().gap(px(8.)).child(pic);
        let Some(e) = e else { return col };
        let id = e.id;
        let where_ = if e.here {
            format!("workspace {} · here", model::chip(e.number))
        } else {
            format!("workspace {}", model::chip(e.number))
        };
        let here = e.here;
        col.child(
            div()
                .font_family(t.font_sans.clone())
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.fg)
                .line_clamp(2)
                .child(e.title.clone()),
        )
        .child(
            div()
                .truncate()
                .font_family(t.font_mono.clone())
                .text_size(px(10.5))
                .text_color(t.fg_muted)
                .child(self.app_id().to_string()),
        )
        .child(label(where_, cx).text_size(px(9.5)))
        .child(
            div()
                .flex()
                .gap(px(6.))
                .mt(px(4.))
                .child(button_small("dock-windows-go", "Go", ButtonKind::Primary, cx).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| this.go(id, cx),
                )))
                .when(!here, |d| {
                    d.child(button_small("dock-windows-move", "Move here", ButtonKind::Secondary, cx).on_click(
                        cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.refocus(window, cx);
                            this.move_here(id, cx);
                        }),
                    ))
                }),
        )
    }
}

/// The selected card's 1 px accent ring outside its border.
fn ring(color: gpui::Hsla) -> Vec<gpui::BoxShadow> {
    vec![gpui::BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.),
        inset: false,
    }]
}

impl Render for DockWindowsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().size_full().relative();
        let Some(target) = self.target.clone() else { return root };
        self.scale = window.scale_factor();
        let t = theme(cx).clone();
        let entries = self.entries(cx);
        if entries.is_empty() {
            // every window closed: nothing left to pick from
            if self.open {
                self.close(cx);
            }
            return root;
        }

        // Above the button like the other popups out of the bar (a little higher: the caret).
        let output = self.ctx.shell.modal_display(cx);
        let output_w: f32 = output.as_ref().map_or(1920.0, |d| d.size().width.into());
        let margin = if t.layout == LayoutVariant::Floating { f32::from(t.gap) } else { 0.0 };
        let bottom = f32::from(t.bar_h) + margin + geom::PREVIEW_GAP;
        let width = match self.mode {
            Mode::Cards => cards_width(entries.len()),
            Mode::List => geom::LIST_W,
        };
        let width = width.min(output_w - 2.0 * margin);
        let centre = target.icon.map_or(output_w / 2.0, |a| f32::from(a.origin.x + a.size.width / 2.0));
        let left = (centre - width / 2.0).clamp(margin, (output_w - width - margin).max(margin));
        let caret_x = centre.clamp(left + geom::CARET + 8.0, left + width - geom::CARET - 8.0);

        let body = match self.mode {
            Mode::Cards => self.cards(&entries, cx),
            Mode::List => self.list(&entries, cx),
        };
        let bounds = self.card.clone();
        let card = div()
            .id("dock-windows")
            .absolute()
            .left(px(left))
            .bottom(px(bottom))
            .w(px(width))
            .bg(t.surface)
            .border_1()
            .border_color(t.line)
            .rounded(t.radius_panel)
            .shadow(t.shadow_overlay())
            .occlude()
            .font_family(t.font_sans.clone())
            .text_color(t.fg)
            .child(body)
            .child(canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {}).absolute().top_0().left_0().size_full());

        // The caret under the card: the lower half of a 10 px diamond on the bottom border.
        let (surface, line) = (t.surface, t.line);
        let caret = canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let (x, y, h) = (b.origin.x + b.size.width / 2.0, b.origin.y + px(0.5), px(geom::CARET));
                let mut fill = PathBuilder::fill();
                fill.move_to(point(x - h, b.origin.y));
                fill.line_to(point(x + h, b.origin.y));
                fill.line_to(point(x, y + h));
                fill.close();
                if let Ok(p) = fill.build() {
                    window.paint_path(p, surface);
                }
                let mut edge = PathBuilder::stroke(px(1.));
                edge.move_to(point(x - h, y));
                edge.line_to(point(x, y + h));
                edge.line_to(point(x + h, y));
                if let Ok(p) = edge.build() {
                    window.paint_path(p, line);
                }
            },
        )
        .absolute()
        .left(px(caret_x - geom::CARET - 1.0))
        .bottom(px(bottom - geom::CARET - 1.0))
        .w(px(2.0 * geom::CARET + 2.0))
        .h(px(geom::CARET + 2.0));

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
                        let windows = t.item.windows.iter().chain(&t.item.hidden).copied().collect();
                        let target =
                            crate::menu::MenuTarget { key: t.item.key, pinned: t.item.pinned, display: t.display, windows };
                        crate::menu::begin(target, t.icon, &this.ctx.shell, cx);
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
                if let Some(id) = this.cursor_id(cx) {
                    this.close_window(id, cx);
                }
            }))
            .child(card)
            .child(caret)
            .children(stand_in)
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

    #[test]
    fn the_cards_popup_grows_with_its_cards() {
        // 4 cards: 4 × 176 + 3 × 10 + padding + border (board: "kitty · 4 windows")
        assert_eq!(cards_width(4), 4.0 * 176.0 + 30.0 + 24.0 + 2.0);
        // two cards are not narrower than the key hints
        assert!(cards_width(2) >= geom::CARDS_MIN_INNER_W + 26.0);
    }
}
