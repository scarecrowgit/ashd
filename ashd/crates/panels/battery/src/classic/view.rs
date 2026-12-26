//! The critical-battery card before Lumen (det-09): 360 px, an `err` border and icon, one title
//! ("Battery 3% — sleeping in 52 s"), two small buttons.

use std::time::Instant;

use gpui::{
    AnimationExt as _, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use ashd_tokens::{metrics, motion};
use ashd_ui::{ButtonKind, Icon, anim, button_small, icon, theme};

use crate::{BatteryPanel, can_suspend};

/// Card width (det-09).
const CARD_W: f32 = 360.0;

impl BatteryPanel {
    pub(crate) fn render_classic(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let root = div().size_full().flex().items_center().justify_center();
        if !self.state.watch.visible() {
            return root;
        }
        let logind = self.ctx.services.logind.state.read(cx).clone();
        let percent = self.state.watch.percent.unwrap_or(0);
        let remaining = self.state.watch.remaining(Instant::now());
        let title = if logind.can_hibernate {
            format!("Battery {percent}% — hibernating in {remaining} s")
        } else if can_suspend(&logind) {
            format!("Battery {percent}% — sleeping in {remaining} s")
        } else {
            format!("Battery {percent}% — plug in a charger")
        };
        let mut actions = div().flex().gap(px(8.)).child(
            button_small("battery-sleep", "Sleep now", ButtonKind::Secondary, cx)
                .on_click(cx.listener(|this, _, _, cx| this.suspend(cx))),
        );
        if logind.can_hibernate {
            actions = actions.child(
                button_small("battery-hibernate", "Hibernate", ButtonKind::Ghost, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.hibernate(cx))),
            );
        }
        let card = ashd_ui::overlay_panel(cx)
            .id("battery-card")
            // Takes the keyboard, so that keys typed on do not go elsewhere.
            .track_focus(&self.state.focus)
            .occlude()
            .w(px(CARD_W))
            .border_color(t.err)
            .text_color(t.fg)
            .font_family(t.font_sans.clone())
            .child(
                div()
                    .p(px(20.))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(12.))
                    .child(icon(Icon::battery(f32::from(percent) / 100.0, false), metrics::icon_size::EMPTY).text_color(t.err))
                    .child(
                        div()
                            .text_size(px(metrics::type_scale::TITLE.0))
                            .line_height(px(metrics::type_scale::TITLE.1))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(metrics::type_scale::UI.0))
                            .text_color(t.fg_muted)
                            .child("Your work will be saved. Plug in a charger to cancel."),
                    )
                    .child(actions),
            )
            .with_animation("battery-in", anim::tween(motion::DUR_FAST, anim::EASE_STANDARD), |el, d| el.opacity(d));
        root.child(card)
    }
}
