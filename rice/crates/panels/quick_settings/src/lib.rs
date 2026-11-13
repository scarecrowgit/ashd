//! Quick settings popup growing up from the status bar (det-06, det-12, det-13).
//!
//! Owner: quick settings. Contract: ARCHITECTURE.md "Panels" — `QuickSettingsPanel` is registered by
//! `rice-shell` with `reg.register::<QuickSettingsPanel>()`.

use gpui::{Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use rice_shell_core::{ModalStyle, Panel, PanelContext, PanelId, Placement};
use rice_ipc::{PanelOp, Request, Response};
use rice_ui::{label, theme};

/// Panel state (fm rule: everything this region needs lives here).
#[derive(Default)]
pub struct QuickSettingsPanelState {}

pub struct QuickSettingsPanel {
    pub ctx: PanelContext,
    pub state: QuickSettingsPanelState,
}

impl Panel for QuickSettingsPanel {
    const ID: PanelId = PanelId("quick-settings");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle { scrim: false });

    fn new(ctx: PanelContext, _cx: &mut Context<Self>) -> Self {
        Self { ctx, state: QuickSettingsPanelState::default() }
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        let Request::QuickSettings { op } = request else { return None };
        let open = self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID);
        match (op, open) {
            (PanelOp::Open, _) | (PanelOp::Toggle, false) => self.ctx.shell.open_modal(Self::ID, None, cx),
            (PanelOp::Close, _) | (PanelOp::Toggle, true) => self.ctx.shell.close_modal(cx),
        }
        Some(Response::Ok)
    }
}

impl Render for QuickSettingsPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        // Modal panels get the whole output; position the card yourself and `.occlude()` it
        // so clicks on it do not dismiss the modal.
        div().size_full().flex().items_center().justify_center().child(
            rice_ui::overlay_panel(cx)
                .occlude()
                .w(px(400.))
                .p(px(16.))
                .text_color(t.fg)
                .child(label("quick-settings", cx)),
        )
    }
}
