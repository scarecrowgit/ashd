//! Screenshot / recording overlay (det-08). Later milestone.
//!
//! Owner: later. Contract: ARCHITECTURE.md "Panels" — `ScreenshotPanel` is registered by
//! `rice-shell` with `reg.register::<ScreenshotPanel>()`.
//! M0 placeholder for a later milestone: keep `ID`/`PLACEMENT`, fill in state and render.

use gpui::{Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use rice_shell_core::{ModalStyle, Panel, PanelContext, PanelId, Placement};
use rice_ui::{label, theme};

/// Panel state (fm rule: everything this region needs lives here).
#[derive(Default)]
pub struct ScreenshotPanelState {}

pub struct ScreenshotPanel {
    pub ctx: PanelContext,
    pub state: ScreenshotPanelState,
}

impl Panel for ScreenshotPanel {
    const ID: PanelId = PanelId("screenshot");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle { scrim: false });

    fn new(ctx: PanelContext, _cx: &mut Context<Self>) -> Self {
        Self { ctx, state: ScreenshotPanelState::default() }
    }
}

impl Render for ScreenshotPanel {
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
                .child(label("screenshot", cx)),
        )
    }
}
