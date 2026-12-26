//! Calendar popup from the clock (board Calendar): the date in large, a month grid with ISO week
//! numbers, and the plans of the picked day on a line, read from local `.ics` files.
//!
//! Owner: calendar. Contract: ARCHITECTURE.md "Panels" — `CalendarPanel` is registered by
//! `ashd-shell` with `reg.register::<CalendarPanel>()`. Opened by the bar's clock and by
//! `Request::Calendar` (`ashd calendar`); it stands at the left (`Spot::Left`) whatever opened it.
//!
//! The picked day and the shown month are two things: arrows and clicks pick a day (and show its
//! month), PageUp / PageDown (with Shift: a year) and the chevrons only turn the page, Home and
//! "Today" go back to today, Escape closes.
//!
//! On today a "now" row stands between what has begun and what is coming; the panel redraws once
//! a minute for it while it is open, and not at all otherwise.
//!
//! [`ics`] is the RFC 5545 reader (read on a background thread when the popup opens),
//! [`model`] the date arithmetic; both are unit-tested without a display.

mod classic;
pub mod ics;
pub mod model;

use std::{collections::HashSet, sync::Arc, time::Duration as Wait};

use chrono::{Datelike as _, Duration, Local, NaiveDate, NaiveDateTime, Timelike as _};
use gpui::{
    AnimationExt as _, Context, Div, ElementId, FocusHandle, FontWeight, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Task,
    Window, div, linear_color_stop, linear_gradient, prelude::*, px,
};
use ashd_ipc::{PanelOp, Request, Response};
use ashd_shell_core::{ModalStyle, Panel, PanelContext, PanelId, Placement, Spot};
use ashd_tokens::{metrics::{popup, radius}, motion};
use ashd_ui::{Design, Icon, alpha, anim, hover_wash, kit, theme};

use crate::{
    ics::{Calendars, Occurrence},
    model::{GRID_WEEKS, Move, WEEKDAYS},
};

/// Events shown before "+N more".
const AGENDA_ROWS: usize = 5;

// Calendar.dc.html, `.s-cal` and `.s-day-line`.
/// Width of the week numbers' column.
const WEEK_W: f32 = 28.;
const DAY: f32 = 34.;
/// An event: 5 above and below, 21 for the title, 19 for the second line; at least 44.
const EVENT_PAD: f32 = 5.;
const TITLE_H: f32 = 21.;
const NOTE_H: f32 = 19.;
const EVENT_MIN: f32 = 44.;
const NOW_H: f32 = 28.;
/// Left edge of the texts, and the centre of the line they hang on.
const TEXT_X: f32 = 40.;
const LINE_X: f32 = 24.5;

/// Panel state (fm rule: everything this region needs lives here).
pub struct CalendarPanelState {
    focus: FocusHandle,
    /// The picked day: the ring, the header, the plans.
    pub selected: NaiveDate,
    /// The month in the grid (any day of it).
    pub shown: NaiveDate,
    /// `None` until the first read finished.
    calendars: Option<Arc<Calendars>>,
    /// Days of the grid with a plan.
    busy: HashSet<NaiveDate>,
    /// The plans of the picked day, all-day ones first, then by start.
    plans: Vec<Occurrence>,
    /// Bumped when another month is shown: the new grid fades in (140 ms). 0 = as opened.
    page_seq: u64,
    /// Redraws at every full minute while the popup is open.
    clock: Option<Task<()>>,
}

pub struct CalendarPanel {
    pub ctx: PanelContext,
    pub state: CalendarPanelState,
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

impl CalendarPanel {
    fn is_open(&self, cx: &gpui::App) -> bool {
        self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID)
    }

    /// Work out the plans of the picked day and the marked days of the grid.
    fn refresh_plans(&mut self) {
        let (day, shown) = (self.state.selected, self.state.shown);
        let Some(c) = &self.state.calendars else {
            self.state.busy.clear();
            self.state.plans.clear();
            return;
        };
        // Six weeks: the Classic grid always has them, the Lumen one stops with the month.
        let from = model::grid_start(shown);
        let to = from + Duration::weeks(GRID_WEEKS as i64) - Duration::days(1);
        let in_grid = ics::expand(&c.events, from, to);
        self.state.busy = from.iter_days().take_while(|d| *d <= to).filter(|d| in_grid.iter().any(|o| o.on(*d))).collect();
        // The picked day may be on another page.
        self.state.plans = ics::expand(&c.events, day, day);
    }

    /// Show the month of `day` (the picked day stays).
    fn show(&mut self, day: NaiveDate) {
        if (day.year(), day.month()) != (self.state.shown.year(), self.state.shown.month()) {
            self.state.page_seq += 1;
        }
        self.state.shown = day;
    }

    /// Pick `day` and show its month.
    fn pick(&mut self, day: NaiveDate, cx: &mut Context<Self>) {
        self.state.selected = day;
        self.show(day);
        self.refresh_plans();
        cx.notify();
    }

    /// Turn the page by whole months. In Classic the picked day goes along, as it always did: that
    /// face has no way to say that the day of its agenda is on another page.
    fn page(&mut self, months: i32, cx: &mut Context<Self>) {
        if theme(cx).design == Design::Classic {
            return self.pick(model::add_months(self.state.selected, months), cx);
        }
        self.show(model::add_months(model::first_of_month(self.state.shown), months));
        self.refresh_plans();
        cx.notify();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let m = &ev.keystroke.modifiers;
        if m.control || m.alt || m.platform {
            return;
        }
        match model::navigate(self.state.selected, today(), &ev.keystroke.key, m.shift) {
            Some(Move::Pick(day)) => self.pick(day, cx),
            Some(Move::Page(months)) => self.page(months, cx),
            None => {}
        }
    }
}

impl Panel for CalendarPanel {
    const ID: PanelId = PanelId("calendar");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle::PLAIN);
    const ANCHORS: &'static [&'static str] = &[ashd_shell_core::anchors::names::CLOCK];

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let state = CalendarPanelState {
            focus: cx.focus_handle(),
            selected: today(),
            shown: today(),
            calendars: None,
            busy: HashSet::new(),
            plans: Vec::new(),
            page_seq: 0,
            clock: None,
        };
        Self { ctx, state }
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        let Request::Calendar { op } = request else { return None };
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
        self.state.selected = today();
        self.state.shown = today();
        self.state.page_seq = 0;
        self.refresh_plans();
        // Only Lumen has a "now" row.
        self.state.clock = (theme(cx).design == Design::Lumen).then(|| cx.spawn(async move |this, cx| {
            loop {
                // A little past the full minute, so that the clock has turned.
                let left = 60 - u64::from(Local::now().second().min(59));
                cx.background_executor().timer(Wait::from_millis(left * 1000 + 50)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        }));
        // The calendars are read off the main thread; the popup is usable meanwhile.
        let task = cx.background_executor().spawn(async { ics::load_dirs(&ics::calendar_dirs()) });
        cx.spawn(async move |this, cx| {
            let calendars = task.await;
            this.update(cx, |this, cx| {
                this.state.calendars = Some(Arc::new(calendars));
                this.refresh_plans();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn on_close(&mut self, _cx: &mut Context<Self>) {
        self.state.clock = None;
    }
}

// ── view ──────────────────────────────────────────────────────────────────────

/// Week numbers and weekday names: mono 11, subtle, centred in `h`.
fn mark(text: impl Into<SharedString>, h: f32, cx: &gpui::App) -> Div {
    let t = theme(cx);
    div()
        .h(px(h))
        .flex()
        .items_center()
        .justify_center()
        .font_family(t.font_mono.clone())
        .text_size(px(11.))
        .line_height(px(h))
        .text_color(t.subtle)
        .child(text.into())
}

/// A round dot of `d` px with its centre at (`x`, `y`) of the positioned box it is put into.
fn dot(x: f32, y: f32, d: f32, color: gpui::Hsla) -> Div {
    div().absolute().left(px(x - d / 2.)).top(px(y - d / 2.)).size(px(d)).rounded_full().bg(color)
}

impl CalendarPanel {
    fn header(&self, cx: &mut Context<Self>) -> Div {
        let (big, long) = model::header(self.state.selected, self.state.shown);
        let muted = theme(cx).fg_muted;
        // "September" at 40 runs into "Today": this GPUI has no letter-spacing to pull it in.
        let long_name = big.len() >= 8;
        let chevron = |id, ic, months, cx: &mut Context<Self>| {
            kit::icon_button(id, ic)
                .ghost()
                .tiny()
                .icon_size(18.)
                .focusable(false)
                .on_click(cx.listener(move |this, _, _, cx| this.page(months, cx)))
        };
        div()
            .flex()
            .items_start()
            .pt(px(18.))
            .pr(px(12.))
            .pb(px(12.))
            .pl(px(20.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(kit::display(big, cx).whitespace_nowrap().when(long_name, |d| d.text_size(px(36.))))
                    .child(kit::body(long, cx).mt(px(4.)).text_color(muted).whitespace_nowrap()),
            )
            .when(model::is_away(self.state.selected, self.state.shown, today()), |d| {
                d.child(
                    kit::link("cal-today", "Today")
                        .focusable(false)
                        .mt(px(5.))
                        .mr(px(8.))
                        .on_click(cx.listener(|this, _, _, cx| this.pick(today(), cx))),
                )
            })
            .child(chevron("cal-prev", Icon::ChevronLeft, -1, cx))
            .child(chevron("cal-next", Icon::ChevronRight, 1, cx))
    }

    fn day_cell(&self, day: NaiveDate, today: NaiveDate, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = theme(cx).clone();
        let is_today = day == today;
        let in_month = (day.year(), day.month()) == (self.state.shown.year(), self.state.shown.month());
        let fg = match (is_today, in_month) {
            (true, _) => t.on_accent,
            (false, true) => t.fg,
            (false, false) => t.subtle,
        };
        div()
            .id(ElementId::from(("cal-day", day.num_days_from_ce() as u32)))
            .relative()
            .size(px(DAY))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::round(DAY)))
            .cursor_pointer()
            .map(|d| if is_today { d.bg(t.light()) } else { d.child(hover_wash(t.line, None, px(radius::round(DAY)))) })
            .when(day == self.state.selected && !is_today, |d| d.border_1().border_color(t.subtle))
            .text_size(px(13.))
            .line_height(px(20.))
            .when(is_today, |d| d.font_weight(FontWeight::MEDIUM))
            .text_color(fg)
            .child(day.day().to_string())
            .when(self.state.busy.contains(&day), |d| {
                // 4 px from the bottom, across the whole width: the picked day's border moves
                // the box absolute children are placed in.
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(px(if day == self.state.selected && !is_today { 3. } else { 4. }))
                        .flex()
                        .justify_center()
                        .child(div().size(px(3.)).rounded_full().bg(alpha(fg, 0.7))),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| this.pick(day, cx)))
    }

    fn grid(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let now = today();
        let column = || div().flex_1().min_w_0().flex().justify_center();
        let head = div()
            .flex()
            .child(div().w(px(WEEK_W)).flex_none())
            .children(WEEKDAYS.map(|name| column().child(mark(name, 24., cx))));
        let mut grid = div().flex().flex_col().gap(px(2.)).pr(px(14.)).pb(px(14.)).pl(px(12.)).child(head);
        for monday in model::weeks(self.state.shown) {
            let mut row = div().flex().child(mark(model::iso_week(monday).to_string(), DAY, cx).w(px(WEEK_W)).flex_none());
            for day in 0..7 {
                row = row.child(column().child(self.day_cell(monday + Duration::days(day), now, cx)));
            }
            grid = grid.child(row);
        }
        match self.state.page_seq {
            0 => grid.into_any_element(),
            seq => grid
                .with_animation(
                    ElementId::NamedInteger("cal-grid".into(), seq),
                    anim::tween(motion::timing::PAGE, anim::EASE_STANDARD),
                    |el, p| el.opacity(p),
                )
                .into_any_element(),
        }
    }

    /// One event on the day line.
    fn event(&self, o: &Occurrence, now: NaiveDateTime, cx: &gpui::App) -> Div {
        let t = theme(cx);
        let day = self.state.selected;
        let color = if o.is_past(now) { t.subtle } else { t.strong };
        let row = div()
            .relative()
            .min_h(px(EVENT_MIN))
            .py(px(EVENT_PAD))
            .child(dot(LINE_X - TEXT_X, 15.5, 11., t.surface))
            .child(dot(LINE_X - TEXT_X, 15.5, 5., t.line_3))
            .child(
                div()
                    .h(px(TITLE_H))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(kit::num(o.time_label(day), cx).w(px(38.)).text_color(color))
                    .child(kit::clip(kit::body(o.summary.clone(), cx)).flex_1().font_weight(FontWeight::MEDIUM).text_color(color)),
            );
        match o.note(day) {
            Some(note) => row.child(kit::clip(kit::meta(note, cx)).h(px(NOTE_H)).pl(px(50.))),
            None => row,
        }
    }

    /// "14:51 now": the white dot, and the line lit from the top down to it (`lit` px).
    fn now_row(&self, now: NaiveDateTime, lit: f32, cx: &gpui::App) -> Div {
        let t = theme(cx);
        let (x, y, light) = (LINE_X - TEXT_X, NOW_H / 2., t.light());
        div()
            .relative()
            .h(px(NOW_H))
            .flex()
            .items_center()
            .child(div().absolute().left(px(x - 1.)).top(px(y - lit)).w(px(2.)).h(px(lit)).bg(linear_gradient(
                180.,
                linear_color_stop(alpha(light, 0.), 0.),
                linear_color_stop(light, 1.),
            )))
            .child(dot(x, y, 16., t.line))
            .child(dot(x, y, 8., light))
            .child(kit::num(format!("{} now", now.format("%H:%M")), cx).text_color(t.strong))
    }

    fn agenda(&self, cx: &gpui::App) -> Div {
        let t = theme(cx);
        let block = div().border_t_1().border_color(t.line).pt(px(14.));
        let events: Vec<&Occurrence> = self.state.plans.iter().collect();
        if events.is_empty() {
            let text = match &self.state.calendars {
                Some(c) if c.files == 0 => "No calendars found.",
                Some(_) => "Nothing planned.",
                None => "",
            };
            return block.child(kit::body(text, cx).min_h(px(TITLE_H)).pt(px(2.)).px(px(20.)).pb(px(22.)).text_color(t.fg_muted));
        }
        let now = Local::now().naive_local();
        let is_today = self.state.selected == now.date();
        let begun = if is_today { model::before_now(&events, now) } else { 0 };
        let start = model::window_start(events.len(), begun, AGENDA_ROWS);
        let mut line = div()
            .relative()
            .pt(px(4.))
            .pr(px(20.))
            .pb(px(16.))
            .pl(px(TEXT_X))
            .child(div().absolute().left(px(LINE_X - 0.5)).top_0().bottom(px(30.)).w(px(1.)).bg(t.line_2));
        // The lit part reaches from the first event shown to the dot.
        let mut above: f32 = 4.;
        for (i, o) in events.iter().enumerate().skip(start).take(AGENDA_ROWS) {
            if is_today && i == begun {
                line = line.child(self.now_row(now, above.max(8.), cx));
            }
            let text_h = if o.note(self.state.selected).is_some() { TITLE_H + NOTE_H } else { TITLE_H };
            above += (text_h + 2. * EVENT_PAD).max(EVENT_MIN);
            line = line.child(self.event(o, now, cx));
        }
        if is_today && begun >= (start + AGENDA_ROWS).min(events.len()) {
            line = line.child(self.now_row(now, above.max(8.), cx));
        }
        if events.len() > AGENDA_ROWS {
            line = line.child(kit::meta(format!("+{} more", events.len() - AGENDA_ROWS), cx).pl(px(50.)));
        }
        block.child(line)
    }
}

impl Render for CalendarPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            Design::Classic => self.render_classic(window, cx).into_any_element(),
            Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl CalendarPanel {
    pub(crate) fn render_lumen(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let place = self.ctx.shell.popup_place(Spot::Left, popup::CALENDAR_W, cx);
        let card = kit::popup(cx)
            .track_focus(&self.state.focus)
            .key_context("Calendar")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| this.on_key(ev, cx)))
            .child(self.header(cx))
            .child(self.grid(cx))
            .child(self.agenda(cx));
        div().size_full().relative().child(place.put(card))
    }
}
