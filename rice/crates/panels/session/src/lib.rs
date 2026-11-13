//! Session / power menu with 60 % dim (det-09, det-13).
//!
//! Owner: quick settings. Contract: ARCHITECTURE.md "Panels" — `SessionPanel` is registered by
//! `rice-shell` with `reg.register::<SessionPanel>()`.

use gpui::{Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use rice_shell_core::{ModalStyle, Panel, PanelContext, PanelId, Placement};
use rice_ipc::{PanelOp, Request, Response};
use rice_ui::{label, theme};

/// Panel state (fm rule: everything this region needs lives here).
#[derive(Default)]
pub struct SessionPanelState {}

pub struct SessionPanel {
    pub ctx: PanelContext,
    pub state: SessionPanelState,
}

impl Panel for SessionPanel {
    const ID: PanelId = PanelId("session");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle { scrim: true });

    fn new(ctx: PanelContext, _cx: &mut Context<Self>) -> Self {
        Self { ctx, state: SessionPanelState::default() }
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        let Request::Session { op } = request else { return None };
        let open = self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID);
        match (op, open) {
            (PanelOp::Open, _) | (PanelOp::Toggle, false) => self.ctx.shell.open_modal(Self::ID, None, cx),
            (PanelOp::Close, _) | (PanelOp::Toggle, true) => self.ctx.shell.close_modal(cx),
        }
        Some(Response::Ok)
    }
}

impl Render for SessionPanel {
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
                .child(label("session", cx)),
        )
    }
}
