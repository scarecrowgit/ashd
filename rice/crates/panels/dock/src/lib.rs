//! Dock (desk-05 `left 822px; translateX(-50%)`, sys-04 "Rail and dock"): launcher
//! button (36×36), app items with running / focused indicators (niri windows matched
//! to apps by `App::window_app_id`).
//!
//! Owner: shell frame. M0: launcher button only.

use gpui::{Context, IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window, div, px};
use rice_shell_core::{Panel, PanelContext, PanelId, Placement, Slot};
use rice_tokens::metrics;
use rice_ui::{Icon, theme};

/// Id of the launcher panel (no crate dependency between panels: ids only).
pub const LAUNCHER: PanelId = PanelId("launcher");

#[derive(Default)]
pub struct DockState {}

pub struct DockPanel {
    pub ctx: PanelContext,
    pub state: DockState,
}

impl Panel for DockPanel {
    const ID: PanelId = PanelId("dock");
    const PLACEMENT: Placement = Placement::Frame(Slot::BarCenter);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.niri, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.apps.state, |_, _, cx| cx.notify()).detach();
        Self { ctx, state: DockState::default() }
    }
}

impl Render for DockPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let shell = self.ctx.shell.clone();
        // The bar's center slot starts after the status block; centre the dock on
        // DOCK_CENTER_X of the output.
        let left = px(metrics::DOCK_CENTER_X - metrics::STATUS_W - metrics::DOCK_BUTTON / 2.);
        div().size_full().relative().child(
            div()
                .absolute()
                .left(left)
                .top(px((metrics::BAR_H - metrics::DOCK_BUTTON) / 2. - 1.))
                .flex()
                .gap(px(6.))
                .child(
                    rice_ui::icon_button_sized("dock-launcher", Icon::Grid, metrics::DOCK_BUTTON, metrics::icon_size::DOCK, cx)
                        .border_1()
                        .border_color(t.line)
                        .on_click(move |_, _, cx| shell.toggle_modal(LAUNCHER, None, cx)),
                ),
        )
    }
}
