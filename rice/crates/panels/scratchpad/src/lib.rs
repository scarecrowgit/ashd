//! Right scratchpad: hidden windows, images, clipboard (desk-05). Later milestone.
//!
//! Owner: later. Contract: ARCHITECTURE.md "Panels" — `ScratchpadPanel` is registered by
//! `rice-shell` with `reg.register::<ScratchpadPanel>()`.
//! M0 placeholder for a later milestone: keep `ID`/`PLACEMENT`, fill in state and render.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use rice_shell_core::{Panel, PanelContext, PanelId, Placement, Slot};
use rice_ui::{label, theme};

/// Panel state (fm rule: everything this region needs lives here).
#[derive(Default)]
pub struct ScratchpadPanelState {}

pub struct ScratchpadPanel {
    pub ctx: PanelContext,
    pub state: ScratchpadPanelState,
}

impl Panel for ScratchpadPanel {
    const ID: PanelId = PanelId("scratchpad");
    const PLACEMENT: Placement = Placement::Frame(Slot::Scratchpad);

    fn new(ctx: PanelContext, _cx: &mut Context<Self>) -> Self {
        Self { ctx, state: ScratchpadPanelState::default() }
    }
}

impl Render for ScratchpadPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        div().p(px(10.)).text_color(t.fg_muted).child(label("scratchpad", cx))
    }
}
