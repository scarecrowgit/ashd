//! Canvas-mode HUD chip, top-left of the canvas (desk-05). Later milestone.
//!
//! Owner: later. Contract: ARCHITECTURE.md "Panels" — `CanvasHudPanel` is registered by
//! `rice-shell` with `reg.register::<CanvasHudPanel>()`.
//! M0 placeholder for a later milestone: keep `ID`/`PLACEMENT`, fill in state and render.

use gpui::{Context, IntoElement, Render, Styled as _, Window, div};
use rice_shell_core::{Panel, PanelContext, PanelId, Placement};
use rice_ui::theme;

/// Panel state (fm rule: everything this region needs lives here).
#[derive(Default)]
pub struct CanvasHudPanelState {}

pub struct CanvasHudPanel {
    pub ctx: PanelContext,
    pub state: CanvasHudPanelState,
}

impl Panel for CanvasHudPanel {
    const ID: PanelId = PanelId("canvas-hud");
    const PLACEMENT: Placement = Placement::Passive;

    fn new(ctx: PanelContext, _cx: &mut Context<Self>) -> Self {
        Self { ctx, state: CanvasHudPanelState::default() }
    }
}

impl Render for CanvasHudPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Passive panels get the whole output (absolute layer); nothing shown while idle.
        let _ = theme(cx);
        div().size_full()
    }
}
