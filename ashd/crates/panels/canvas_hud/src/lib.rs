//! The canvas workspace's requests and what its panels share.
//!
//! [`CanvasHudPanel`] (id `canvas-hud`) answers `Request::Canvas(..)` (`ashd canvas
//! toggle|zoom-in|zoom-out|fit|home` and the bar's mode switch) by sending the niri actions for
//! the focused workspace. In Lumen it draws nothing: the canvas of the design (board DeskCanvas)
//! has no chip, the zoom is in the bar. In Classic it is the chip at the top left of a canvas
//! (`classic/chip.rs`).
//!
//! [`common`] holds what the minimap, the edge hints, the canvas map and the empty desk share
//! (main-area geometry, the live-view entity, the real keys, the fades), [`visibility`] the idle
//! hide.
//!
//! Owner: canvas UI.

pub mod classic;
pub mod common;
pub mod visibility;

use gpui::{App, Context, IntoElement, Render, Window, div};
use ashd_ipc::{CanvasOp, Request, Response};
use ashd_niri::niri_ipc::Action;
use ashd_shell_core::{Panel, PanelContext, PanelId, Placement};
use ashd_ui::Design;

/// The niri action for a `ashd canvas …` op (all act on the focused workspace).
pub fn canvas_action(op: CanvasOp) -> Action {
    match op {
        CanvasOp::Toggle => Action::ToggleWorkspaceMode {},
        CanvasOp::ZoomIn => Action::CanvasZoomIn { at_cursor: false },
        CanvasOp::ZoomOut => Action::CanvasZoomOut { at_cursor: false },
        CanvasOp::Fit => Action::CanvasFit {},
        CanvasOp::Home => Action::CanvasHome {},
    }
}

pub struct CanvasHudPanel {
    pub ctx: PanelContext,
    classic: classic::Chip,
}

impl Panel for CanvasHudPanel {
    const ID: PanelId = PanelId("canvas-hud");
    // in Lumen never live, so it has no surface there
    const PLACEMENT: Placement = Placement::Passive;

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let classic = classic::Chip::new(&ctx, cx);
        let mut this = Self { ctx, classic };
        this.start_chip(cx);
        this
    }

    fn is_live(&self, _: &App) -> bool {
        self.classic.is_live()
    }

    fn on_design(&mut self, _: Design, _: Option<&mut Window>, cx: &mut Context<Self>) {
        self.start_chip(cx);
        self.ctx.shell.refresh_overlays(cx);
        cx.notify();
    }

    fn on_request(&mut self, request: &Request, _cx: &mut Context<Self>) -> Option<Response> {
        let Request::Canvas(op) = request else { return None };
        // Fire-and-forget like every other shell → niri action; niri ignores canvas-only
        // actions on strip workspaces.
        self.ctx.niri_handle.send_action(canvas_action(*op));
        Some(Response::Ok)
    }
}

impl Render for CanvasHudPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl CanvasHudPanel {
    pub(crate) fn render_lumen(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_ops_map_to_niri_actions() {
        let names: Vec<String> = [CanvasOp::Toggle, CanvasOp::ZoomIn, CanvasOp::ZoomOut, CanvasOp::Fit, CanvasOp::Home]
            .into_iter()
            .map(|op| format!("{:?}", canvas_action(op)))
            .collect();
        assert_eq!(
            names,
            [
                "ToggleWorkspaceMode",
                "CanvasZoomIn { at_cursor: false }",
                "CanvasZoomOut { at_cursor: false }",
                "CanvasFit",
                "CanvasHome"
            ]
        );
    }
}
