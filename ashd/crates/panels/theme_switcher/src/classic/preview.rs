//! The live mini-desktop of the old theme switcher (docs/design/pages/
//! det-13-session-buttons-and-theme-switcher-interactive.html, "Theme preview", 300 high): rail,
//! three windows with title strips, scratchpad, status bar and dock, drawn from one [`Theme`]. The
//! caller passes a crossfaded theme (`Theme::lerp`) while the preview goes from one to the other.

use gpui::prelude::FluentBuilder as _;
use gpui::{Div, FontWeight, ParentElement as _, Styled as _, div, px, relative};
use ashd_tokens::metrics;
use ashd_ui::Theme;

const PREVIEW_H: f32 = 300.0;
/// Reference px (the Ash desktop, 1920×1080) → preview px.
const RAIL_SCALE: f32 = 0.47;
const BAR_SCALE: f32 = 0.8;

const RAIL_W: f32 = metrics::RAIL_W * RAIL_SCALE;
const BAR_H: f32 = metrics::BAR_H * BAR_SCALE;
const SCRATCH_W: f32 = 120.0;
const STATUS_W: f32 = 210.0;
/// Gap between the windows of the strip.
const WIN_GAP: f32 = 6.0;

pub(super) fn preview(t: &Theme) -> Div {
    let rail = div()
        .bg(t.surface)
        .border_color(t.frame)
        .border_r_1()
        .absolute()
        .left_0()
        .top_0()
        .bottom(px(BAR_H))
        .w(px(RAIL_W))
        .child(rail_items(t));
    let scratch = div()
        .bg(t.surface)
        .border_color(t.frame)
        .border_l_1()
        .absolute()
        .right_0()
        .top_0()
        .bottom(px(BAR_H))
        .w(px(SCRATCH_W))
        .p(px(10.))
        .child(scratchpad(t));
    // The strip is scrolled: the first window sticks out to the left, the last to the right.
    let strip = div().absolute().left(px(RAIL_W)).right(px(SCRATCH_W)).top_0().bottom(px(BAR_H)).overflow_hidden().child(
        div()
            .absolute()
            .left(px(-44.))
            .right_0()
            .top(px(12.))
            .bottom(px(10.))
            .flex()
            .gap(px(WIN_GAP))
            .child(window(t, false, 1).w(px(130.)).flex_none())
            .child(window(t, true, 1).flex_1().min_w_0())
            .child(window(t, false, 3).w(px(190.)).flex_none()),
    );

    div()
        .relative()
        .w_full()
        .h(px(PREVIEW_H))
        .overflow_hidden()
        .bg(t.bg)
        .border_1()
        .border_color(t.line)
        .font_family(t.font_mono.clone())
        .child(strip)
        .child(rail)
        .child(scratch)
        .child(bottom_bar(t))
}

fn window(t: &Theme, focused: bool, accent_line: usize) -> Div {
    let mut w = div()
        .bg(t.surface_2)
        .border_1()
        .border_color(if focused { t.accent } else { t.frame })
        .rounded(t.radius_window)
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(div().h(px(14.)).flex_none().border_b_1().border_color(t.line));
    for (ix, width) in [0.60, 0.75, 0.50, 0.66, 0.40].into_iter().enumerate() {
        let hot = focused && ix == accent_line;
        w = w.child(div().h(px(4.)).flex_none().mx(px(10.)).mt(px(8.)).w(relative(width)).bg(if hot { t.accent } else { t.line }));
    }
    w
}

fn rail_items(t: &Theme) -> Div {
    div().size_full().pt(px(12.)).flex().flex_col().items_center().gap(px(10.)).children((1..=4).map(|n| {
        let active = n == 2;
        div()
            .size(px(18.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(t.radius_control)
            .font_family(t.font_mono.clone())
            .text_size(px(9.))
            .font_weight(FontWeight::MEDIUM)
            .when(active, |d| d.bg(t.accent).text_color(t.on_accent))
            .when(!active, |d| d.text_color(t.fg_muted))
            .child(n.to_string())
    }))
}

fn scratchpad(t: &Theme) -> Div {
    div().flex().flex_col().children((0..6).map(|ix| {
        div().h(px(16.)).flex_none().mb(px(6.)).bg(t.surface_2).border_1().border_color(if ix == 0 { t.accent } else { t.line })
    }))
}

fn status_block(t: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(10.))
        .child(div().font_family(t.font_mono.clone()).text_size(px(14.)).font_weight(FontWeight::MEDIUM).text_color(t.fg).child("14:51"))
        .child(div().w(px(1.)).h(px(16.)).flex_none().bg(t.line))
        .child(div().relative().w(px(30.)).h(px(4.)).flex_none().bg(t.line).child(div().absolute().left_0().top_0().bottom_0().w(relative(0.4)).bg(t.accent)))
        .child(div().flex_1())
        .child(
            div()
                .h(px(18.))
                .px(px(5.))
                .flex()
                .items_center()
                .border_1()
                .border_color(t.accent)
                .text_color(t.accent)
                .font_family(t.font_mono.clone())
                .text_size(px(9.))
                .font_weight(FontWeight::MEDIUM)
                .child("EN"),
        )
}

fn dock(t: &Theme) -> Div {
    let items = (0..5).map(|ix| div().size(px(18.)).flex_none().rounded(t.radius_control).bg(if ix == 2 { t.accent } else { t.line }));
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .child(div().flex().items_center().gap(px(8.)).children(items))
}

fn bottom_bar(t: &Theme) -> Div {
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(BAR_H))
        .flex()
        .bg(t.surface)
        .border_t_1()
        .border_color(t.frame)
        .child(div().w(px(STATUS_W)).h_full().flex_none().border_r_1().border_color(t.frame).child(status_block(t).h_full()))
        .child(dock(t))
}
