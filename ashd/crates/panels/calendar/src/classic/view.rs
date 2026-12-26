//! The calendar before Lumen (det-11): "November 2026" with "Today" and the chevrons, always six
//! weeks, and an agenda of the picked day with time ranges. It stands over the clock.

use chrono::{Datelike as _, Duration, NaiveDate, NaiveDateTime};
use gpui::{
    AnimationExt as _, Context, Div, ElementId, FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window, div, prelude::*, px,
};
use ashd_shell_core::Panel as _;
use ashd_tokens::{metrics::{self, CALENDAR_W}, motion};
use ashd_ui::{ButtonKind, Icon, Look, anim, button_small, hover_wash, icon_button_kind, label, state_layer, theme};

use crate::{
    CalendarPanel,
    ics::Occurrence,
    model::{self, GRID_WEEKS, MONTHS, WEEKDAYS},
    today,
};

/// Agenda rows shown before "+N more".
const AGENDA_ROWS: usize = 5;

/// `November 2026`.
fn month_title(date: NaiveDate) -> String {
    format!("{} {}", MONTHS[date.month0() as usize], date.year())
}

/// `Fri 13 Nov`.
fn day_label(date: NaiveDate) -> String {
    const DAYS_SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    format!(
        "{} {} {}",
        DAYS_SHORT[date.weekday().num_days_from_monday() as usize],
        date.day(),
        &MONTHS[date.month0() as usize][..3]
    )
}

/// `14:30–15:30`, `14:30` (no end), `all day`, or the continuation `until 12:00` /
/// `from 09:00` markers for events spanning several days, as seen on `day`.
fn time_label(o: &Occurrence, day: NaiveDate) -> String {
    if o.all_day {
        return "all day".into();
    }
    let hm = |t: NaiveDateTime| t.format("%H:%M").to_string();
    match (o.starts_on(day), o.ends_on(day)) {
        (true, true) if o.end > o.start => format!("{}–{}", hm(o.start), hm(o.end)),
        (true, true) => hm(o.start),
        (true, false) => format!("from {}", hm(o.start)),
        (false, true) => format!("until {}", hm(o.end)),
        (false, false) => "all day".into(),
    }
}

/// A grid header / week-number style: mono at `size`.
fn cell_text(text: impl Into<SharedString>, size: f32, color: gpui::Hsla, cx: &gpui::App) -> Div {
    let t = theme(cx);
    div().font_family(t.font_mono.clone()).text_size(px(size)).text_color(color).child(text.into())
}

impl CalendarPanel {
    fn classic_header(&self, cx: &mut Context<Self>) -> Div {
        let sel = self.state.selected;
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(ashd_ui::title(month_title(sel), cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        button_small("cal-today", "Today", ButtonKind::Ghost, cx)
                            .on_click(cx.listener(|this, _, _, cx| this.pick(today(), cx))),
                    )
                    .child(
                        icon_button_kind("cal-prev", Icon::ChevronLeft, ButtonKind::Ghost, cx)
                            .on_click(cx.listener(|this, _, _, cx| this.page(-1, cx))),
                    )
                    .child(
                        icon_button_kind("cal-next", Icon::ChevronRight, ButtonKind::Ghost, cx)
                            .on_click(cx.listener(|this, _, _, cx| this.page(1, cx))),
                    ),
            )
    }

    fn classic_day_cell(&self, day: NaiveDate, busy: bool, today: NaiveDate, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = theme(cx).clone();
        let selected = day == self.state.selected;
        let is_today = day == today;
        let in_month = (day.year(), day.month()) == (self.state.selected.year(), self.state.selected.month());
        let (fg, dot) = match (is_today, in_month) {
            (true, _) => (t.on_accent, t.on_accent),
            (false, true) => (t.fg, t.accent),
            (false, false) => (t.fg_muted, ashd_ui::alpha(t.accent, 0.5)),
        };
        let s2 = t.surface_2;
        div()
            .id(ElementId::from(("cal-day", day.num_days_from_ce() as u32)))
            .flex_1()
            .min_w_0()
            .h(px(34.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(2.))
            .border_1()
            .border_color(gpui::transparent_black())
            .rounded(t.radius_control)
            .when(is_today, |d| d.bg(t.accent))
            .child(state_layer(
                "cal-sel",
                selected && !is_today,
                Look::new(gpui::transparent_black(), gpui::transparent_black()),
                Look::new(gpui::transparent_black(), t.accent),
                t.radius_control,
            ))
            .when(!is_today, |d| d.cursor_pointer().child(hover_wash(s2, None, t.radius_control)))
            .font_family(t.font_mono.clone())
            .text_size(px(12.5))
            .when(is_today, |d| d.font_weight(FontWeight::MEDIUM))
            .text_color(fg)
            .child(day.day().to_string())
            .child(div().size(px(3.)).flex_none().when(busy, |d| d.bg(dot)))
            .on_click(cx.listener(move |this, _, _, cx| this.pick(day, cx)))
    }

    fn classic_grid(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = theme(cx).clone();
        let now = today();
        let start = model::grid_start(self.state.selected);

        let header_cell = |text: &str, cx: &gpui::App| {
            div()
                .flex_1()
                .min_w_0()
                .h(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .child(cell_text(text.to_uppercase(), 10., t.fg_muted, cx))
        };
        let mut head = div().flex().gap(px(2.)).child(header_cell("", cx));
        for name in WEEKDAYS {
            head = head.child(header_cell(name, cx));
        }
        let mut grid = div().flex().flex_col().gap(px(2.)).child(head);
        for week in 0..GRID_WEEKS as i64 {
            let row_start = start + Duration::days(week * 7);
            let mut row = div().flex().gap(px(2.)).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(34.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(2.))
                    .child(cell_text(model::iso_week(row_start).to_string(), 10., t.fg_muted, cx))
                    // Same footprint as a day cell's event dot, so the baselines agree.
                    .child(div().h(px(3.)).flex_none()),
            );
            for day in 0..7 {
                let date = row_start + Duration::days(day);
                row = row.child(self.classic_day_cell(date, self.state.busy.contains(&date), now, cx));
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

    fn classic_agenda(&self, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let sel = self.state.selected;
        let events = &self.state.plans;
        let mut col = div()
            .pt(px(12.))
            .border_t_1()
            .border_color(t.line)
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label("agenda", cx))
                    .child(label(day_label(sel), cx)),
            );
        if events.is_empty() {
            let text = match &self.state.calendars {
                Some(c) if c.files == 0 => "no calendars found",
                Some(_) => "nothing planned",
                None => "",
            };
            col = col.child(
                div()
                    .h(px(18.))
                    .font_family(t.font_sans.clone())
                    .text_size(px(metrics::type_scale::UI.0))
                    .text_color(t.fg_muted)
                    .child(text),
            );
        } else {
            for o in events.iter().take(AGENDA_ROWS) {
                col = col.child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(10.))
                        .child(
                            div()
                                .w(px(84.))
                                .flex_none()
                                .font_family(t.font_mono.clone())
                                .text_size(px(11.))
                                .text_color(t.fg_muted)
                                .child(time_label(o, sel)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_family(t.font_sans.clone())
                                .text_size(px(metrics::type_scale::UI.0))
                                .text_color(t.fg)
                                .child(SharedString::from(o.summary.clone())),
                        ),
                );
            }
            if events.len() > AGENDA_ROWS {
                col = col.child(label(format!("+{} more", events.len() - AGENDA_ROWS), cx));
            }
        }
        col
    }
}

impl CalendarPanel {
    pub(crate) fn render_classic(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();

        // Placement: bottom = bar_h + POPUP_GAP, left = the clock's left edge.
        let anchor = self.ctx.shell.modal_anchor(Self::ID, cx);
        let output_w: f32 = self.ctx.shell.modal_display(cx).map(|d| d.size().width.into()).unwrap_or(1920.0);
        let bottom = f32::from(t.bar_h) + metrics::classic::POPUP_GAP;
        let left = anchor.map(|a| f32::from(a.origin.x)).unwrap_or(0.0);
        let left = left.min(output_w - CALENDAR_W).max(0.0);

        let body = div()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(self.classic_header(cx))
            .child(self.classic_grid(cx))
            .child(self.classic_agenda(cx));

        let panel = ashd_ui::overlay_panel(cx)
            .occlude()
            .track_focus(&self.state.focus)
            .key_context("Calendar")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| this.on_key(ev, cx)))
            .absolute()
            .left(px(left))
            .bottom(px(bottom))
            .w(px(CALENDAR_W))
            .text_color(t.fg)
            .child(body);
        div().size_full().relative().child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, day).unwrap()
    }

    #[test]
    fn titles_and_labels_are_english() {
        assert_eq!(month_title(d(11, 13)), "November 2026");
        assert_eq!(day_label(d(11, 13)), "Fri 13 Nov");
        assert_eq!(day_label(d(3, 2)), "Mon 2 Mar");
    }

    #[test]
    fn times_are_ranges() {
        let ev = |from: (u32, u32), to: (u32, u32), all_day| Occurrence {
            summary: "x".into(),
            location: String::new(),
            start: d(11, from.0).and_hms_opt(from.1, 0, 0).unwrap(),
            end: d(11, to.0).and_hms_opt(to.1, 0, 0).unwrap(),
            all_day,
        };
        assert_eq!(time_label(&ev((13, 14), (13, 15), false), d(11, 13)), "14:00–15:00");
        assert_eq!(time_label(&ev((13, 14), (13, 14), false), d(11, 13)), "14:00");
        assert_eq!(time_label(&ev((13, 0), (14, 0), true), d(11, 13)), "all day");
        let night = ev((13, 22), (15, 6), false);
        assert_eq!([13, 14, 15].map(|day| time_label(&night, d(11, day))), ["from 22:00", "all day", "until 06:00"]);
    }
}
