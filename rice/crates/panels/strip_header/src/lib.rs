//! Strip header: workspace label, mode word, column pips (desk-05). Later milestone.
//!
//! Owner: later. Contract: ARCHITECTURE.md "Panels" — `StripHeaderPanel` is registered by
//! `rice-shell` with `reg.register::<StripHeaderPanel>()`.
//! M0 placeholder for a later milestone: keep `ID`/`PLACEMENT`, fill in state and render.

use gpui::{Context, IntoElement, Render, Styled as _, Window, div};
use rice_shell_core::{Panel, PanelContext, PanelId, Placement};
use rice_ui::theme;

/// Panel state (fm rule: everything this region needs lives here).
#[derive(Default)]
pub struct StripHeaderPanelState {}

pub struct StripHeaderPanel {
    pub ctx: PanelContext,
    pub state: StripHeaderPanelState,
}

impl Panel for StripHeaderPanel {
    const ID: PanelId = PanelId("strip-header");
    const PLACEMENT: Placement = Placement::Passive;

    fn new(ctx: PanelContext, _cx: &mut Context<Self>) -> Self {
        Self { ctx, state: StripHeaderPanelState::default() }
    }
}

impl Render for StripHeaderPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Passive panels get the whole output (absolute layer); nothing shown while idle.
        let _ = theme(cx);
        div().size_full()
    }
}
