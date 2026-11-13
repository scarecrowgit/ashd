//! Notification toasts stacked above the status bar (det-05). Interactive cards are wrapped in `rice_shell_core::hit_area`.
//!
//! Owner: notifications. Contract: ARCHITECTURE.md "Panels" — `ToastsPanel` is registered by
//! `rice-shell` with `reg.register::<ToastsPanel>()`.

use gpui::{Context, IntoElement, Render, Styled as _, Window, div};
use rice_shell_core::{Panel, PanelContext, PanelId, Placement};
use rice_ui::theme;

/// Panel state (fm rule: everything this region needs lives here).
#[derive(Default)]
pub struct ToastsPanelState {}

pub struct ToastsPanel {
    pub ctx: PanelContext,
    pub state: ToastsPanelState,
}

impl Panel for ToastsPanel {
    const ID: PanelId = PanelId("toasts");
    const PLACEMENT: Placement = Placement::Passive;

    fn new(ctx: PanelContext, _cx: &mut Context<Self>) -> Self {
        Self { ctx, state: ToastsPanelState::default() }
    }
}

impl Render for ToastsPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Passive panels get the whole output (absolute layer); nothing shown while idle.
        let _ = theme(cx);
        div().size_full()
    }
}
