//! The old tooltip ("One window: no preview on hover, just the tooltip"): the inverted
//! `ashd_ui::tooltip`, centred above the button at the popups' height. What it says and when is
//! [`crate::tooltip`]'s; the key that starts the app is not shown, as before.

use ashd_tokens::{LayoutVariant, metrics::classic as old, motion};
use ashd_ui::{anim, theme};
use gpui::{
    AnimationExt as _, Context, IntoElement, ParentElement as _, Styled as _, Window, div, px,
};

use super::dock::geom;
use crate::tooltip::DockTooltipPanel;

impl DockTooltipPanel {
    pub(crate) fn render_classic(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = div().size_full().relative();
        let Some(tip) = self.tip(cx) else { return root };
        let t = theme(cx).clone();
        let output_w: f32 =
            self.ctx.display.as_ref().and_then(|d| self.ctx.shell.display(d.id, cx)).map_or(1920.0, |d| d.size().width.into());
        let margin = if t.layout == LayoutVariant::Floating { f32::from(t.gap) } else { 0.0 };
        let bottom = f32::from(t.bar_h) + margin + old::POPUP_GAP;
        let centre = f32::from(tip.anchor.origin.x + tip.anchor.size.width / 2.0);
        // centred with a flex row as wide as the output (the tooltip hugs its text), kept on it
        let w = geom::TIP_MAX_W.min(output_w - 2.0 * margin);
        let left = (centre - w / 2.0).clamp(margin, (output_w - w - margin).max(margin));
        root.child(
            div().absolute().left(px(left)).bottom(px(bottom)).w(px(w)).flex().justify_center().child(
                ashd_ui::tooltip(tip.text.clone(), None, cx).max_w(px(w)).truncate().with_animation(
                    gpui::ElementId::NamedInteger("dock-tip".into(), tip.seq),
                    anim::tween(motion::timing::TOOLTIP_IN, motion::EASE_STANDARD),
                    |el, p| el.opacity(p),
                ),
            ),
        )
    }
}
