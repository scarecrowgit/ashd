//! The edge hints of `08ac11d`: a translucent chip with a shadow, an accent arrow, the group's name,
//! its glyphs and `windows · distance`. Which groups get one and where it stands is the panel's.

use gpui::{
    ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use ashd_panel_canvas_hud::common::{self, SWAP_TRAVEL};
use ashd_shell_core::hit_area;
use ashd_ui::{Icon, alpha, icon, theme};

use crate::{
    geom,
    hints::{EdgeHintsPanel, exit_reset, idle_of},
    nav::{self, Flight},
};

/// Approximate advance of the chip's fonts (Inter 11.5 / mono 10.5), for placing the chip
/// before it is laid out.
const NAME_PX_PER_CHAR: f32 = 6.6;
const MONO_PX_PER_CHAR: f32 = 6.4;
const GLYPH: f32 = 12.0;

/// The chip width for its contents.
pub(crate) fn chip_width(name: &str, glyphs: usize, distance: &str) -> f32 {
    6.0 + 12.0
        + 8.0
        + name.chars().count() as f32 * NAME_PX_PER_CHAR
        + 8.0
        + glyphs as f32 * (GLYPH + 3.0)
        + 8.0
        + distance.chars().count() as f32 * MONO_PX_PER_CHAR
        + 10.0
}

impl EdgeHintsPanel {
    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = div().size_full().relative();
        let shown = self.fade.view();
        if self.fade.animating() {
            window.request_animation_frame();
        }
        if self.fade.take_gone() {
            self.ctx.shell.refresh_overlays(cx);
        }
        let Some(common::Shown { content: m, fade, travel, leaving }) = shown else {
            self.idle.disarm();
            return root;
        };
        let idle = self.idle.frame(idle_of, window, cx);
        if !idle.drawn() {
            return root;
        }
        let interactive = idle.interactive() && !leaving;
        let t = theme(cx).clone();
        let ws = m.ws;
        let focused = m.focused;
        root.child(exit_reset(cx)).children(m.hints.into_iter().enumerate().map(|(i, h)| {
            let flight = Flight { ws, center: h.center, zoom: h.zoom };
            let chip = div()
                .id(("edge-hint", i))
                .w(px(h.w))
                .h(px(geom::HINT_H))
                .pl(px(6.))
                .pr(px(10.))
                .flex()
                .items_center()
                .gap(px(8.))
                .overflow_hidden()
                .bg(alpha(t.surface, 0.92))
                .border_1()
                .border_color(t.line)
                .rounded(t.radius_control)
                .shadow(t.shadow_flyout())
                .cursor_pointer()
                .text_color(t.fg_muted)
                .child(ashd_ui::hover_wash(t.surface_2, None, t.radius_control))
                .child(icon(Icon::ArrowRight, 12.).with_rotation(gpui::radians(h.angle)).text_color(t.accent))
                .child(
                    div()
                        .font_family(t.font_sans.clone())
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.fg)
                        .whitespace_nowrap()
                        .child(SharedString::from(h.name.clone())),
                )
                .child(div().flex().gap(px(3.)).children(h.glyphs.iter().map(|g| icon(*g, GLYPH).text_color(t.fg_muted))))
                .child(
                    div()
                        .font_family(t.font_mono.clone())
                        .text_size(px(10.5))
                        .whitespace_nowrap()
                        .child(SharedString::from(h.distance.clone())),
                )
                .on_hover(cx.listener(move |this, inside: &bool, _, cx| this.set_hovered(i, *inside, cx)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    nav::fly(&this.ctx.niri_handle, !focused, flight, cx);
                }));
            let at = div()
                .absolute()
                .left(px(h.x - h.w / 2.0))
                .top(px(h.y - geom::HINT_H / 2.0 + SWAP_TRAVEL * (1.0 - travel)))
                .opacity(fade * idle.opacity);
            // (nearly) transparent chips leave the input region: an invisible chip eats no click
            if interactive { at.child(hit_area(chip)) } else { at.child(chip) }
        }))
    }
}
