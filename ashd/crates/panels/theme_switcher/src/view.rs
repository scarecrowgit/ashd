//! Layout of the theme switcher (board Themes, with two cards): a header of 72 with the title and
//! the keys, a card per theme (its picture, name and a few words), a footer of 60 with what else
//! changes and "Keep it". Everything but the pictures is in the theme the shell wears.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, Div, ElementId, FontWeight, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, size,
};
use ashd_tokens::{ThemeName, metrics::{popup, radius}};
use ashd_ui::{Theme, hover_ring, kit, lit_edge, theme};

use crate::{CARDS, ThemeSwitcherPanel, consumers::Consumer, picture::picture};

/// Space left at the sides of a narrow screen.
const MARGIN: f32 = 32.;
const PAD: f32 = 24.;
const GAP: f32 = 16.;
const CARD_PAD: f32 = 12.;

/// Width of a card's picture in a switcher `panel_w` wide (borders are 1 px each).
fn picture_w(panel_w: f32) -> f32 {
    let n = CARDS.len() as f32;
    (panel_w - 2. - 2. * PAD - (n - 1.) * GAP) / n - 2. * CARD_PAD - 2.
}

/// The words under a theme's name.
fn description(name: ThemeName) -> &'static str {
    match name {
        ThemeName::Lumen => "White light, rainbow focus",
        ThemeName::Ash => "Soft graphite, amber",
    }
}

/// The word at a check box: as on the board, where the file manager is "Files".
fn consumer_label(c: Consumer) -> &'static str {
    match c {
        Consumer::Fm => "Files",
        c => c.label(),
    }
}

impl Render for ThemeSwitcherPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl ThemeSwitcherPanel {
    pub(crate) fn render_lumen(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let out = self.ctx.shell.modal_display(cx).map(|d| d.size()).unwrap_or_else(|| size(px(1920.), px(1080.)));
        let width = popup::THEMES_W.min(f32::from(out.width) - 2. * MARGIN);
        let t = theme(cx).clone();
        div().size_full().flex().items_center().justify_center().child(
            kit::popup(cx)
                .track_focus(&self.focus)
                .key_context("ThemeSwitcher")
                .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| this.on_key(ev, cx)))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.focus.focus(window, cx)))
                .w(px(width))
                .child(
                    kit::head_empty()
                        .min_h(px(72.))
                        .px(px(PAD))
                        .child(kit::title("How should it look?", cx).flex_1().whitespace_nowrap())
                        .child(kit::key_hints(
                            [(&["←", "→"][..], "Try"), (&["Enter"][..], "Keep"), (&["Esc"][..], "Go back")],
                            cx,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(GAP))
                        .pt(px(4.))
                        .px(px(PAD))
                        .pb(px(PAD))
                        .children((0..CARDS.len()).map(|ix| self.card(ix, picture_w(width), &t, cx))),
                )
                .children(self.failed.as_ref().map(|why| {
                    kit::small(format!("The theme could not be saved: {why}"), cx).px(px(PAD)).pb(px(GAP))
                }))
                .child(self.footer(&t, cx)),
        )
    }
}

impl ThemeSwitcherPanel {
    fn card(&self, ix: usize, picture_w: f32, t: &Theme, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let name = CARDS[ix];
        let selected = name == self.selected;
        div()
            .id(ElementId::from(("theme-card", ix as u32)))
            .relative()
            .flex_1()
            .min_w_0()
            .p(px(CARD_PAD))
            .border_1()
            .border_color(if selected { gpui::transparent_black() } else { t.line })
            .rounded(px(radius::control()))
            .cursor_pointer()
            .child(picture(&Theme::get(name), picture_w))
            .child(kit::body(name.title(), cx).mt(px(12.)).font_weight(FontWeight::MEDIUM).text_color(t.strong))
            .child(kit::meta(description(name), cx))
            .map(|d| if selected { d.child(lit_edge(radius::control())) } else { d.child(hover_ring(t.line_3, px(1.), px(radius::control()))) })
            .on_click(cx.listener(move |this, _, _, cx| this.try_on(ix, cx)))
    }

    /// "Also change" Shell / kitty / nvim / Files / GTK apps, and "Keep it".
    fn footer(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        // Enter keeps wherever the pointer clicked last, so nothing here takes the focus.
        let boxes = Consumer::ALL.into_iter().enumerate().map(|(ix, consumer)| {
            kit::check(ElementId::from(("apply-to", ix as u32)), consumer_label(consumer), self.apply_to.get(consumer))
                .focusable(false)
                .locked(consumer.always_on())
                .on_change(cx.listener(move |this, _: &bool, _, cx| this.toggle_consumer(consumer, cx)))
        });
        div()
            .flex()
            .items_center()
            .gap(px(24.))
            .h(px(60.))
            .px(px(PAD))
            .border_t_1()
            .border_color(t.line)
            .child(kit::meta("Also change", cx).flex_none())
            .children(boxes)
            .child(
                kit::button("theme-keep", "Keep it")
                    .primary()
                    .small()
                    .focusable(false)
                    .ml_auto()
                    .on_click(cx.listener(|this, _, _, cx| this.keep(cx))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_cards_fill_640() {
        // 640 - borders - 2x24 - 16 = 574, a card is 287, its picture 287 - 2 - 2x12
        assert_eq!(popup::THEMES_W, 640.);
        assert_eq!(picture_w(popup::THEMES_W), 261.);
    }

    #[test]
    fn words_of_the_board() {
        assert_eq!(Consumer::ALL.map(consumer_label), ["Shell", "kitty", "nvim", "Files", "GTK apps"]);
        assert_eq!(CARDS.map(description), ["White light, rainbow focus", "Soft graphite, amber"]);
    }
}
