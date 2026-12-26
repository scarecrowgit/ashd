//! The rename card: at the flyout's place, one text field.

use gpui::{Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, Window, div, point, px};
use ashd_shell_core::Panel;
use ashd_tokens::metrics;
use ashd_ui::{label, theme};

use super::{geom, workspace_title};
use crate::rename::RailRenamePanel;

impl RailRenamePanel {
    pub(crate) fn render_classic(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let anchor = self.ctx.shell.modal_anchor(Self::ID, cx);
        let origin =
            anchor.map(|a| a.origin).unwrap_or(point(t.rail_w + px(geom::FLYOUT_OFFSET_X), px(geom::BUTTONS_TOP)));
        let title = self.target.as_ref().map(|t| workspace_title(t.idx, None)).unwrap_or_default();
        div().size_full().relative().child(
            div()
                .absolute()
                .left(origin.x)
                .top(origin.y)
                .occlude()
                .w(px(geom::FLYOUT_W))
                .p(px(geom::FLYOUT_PAD))
                .flex()
                .flex_col()
                .gap(px(geom::FLYOUT_GAP))
                .bg(t.surface)
                .border_1()
                .border_color(t.frame)
                .rounded(t.radius_panel)
                .shadow(t.shadow_flyout())
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .child(
                            div()
                                .font_family(t.font_sans.clone())
                                .text_size(px(metrics::type_scale::TITLE.0))
                                .line_height(px(metrics::type_scale::TITLE.1))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.fg)
                                .child(format!("Rename {title}")),
                        )
                        .child(label("enter · esc", cx)),
                )
                .child(
                    div()
                        .h(px(metrics::INPUT_H))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .border_1()
                        .border_color(t.accent)
                        .rounded(t.radius_control)
                        .bg(t.bg)
                        .font_family(t.font_sans.clone())
                        .text_size(px(metrics::type_scale::BODY.0))
                        .text_color(t.fg)
                        .child(self.input.clone()),
                ),
        )
    }
}
