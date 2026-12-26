//! The search card over niri's overview, as the owner approved it on 2026-12-22 (`fcbf436`): a field
//! 420 px wide at the top centre and, while searching, the first matches under it. Also the small
//! pieces the canvas map shares (keycaps, labels, buttons).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use ashd_shell_core::hit_area;
use ashd_tokens::metrics::{MENU_PAD, icon_size, type_scale};
use ashd_ui::{Icon, Theme, hover_wash, icon, select_plate, theme};

use super::{geom, row_label};
use crate::{OverviewPanel, glyph};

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

impl OverviewPanel {
    pub(crate) fn render_classic(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
            .child(self.classic_field(&t));
        if !self.rows && !self.matches.is_empty() {
            // the matches around the chosen one
            let chosen = self.chosen.and_then(|id| self.matches.iter().position(|m| *m == id)).unwrap_or(0);
            let first = (chosen + 1).saturating_sub(geom::RESULTS_MAX);
            let ids: Vec<u64> = self.matches.iter().skip(first).take(geom::RESULTS_MAX).copied().collect();
            let rows: Vec<AnyElement> = ids.into_iter().map(|id| self.classic_result(id, self.chosen == Some(id), &t, cx)).collect();
            card = card.child(div().p(px(MENU_PAD)).flex().flex_col().border_t_1().border_color(t.line).children(rows));
        }
        div()
            .id("overview")
            .size_full()
            .track_focus(&self.focus)
            .key_context(crate::KEY_CONTEXT)
            .on_key_down(cx.listener(Self::on_key_down))
            // one area around everything: the rest of the output belongs to niri
            .child(div().absolute().top(px(geom::SURFACE_TOP)).left(px(self.card_left(cx))).child(hit_area(card)))
    }
}

impl OverviewPanel {
    /// The left edge of the card on its output.
    fn card_left(&self, cx: &App) -> f32 {
        let (w, _) = crate::out_size(&self.ctx, cx);
        let output = self.ctx.shell.modal_display(cx).and_then(|d| d.output);
        let rows: Vec<_> = self.model.rows.iter().filter(|r| output.as_deref().is_none_or(|o| r.output == o)).collect();
        // the last one is empty and stands lowest
        let shown = &rows[..rows.len().saturating_sub(1)];
        let label = shown.iter().filter(|r| r.number.is_some()).map(|r| geom::label_chars(r.name.as_deref(), r.order.len())).max();
        geom::card_left(w, label.unwrap_or(0))
    }

    fn classic_field(&self, t: &Theme) -> Div {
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

    fn classic_result(&self, id: u64, chosen: bool, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(w) = self.model.wins.get(&id) else { return div().into_any_element() };
        let label = self.model.row_of(id).map(row_label).unwrap_or_default();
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
            // Enter goes to the chosen one
            .child(select_plate(("ov-result-plate", id), chosen, t.surface_2, Some(t.accent)))
            .child(hover_wash(t.surface_2, None, t.radius_control))
            .child(icon(glyph(&self.ctx, &w.app_id, cx), icon_size::DENSE).text_color(t.fg))
            .child(sans(w.label().to_string(), type_scale::UI.0, FontWeight::NORMAL, t.fg, t).flex_1().min_w_0().truncate())
            .child(mono(label, type_scale::LABEL.0, t.fg_muted, t).flex_none().max_w(px(geom::SEARCH_W / 3.)).truncate())
            .on_click(cx.listener(move |this, _, _, cx| this.go_to(id, cx)))
            .into_any_element()
    }
}
