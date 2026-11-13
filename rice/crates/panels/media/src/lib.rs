//! Media popup (det-11). Later milestone.
//!
//! Owner: later. Contract: ARCHITECTURE.md "Panels" — `MediaPanel` is registered by
//! `rice-shell` with `reg.register::<MediaPanel>()`.
//! M0 placeholder for a later milestone: keep `ID`/`PLACEMENT`, fill in state and render.

use gpui::{Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use rice_shell_core::{ModalStyle, Panel, PanelContext, PanelId, Placement};
use rice_ui::{label, theme};

/// Panel state (fm rule: everything this region needs lives here).
#[derive(Default)]
pub struct MediaPanelState {}

pub struct MediaPanel {
    pub ctx: PanelContext,
    pub state: MediaPanelState,
}

impl Panel for MediaPanel {
    const ID: PanelId = PanelId("media");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle { scrim: false });

    fn new(ctx: PanelContext, _cx: &mut Context<Self>) -> Self {
        Self { ctx, state: MediaPanelState::default() }
    }
}

impl Render for MediaPanel {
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
                .child(label("media", cx)),
        )
    }
}
