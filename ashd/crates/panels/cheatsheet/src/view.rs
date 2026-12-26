//! Rendering (board Cheatsheet): header 72 with the question at 26 px, then the groups in four
//! columns (three, two or one on a narrow output).

use gpui::{
    AnyElement, App, Context, Div, FontWeight, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    Render, StatefulInteractiveElement as _, Styled as _, Window, div, px, size,
};
use ashd_ui::{
    Theme,
    kit::{self, KeyTone},
    metrics::{popup, radius, text as ts},
    theme,
};

use crate::{
    CheatsheetPanel, Load,
    keys::{self, Modes, Row, Section},
};

/// Space kept free around the panel on every side.
const MARGIN: f32 = 32.0;
const HEAD_H: f32 = 72.0;
const PAD: f32 = 28.0;
const COLUMN_GAP: f32 = 40.0;
/// A row that does not match.
const FADED: f32 = 0.22;

/// Columns for a panel of this width: the board's four, fewer where they would be too narrow
/// for the longest names.
fn column_count(width: f32) -> usize {
    match width {
        w if w >= 1100.0 => 4,
        w if w >= 900.0 => 3,
        w if w >= 600.0 => 2,
        _ => 1,
    }
}

impl Render for CheatsheetPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl CheatsheetPanel {
    pub(crate) fn render_lumen(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let out = self.ctx.shell.modal_display(cx).map(|d| d.size()).unwrap_or_else(|| size(px(1920.), px(1080.)));
        let (out_w, out_h): (f32, f32) = (out.width.into(), out.height.into());
        let width = popup::CHEATSHEET_W.min((out_w - 2.0 * MARGIN).max(320.0));

        // In the middle of the output; a high sheet moves up instead of standing on the bar.
        let bar = t.bar_h;
        let space = || div().flex_1().flex_basis(px(0.));
        div().size_full().flex().flex_col().items_center().child(space()).child(
            kit::popup(cx)
                .flex_none()
                .key_context("Cheatsheet")
                // A click inside keeps the typing target.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        use gpui::Focusable as _;
                        this.input.focus_handle(cx).focus(window, cx)
                    }),
                )
                .w(px(width))
                .max_h(px((out_h - f32::from(bar) - MARGIN).max(240.0)))
                .child(self.header(&t, cx))
                .child(
                    div()
                        .id("cheatsheet-body")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .child(self.body(width, &t, cx)),
                ),
        )
        .child(space().min_h(bar))
    }
}

impl CheatsheetPanel {
    fn header(&self, t: &Theme, cx: &App) -> Div {
        div()
            .h(px(HEAD_H))
            .px(px(PAD))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .border_b_1()
            .border_color(t.line)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(ts::TITLE.0))
                    .line_height(px(ts::TITLE.1))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.strong)
                    .child(self.input.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.))
                    .child(kit::keycap("Super", KeyTone::Strong, cx))
                    .child(kit::small("goes with every key below", cx).whitespace_nowrap()),
            )
    }

    fn body(&self, width: f32, t: &Theme, cx: &App) -> AnyElement {
        let empty = |title: &'static str, hint: String| kit::empty(title, hint, cx).px(px(PAD)).pt(px(48.)).pb(px(56.));
        match &self.load {
            // a few ms: the sheet comes with its first frame or right after it
            Load::Loading => div().h(px(220.)).into_any_element(),
            Load::Missing => empty(
                "No keybinds file",
                format!(
                    "{} does not exist. The NixOS module writes it when ashd.shell.enable is on.",
                    self.path.display()
                ),
            )
            .into_any_element(),
            Load::Invalid(why) => {
                empty("Cannot read the keybinds", format!("{}: {why}", self.path.display())).into_any_element()
            }
            Load::Ready(sections) if sections.is_empty() => {
                empty("No keybinds", format!("{} has no entries.", self.path.display())).into_any_element()
            }
            Load::Ready(sections) => {
                let words = keys::words(&self.query(cx));
                let columns = column_count(width);
                let column_w = (width - 2.0 - 2.0 * PAD - COLUMN_GAP * (columns - 1) as f32) / columns as f32;
                let heights: Vec<f32> = sections.iter().map(|s| keys::section_height(s, column_w)).collect();
                div()
                    .pt(px(8.))
                    .px(px(PAD))
                    .pb(px(PAD))
                    .flex()
                    .items_start()
                    .gap(px(COLUMN_GAP))
                    .children(keys::columns_in_order(&heights, columns).into_iter().map(|members| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .children(members.into_iter().map(|ix| section_view(&sections[ix], &words, t, cx)))
                    }))
                    .into_any_element()
            }
        }
    }
}

fn section_view(section: &Section, words: &[String], t: &Theme, cx: &App) -> Div {
    // in the group called Canvas a "canvas" on every row says nothing
    let tagged = !section.name.eq_ignore_ascii_case("canvas");
    div()
        .flex()
        .flex_col()
        .flex_none()
        .pt(px(keys::GROUP_TOP))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .h(px(ts::LABEL.1))
                .mb(px(6.))
                .child(kit::label(section.name.clone(), cx))
                .children(section.alone().then(|| no_super(cx))),
        )
        .children(section.rows.iter().map(|row| row_view(row, words, tagged, !section.alone(), t, cx)))
}

/// The mode in front of a line of a mode-dependent row, in a fixed slot so that the texts of
/// both lines start at the same x.
fn mode_tag(text: &'static str, t: &Theme, cx: &App) -> Div {
    kit::label(text, cx)
        .w(px(keys::TAG_W - 8.))
        .flex()
        .justify_center()
        .border_1()
        .border_color(t.line_2)
        .rounded(px(radius::key()))
}

/// The mark of a key that works without Super.
fn no_super(cx: &App) -> Div {
    kit::meta("no Super", cx).flex_none().whitespace_nowrap()
}

/// `marked`: the keys that do without Super say so here, not the group.
fn row_view(row: &Row, words: &[String], tagged: bool, marked: bool, t: &Theme, cx: &App) -> Div {
    let line = |tag: Option<&'static str>, text: &str| {
        let hit: Vec<_> = keys::hit(text, words).into_iter().collect();
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .children(tag.map(|tag| mode_tag(tag, t, cx)))
            .child(div().flex_1().min_w_0().child(kit::matched(text.to_string(), &hit, cx)))
    };
    let label = match &row.modes {
        Modes::Canvas if tagged => line(Some("canvas"), &row.title),
        Modes::Both | Modes::Canvas => line(None, &row.title),
        Modes::Split { canvas, strip } => div()
            .flex()
            .flex_col()
            .gap(px(keys::SPLIT_GAP))
            .child(line(Some("canvas"), canvas))
            .child(line(Some("strip"), strip)),
    };
    div()
        .min_h(px(keys::ROW_H))
        .py(px(keys::ROW_PAD))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(keys::ROW_GAP))
        .text_size(px(ts::SMALL.0))
        .line_height(px(ts::SMALL.1))
        .text_color(t.fg_muted)
        .opacity(if row.matches(words) { 1.0 } else { FADED })
        .child(label.flex_1().min_w_0())
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(keys::CAP_GAP))
                .children(row.caps.iter().flat_map(|c| {
                    let mark = (marked && c.alone).then(|| no_super(cx).mx(px(4.)));
                    mark.into_iter().chain([kit::keycap(c.text.clone(), KeyTone::Ink, cx)])
                })),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_outputs_get_fewer_columns() {
        assert_eq!([popup::CHEATSHEET_W, 1000., 700., 400.].map(column_count), [4, 3, 2, 1]);
    }
}
