//! The chip of `08ac11d` (desk-05 canvas branch, `left 14px; top 12px`) at the top-left of the main
//! area while the display's active workspace is a canvas: workspace label · "canvas" ·
//! "focus: <window>" · zoom percent, plus the real zoom / fit keys from `keybinds.json` when they
//! exist. Not interactive (no hit area: click-through). Idle hide like the minimap
//! ([`crate::visibility`]): shown on a switch to the workspace, a pan or zoom, or a focus change,
//! and for 1.5 s afterwards, then it fades out.

use std::sync::Arc;

use gpui::{App, Context, Entity, IntoElement, ParentElement as _, Styled as _, Window, div, px};
use ashd_niri::{LiveViews, niri_ipc::CanvasViewState};
use ashd_shell_core::PanelContext;
use ashd_ui::{Design, theme};

use super::common as old;
use crate::{
    CanvasHudPanel,
    common::{self, IdleHide, KeyBinds, ModeFade, SWAP_TRAVEL},
};

/// Chip offset inside the main area (desk-05 `left 14px; top 12px`).
pub const HUD_LEFT: f32 = 14.0;
pub const HUD_TOP: f32 = 12.0;
/// Chip padding / gap (desk-05 `padding: 6px 10px; gap: 12px`).
const PAD_X: f32 = 10.0;
const PAD_Y: f32 = 6.0;
const GAP: f32 = 12.0;

/// What the chip shows; the panel re-renders only when this changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudModel {
    pub workspace: u64,
    pub label: String,
    pub focus: Option<String>,
    /// Rounded zoom percent of the live view.
    pub zoom_pct: Option<u32>,
    pub hint: Option<String>,
}

/// What only the chip has. Empty while the other design is shown.
pub(crate) struct Chip {
    views: Entity<Arc<LiveViews>>,
    binds: Entity<KeyBinds>,
    model: Option<HudModel>,
    /// The chip comes and goes with the mode (280 ms out-cubic).
    fade: ModeFade<HudModel>,
    /// Idle hide, and what it was last poked for: workspace, focused window, live view.
    idle: IdleHide,
    seen: Option<(u64, Option<u64>, Option<CanvasViewState>)>,
}

impl Chip {
    pub(crate) fn new(ctx: &PanelContext, cx: &mut Context<CanvasHudPanel>) -> Self {
        let views = common::live_views(&ctx.niri_handle, cx);
        let binds = common::keybinds(cx);
        cx.observe(&ctx.niri, |this, _, cx| this.refresh_chip(cx)).detach();
        // Live views change every frame of a pan: `refresh_chip` notifies when the rounded zoom
        // changed and pokes the idle hide.
        cx.observe(&views, |this, _, cx| this.refresh_chip(cx)).detach();
        cx.observe(&binds, |this, _, cx| this.refresh_chip(cx)).detach();
        if let Some(shell) = ctx.shell.entity() {
            cx.observe(&shell, |this, _, cx| this.refresh_chip(cx)).detach();
        }
        Self { views, binds, model: None, fade: ModeFade::new(None), idle: IdleHide::default(), seen: None }
    }

    pub(crate) fn is_live(&self) -> bool {
        self.fade.is_live()
    }
}

fn idle_of(this: &mut CanvasHudPanel) -> &mut IdleHide {
    &mut this.classic.idle
}

impl CanvasHudPanel {
    /// The chip content, or `None` when the chip is not shown on this display.
    fn compute(&self, cx: &App) -> Option<HudModel> {
        let t = theme(cx);
        let d = common::display_ctx(&self.ctx, t, cx)?;
        let niri = self.ctx.niri.read(cx);
        if common::suppressed(&self.ctx, d.output.as_deref(), self.classic.model.is_none(), cx) {
            return None;
        }
        let ws = common::active_workspace(niri, d.output.as_deref())?;
        if !niri.is_canvas(ws.id) {
            return None;
        }
        let views = self.classic.views.read(cx);
        let zoom = views.canvas(ws.id).or_else(|| niri.canvas_view(ws.id)).map(|v| v.zoom);
        let binds = self.classic.binds.read(cx);
        let zoom_keys = old::pair(binds, "canvas-zoom-out", "canvas-zoom-in", true);
        let fit_keys = binds.keys_for("canvas-fit", true);
        let hint = match (zoom_keys, fit_keys) {
            (Some(z), Some(f)) => Some(format!("{z} — zoom · {f} — fit")),
            (Some(z), None) => Some(format!("{z} — zoom")),
            (None, Some(f)) => Some(format!("{f} — fit")),
            (None, None) => None,
        };
        Some(HudModel {
            workspace: ws.id,
            label: old::workspace_label(niri, ws),
            focus: old::focus_window(niri, ws).map(old::window_label),
            zoom_pct: zoom.map(|z| (z * 100.0).round().max(0.0) as u32),
            hint,
        })
    }

    /// What a change worth showing the chip for is measured against.
    fn activity(&self, cx: &App) -> Option<(u64, Option<u64>, Option<CanvasViewState>)> {
        let ws = self.classic.model.as_ref()?.workspace;
        let niri = self.ctx.niri.read(cx);
        let focus = niri.workspaces.get(&ws).and_then(|w| old::focus_window(niri, w)).map(|w| w.id);
        let view = self.classic.views.read(cx).canvas(ws).or_else(|| niri.canvas_view(ws)).cloned();
        Some((ws, focus, view))
    }

    /// The state for the design of the theme as it is now, without a fade: at start, and after a
    /// switch.
    pub(crate) fn start_chip(&mut self, cx: &App) {
        self.classic.model = None;
        self.classic.model = if theme(cx).design == Design::Classic { self.compute(cx) } else { None };
        self.classic.fade = ModeFade::new(self.classic.model.clone());
        self.classic.idle = IdleHide::default();
        self.classic.seen = self.activity(cx);
        if self.classic.seen.is_some() {
            self.classic.idle.poke();
        }
    }

    fn refresh_chip(&mut self, cx: &mut Context<Self>) {
        if theme(cx).design != Design::Classic {
            return;
        }
        let next = self.compute(cx);
        if next != self.classic.model {
            let flips = next.is_some() != self.classic.model.is_some();
            self.classic.model = next;
            self.classic.fade.sync(self.classic.model.as_ref());
            cx.notify();
            if flips {
                self.ctx.shell.refresh_overlays(cx);
            }
        }
        // Live views change every frame of a pan: poke (and redraw) only when this display's
        // workspace, its focus or its view moved.
        let seen = self.activity(cx);
        if seen != self.classic.seen {
            if seen.is_some() {
                self.classic.idle.poke();
                cx.notify();
            }
            self.classic.seen = seen;
        }
    }

    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = div().size_full().relative();
        let shown = self.classic.fade.view();
        if self.classic.fade.animating() {
            window.request_animation_frame();
        }
        if self.classic.fade.take_gone() {
            // the exit is over: the overlay host may drop the surface
            self.ctx.shell.refresh_overlays(cx);
        }
        let Some(common::Shown { content: m, fade, travel, .. }) = shown else {
            self.classic.idle.disarm();
            return root;
        };
        let t = theme(cx).clone();
        let Some(d) = common::display_ctx(&self.ctx, &t, cx) else { return root };
        let idle = self.classic.idle.frame(idle_of, window, cx);
        if !idle.drawn() {
            return root;
        }
        let chip = old::card(&t, t.radius_control)
            .absolute()
            .left(d.area.origin.x + px(HUD_LEFT))
            .top(d.area.origin.y + px(HUD_TOP) - px(SWAP_TRAVEL * (1.0 - travel)))
            .opacity(fade * idle.opacity)
            .flex()
            .items_center()
            .gap(px(GAP))
            .px(px(PAD_X))
            .py(px(PAD_Y))
            .child(old::label(&m.label, t.fg_muted, &t))
            .child(old::label("canvas", t.fg, &t))
            .children(m.focus.map(|f| old::label(format!("focus: {f}"), t.fg_muted, &t)))
            .children(m.zoom_pct.map(|z| old::label(format!("{z}%"), t.fg_muted, &t)))
            .children(m.hint.map(|h| old::label(h, t.fg_muted, &t)));
        root.child(chip)
    }
}

