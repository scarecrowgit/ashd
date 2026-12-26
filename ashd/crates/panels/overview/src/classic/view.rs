//! The search surface: a field at the top centre and, while searching, the first matches under
//! it. Also the small pieces the canvas map shares (keycaps, labels, buttons).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use ashd_shell_core::hit_area;
use ashd_tokens::metrics::{MENU_PAD, icon_size, type_scale};
use ashd_ui::{Icon, Theme, hover_wash, icon, select_plate, theme};

use crate::{OverviewPanel, geom, glyph};

// ── small pieces ──────────────────────────────────────────────────────────────

/// A 16 px keycap (mono 9.5, `line` border, 2 px bottom).
pub(crate) fn kc(text: impl Into<SharedString>, t: &Theme) -> Div {
    div()
        .h(px(16.))
        .min_w(px(16.))
        .px(px(4.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .border_1()
        .border_b_2()
        .border_color(t.line)
        .rounded(t.radius_control)
        .font_family(t.font_mono.clone())
        .text_size(px(9.5))
        .text_color(t.fg_muted)
        .child(text.into())
}

pub(crate) fn mono(text: impl Into<SharedString>, size_px: f32, color: Hsla, t: &Theme) -> Div {
    div().font_family(t.font_mono.clone()).text_size(px(size_px)).line_height(px(size_px * 1.35)).text_color(color).child(text.into())
}

pub(crate) fn sans(text: impl Into<SharedString>, size_px: f32, weight: FontWeight, color: Hsla, t: &Theme) -> Div {
    div()
        .font_family(t.font_sans.clone())
        .text_size(px(size_px))
        .line_height(px(size_px * 1.35))
        .font_weight(weight)
        .text_color(color)
        .child(text.into())
}

/// Section caption (mono 9.5, label caps per theme, `fg-muted`).
pub(crate) fn caps(text: &str, t: &Theme) -> Div {
    mono(t.label_text(&text.to_uppercase()), 9.5, t.fg_muted, t).flex_none()
}

/// A bordered ghost button (h 32): `[icon] label [keys…]`.
pub(crate) fn ghost(id: impl Into<gpui::ElementId>, t: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(geom::ACTION_H))
        .px(px(10.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .border_1()
        .border_color(t.line)
        .rounded(t.radius_control)
        .cursor_pointer()
        .font_family(t.font_sans.clone())
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.fg)
        .child(hover_wash(t.surface_2, Some(t.line), t.radius_control))
}

// ── the search surface ────────────────────────────────────────────────────────

impl Render for OverviewPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let mut card = div()
            .w(px(geom::SEARCH_W))
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(t.surface)
            .border_1()
            .border_color(t.line)
            .rounded(t.radius_control)
            .shadow(t.shadow_overlay())
            .child(self.field(&t));
        if !self.matches.is_empty() {
            let rows: Vec<AnyElement> =
                self.matches.iter().take(geom::RESULTS_MAX).enumerate().map(|(i, id)| self.result(*id, i == 0, &t, cx)).collect();
            card = card.child(div().p(px(MENU_PAD)).flex().flex_col().border_t_1().border_color(t.line).children(rows));
        }
        div()
            .id("overview")
            .size_full()
            .track_focus(&self.focus)
            .key_context(crate::KEY_CONTEXT)
            .on_key_down(cx.listener(Self::on_key_down))
            // one area around everything: the rest of the output belongs to niri
            .child(div().absolute().top(px(geom::SURFACE_TOP)).left_0().right_0().flex().justify_center().child(hit_area(card)))
    }
}

impl OverviewPanel {
    fn field(&self, t: &Theme) -> Div {
        let caret = div().w(px(1.)).h(px(geom::CARET_H)).flex_none().bg(t.accent);
        let text = if self.query.is_empty() {
            div().flex().items_center().gap(px(1.)).child(caret).child(
                div().text_color(t.fg_muted).whitespace_nowrap().child("type an app, title or workspace"),
            )
        } else {
            div().flex().items_center().gap(px(1.)).child(div().whitespace_nowrap().child(self.query.text().to_string())).child(caret)
        };
        div()
            // the card's border counts
            .h(px(geom::SEARCH_H - 2.))
            .px(px(11.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .font_family(t.font_sans.clone())
            .text_size(px(type_scale::BODY.0))
            .line_height(px(type_scale::BODY.1))
            .text_color(t.fg)
            .child(icon(Icon::Search, icon_size::DENSE).text_color(t.fg_muted))
            // a query longer than the field shows its end: the auto margin takes the free
            // space, and there is none left for it once the text overflows to the left
            .child(div().flex_1().min_w_0().overflow_hidden().flex().justify_end().child(text.flex_none().mr_auto()))
            .when(self.searching(), |d| d.child(mono(self.matches.len().to_string(), type_scale::LABEL.0, t.fg_muted, t).flex_none()))
    }

    fn result(&self, id: u64, first: bool, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(w) = self.model.wins.get(&id) else { return div().into_any_element() };
        let label = self.model.row_of(id).map(|r| r.label()).unwrap_or_default();
        div()
            .id(("ov-result", id))
            .relative()
            .h(px(geom::RESULT_H))
            // glyphs stand under the field's: 11 px less the list's padding and the bar
            .pl(px(5.))
            .pr(px(7.))
            .border_l_2()
            .border_color(gpui::transparent_black())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            // Enter goes to the first one
            .child(select_plate(("ov-result-plate", id), first, t.surface_2, Some(t.accent)))
            .child(hover_wash(t.surface_2, None, t.radius_control))
            .child(icon(glyph(&self.ctx, &w.app_id, cx), icon_size::DENSE).text_color(t.fg))
            .child(sans(w.label().to_string(), type_scale::UI.0, FontWeight::NORMAL, t.fg, t).flex_1().min_w_0().truncate())
            .child(mono(label, type_scale::LABEL.0, t.fg_muted, t).flex_none().max_w(px(geom::SEARCH_W / 3.)).truncate())
            .on_click(cx.listener(move |this, _, _, cx| this.go_to(id, cx)))
            .into_any_element()
    }
}
