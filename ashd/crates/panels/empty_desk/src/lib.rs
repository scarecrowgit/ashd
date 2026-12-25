//! The empty workspace (board DeskEmpty): "What goes here?" and the ways to fill it, under the
//! windows and under every popup ([`Placement::Desk`]: a surface of its own on the Bottom layer,
//! created while [`Panel::is_live`]).
//!
//! A stub: never live, draws nothing. The canvas part (G) fills it in. Clickable pieces go into
//! `ashd_shell_core::hit_area(..)`; after `is_live` changes call `ctx.shell.refresh_overlays(cx)`.

use gpui::{App, Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div};
use ashd_shell_core::{Panel, PanelContext, PanelId, Placement};

pub struct EmptyDeskPanel {
    pub ctx: PanelContext,
}

impl Panel for EmptyDeskPanel {
    const ID: PanelId = PanelId("empty-desk");
    const PLACEMENT: Placement = Placement::Desk;

    fn new(ctx: PanelContext, _: &mut Context<Self>) -> Self {
        Self { ctx }
    }

    fn is_live(&self, _: &App) -> bool {
        false
    }
}

impl Render for EmptyDeskPanel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().children(None::<gpui::Div>)
    }
}
