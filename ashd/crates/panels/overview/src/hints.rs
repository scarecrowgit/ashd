//! Canvas edge hints ("Edge hints keep you oriented without opening anything"): on a canvas
//! workspace, every group that is entirely off screen gets a chip on the edge of the main area,
//! on the line from the screen centre towards it: an arrow pointing at it, its name, the
//! glyphs of up to four of its apps and `windows · distance`. A click on a chip flies there
//! (fits the group). Groups are the canvas regions plus automatic clusters
//! ([`crate::model::groups`]).
//!
//! A passive panel per display (`PanelId("canvas-edge-hints")`): only the chips take input
//! ([`hit_area`]); it follows the live view while a pan runs, steps aside like the other canvas
//! chrome (overview open, fullscreen: [`common::suppressed`]) and fades with the mode
//! ([`ModeFade`]). Idle hide like the minimap ([`ashd_panel_canvas_hud::visibility`]): the
//! chips show while the view moves (or the set of chips changes) and for 1.5 s afterwards,
//! then fade out; they stay while the pointer is on one, and leave the input region once
//! (nearly) transparent. The corner radar of the board is the existing minimap
//! (`ashd-panel-minimap`, idle-hide after a pan).

use std::{collections::HashMap, sync::Arc};

use gpui::{
    App, ClickEvent, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, MouseExitEvent,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window, canvas, div, px,
};
use ashd_niri::{
    LiveViews, PlaneRect,
    canvas::{fit_zoom, visible_plane_rect},
    niri_ipc::CanvasViewState,
};
use ashd_panel_canvas_hud::common::{self, IdleHide, ModeFade, SWAP_TRAVEL};
use ashd_shell_core::{Panel, PanelContext, PanelId, Placement, hit_area};
use ashd_ui::{Design, Icon, hover_wash, icon, kit, metrics::radius, theme};

use crate::{
    geom,
    model::{self, Group},
    nav::{self, Flight},
};

/// Approximate advance of the chip's fonts (sans 13 medium, mono 12), for placing the chip
/// before it is laid out.
const NAME_PX_PER_CHAR: f32 = 6.6;
const MONO_PX_PER_CHAR: f32 = 7.3;
const GLYPH: f32 = 14.0;
const MAX_GLYPHS: usize = 4;

/// One chip.
#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    pub name: String,
    /// Glyphs of up to four apps of the group.
    pub glyphs: Vec<Icon>,
    pub windows: usize,
    pub distance: String,
    /// Centre, output-local px.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    /// Direction from the screen centre to the group (radians, screen axes).
    pub angle: f32,
    /// Fly target.
    pub center: (f64, f64),
    pub zoom: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HintsModel {
    pub ws: u64,
    pub focused: bool,
    pub hints: Vec<Hint>,
}

/// The chip width for its contents.
pub fn chip_width(name: &str, glyphs: usize, distance: &str) -> f32 {
    10.0 + 12.0
        + 8.0
        + name.chars().count() as f32 * NAME_PX_PER_CHAR
        + 8.0
        + glyphs as f32 * (GLYPH + 3.0)
        + 8.0
        + distance.chars().count() as f32 * MONO_PX_PER_CHAR
        + 12.0
}

/// Chip centres for groups seen from `visible` inside `area` (`x, y, w, h`, output-local):
/// `(direction (dx, dy) in plane units, chip width)` in, `(x, y)` out, in the same order.
/// Each chip sits where the ray from the area's centre towards its group leaves the area
/// (inset by the margin and half the chip); chips that would overlap are pushed along their
/// edge.
pub fn place(area: (f32, f32, f32, f32), dirs: &[((f64, f64), f32)]) -> Vec<(f32, f32)> {
    let (ax, ay, aw, ah) = area;
    let (cx, cy) = (ax + aw / 2.0, ay + ah / 2.0);
    let h = geom::HINT_H;
    let m = geom::HINT_MARGIN;
    let mut out: Vec<(f32, f32, f32)> = Vec::new();
    for ((dx, dy), w) in dirs {
        let (dx, dy) = (*dx as f32, *dy as f32);
        let hx = (aw / 2.0 - m - w / 2.0).max(0.0);
        let hy = (ah / 2.0 - m - h / 2.0).max(0.0);
        let tx = if dx.abs() > 1e-6 { hx / dx.abs() } else { f32::INFINITY };
        let ty = if dy.abs() > 1e-6 { hy / dy.abs() } else { f32::INFINITY };
        let t = tx.min(ty);
        let t = if t.is_finite() { t } else { 0.0 };
        let (mut x, mut y) = (cx + dx * t, cy + dy * t);
        // on a left/right edge chips stack vertically, on top/bottom horizontally
        let vertical_edge = tx <= ty;
        for _ in 0..out.len() + 1 {
            let hit = out.iter().find(|(px_, py_, pw)| (x - px_).abs() < (w + pw) / 2.0 + geom::HINT_STACK_GAP && (y - py_).abs() < h + geom::HINT_STACK_GAP);
            let Some((px_, py_, pw)) = hit.copied() else { break };
            if vertical_edge {
                y = if y >= py_ { py_ + h + geom::HINT_STACK_GAP } else { py_ - h - geom::HINT_STACK_GAP };
            } else {
                x = if x >= px_ { px_ + (w + pw) / 2.0 + geom::HINT_STACK_GAP } else { px_ - (w + pw) / 2.0 - geom::HINT_STACK_GAP };
            }
        }
        x = x.clamp(ax + m + w / 2.0, (ax + aw - m - w / 2.0).max(ax + m + w / 2.0));
        y = y.clamp(ay + m + h / 2.0, (ay + ah - m - h / 2.0).max(ay + m + h / 2.0));
        out.push((x, y, *w));
    }
    out.into_iter().map(|(x, y, _)| (x, y)).collect()
}

/// The groups of a canvas that need a chip: entirely outside `visible`.
pub fn off_screen<'a>(groups: &'a [Group], visible: &PlaneRect) -> Vec<&'a Group> {
    groups.iter().filter(|g| !g.windows.is_empty() && !g.rect.intersects(visible)).collect()
}

pub struct EdgeHintsPanel {
    pub(crate) ctx: PanelContext,
    views: Entity<Arc<LiveViews>>,
    model: Option<HintsModel>,
    pub(crate) fade: ModeFade<HintsModel>,
    pub(crate) idle: IdleHide,
    /// The view the idle hide was last poked for.
    seen_view: Option<CanvasViewState>,
    /// The chip under the pointer.
    hovered: Option<usize>,
}

pub(crate) fn idle_of(this: &mut EdgeHintsPanel) -> &mut IdleHide {
    &mut this.idle
}

impl EdgeHintsPanel {
    fn current_view(&self, cx: &App) -> Option<CanvasViewState> {
        let ws = self.model.as_ref()?.ws;
        self.views.read(cx).canvas(ws).or_else(|| self.ctx.niri.read(cx).canvas_view(ws)).cloned()
    }

    pub(crate) fn set_hovered(&mut self, chip: usize, inside: bool, cx: &mut Context<Self>) {
        let next = if inside {
            Some(chip)
        } else if self.hovered == Some(chip) {
            None
        } else {
            self.hovered
        };
        self.apply_hovered(next, cx);
    }

    fn apply_hovered(&mut self, next: Option<usize>, cx: &mut Context<Self>) {
        if next.is_some() != self.hovered.is_some() {
            self.idle.set_hovered(next.is_some());
            cx.notify();
        }
        self.hovered = next;
    }

    fn compute(&self, cx: &App) -> Option<HintsModel> {
        let t = theme(cx);
        let d = common::display_ctx(&self.ctx, t, cx)?;
        let niri = self.ctx.niri.read(cx);
        if common::suppressed(&self.ctx, d.output.as_deref(), self.model.is_none(), cx) {
            return None;
        }
        let ws = common::active_workspace(niri, d.output.as_deref())?;
        if !niri.is_canvas(ws.id) {
            return None;
        }
        let view = self.views.read(cx).canvas(ws.id).or_else(|| niri.canvas_view(ws.id))?.clone();
        let visible = visible_plane_rect(&view);
        let windows: Vec<(u64, PlaneRect)> = niri.canvas_windows(ws.id).iter().map(|w| (w.id, w.rect)).collect();
        let apps = &self.ctx.services.apps.state.read(cx).apps;
        let mut app_ids: HashMap<u64, String> = HashMap::new();
        for (id, _) in &windows {
            app_ids.insert(*id, niri.windows.get(id).and_then(|w| w.app_id.clone()).unwrap_or_default());
        }
        let name = |id: u64| {
            let a = app_ids.get(&id).cloned().unwrap_or_default();
            ashd_shell_core::apps::app_for_app_id(apps, &a).map(|x| x.name.clone()).unwrap_or(a)
        };
        let groups = model::groups(&windows, &view.regions, &name);
        let off = off_screen(&groups, &visible);
        let area = d.area;
        let a = (f32::from(area.origin.x), f32::from(area.origin.y), f32::from(area.size.width), f32::from(area.size.height));
        let center = visible.center();
        let mut hints: Vec<Hint> = off
            .iter()
            .map(|g| {
                let gc = g.rect.center();
                let (dx, dy) = (gc.0 - center.0, gc.1 - center.1);
                let glyphs: Vec<Icon> = g
                    .windows
                    .iter()
                    .take(MAX_GLYPHS)
                    .map(|id| {
                        let a = app_ids.get(id).map(String::as_str).unwrap_or("");
                        let app = ashd_shell_core::apps::app_for_app_id(apps, a);
                        ashd_shell_core::apps::dock_glyph(app, a, a).unwrap_or_else(|| ashd_shell_core::apps::app_glyph(app, a))
                    })
                    .collect();
                let distance = format!("{} · {}", g.windows.len(), model::fmt_distance(dx.hypot(dy)));
                let w = match t.design {
                    Design::Classic => crate::classic::hints::chip_width(&g.name, glyphs.len(), &distance),
                    Design::Lumen => chip_width(&g.name, glyphs.len(), &distance),
                };
                Hint {
                    name: g.name.clone(),
                    glyphs,
                    windows: g.windows.len(),
                    distance,
                    x: 0.0,
                    y: 0.0,
                    w,
                    angle: (dy as f32).atan2(dx as f32),
                    center: gc,
                    zoom: fit_zoom(&view, &g.rect, 1.12),
                }
            })
            .collect();
        let dirs: Vec<((f64, f64), f32)> = hints
            .iter()
            .map(|h| ((h.center.0 - center.0, h.center.1 - center.1), h.w))
            .collect();
        for (h, (x, y)) in hints.iter_mut().zip(place(a, &dirs)) {
            h.x = x;
            h.y = y;
        }
        // rounded so a pan does not redraw for sub-pixel moves
        for h in &mut hints {
            h.x = h.x.round();
            h.y = h.y.round();
            h.angle = (h.angle * 100.0).round() / 100.0;
        }
        (!hints.is_empty()).then_some(HintsModel { ws: ws.id, focused: ws.is_focused, hints })
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let next = self.compute(cx);
        let mut poke = false;
        if next != self.model {
            let flips = next.is_some() != self.model.is_some();
            // a new set of chips (not just a chip moving with a pan) is worth showing
            poke = next.as_ref().map(|m| (m.ws, m.hints.iter().map(|h| &h.name).collect::<Vec<_>>()))
                != self.model.as_ref().map(|m| (m.ws, m.hints.iter().map(|h| &h.name).collect::<Vec<_>>()));
            self.model = next;
            self.fade.sync(self.model.as_ref());
            cx.notify();
            if flips {
                self.ctx.shell.refresh_overlays(cx);
            }
        }
        if self.model.is_none() {
            self.apply_hovered(None, cx);
        }
        let view = self.current_view(cx);
        if view != self.seen_view {
            poke |= view.is_some();
            self.seen_view = view;
        }
        if poke && self.model.is_some() {
            self.idle.poke();
            cx.notify();
        }
    }
}

impl Panel for EdgeHintsPanel {
    const ID: PanelId = PanelId("canvas-edge-hints");
    const PLACEMENT: Placement = Placement::Passive;

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let views = common::live_views(&ctx.niri_handle, cx);
        cx.observe(&ctx.niri, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&views, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&ctx.services.apps.state, |this, _, cx| this.refresh(cx)).detach();
        if let Some(shell) = ctx.shell.entity() {
            cx.observe(&shell, |this, _, cx| this.refresh(cx)).detach();
        }
        let mut this = Self {
            ctx,
            views,
            model: None,
            fade: ModeFade::new(None),
            idle: IdleHide::default(),
            seen_view: None,
            hovered: None,
        };
        this.model = this.compute(cx);
        this.fade = ModeFade::new(this.model.clone());
        this.seen_view = this.current_view(cx);
        if this.model.is_some() {
            this.idle.poke();
        }
        this
    }

    fn is_live(&self, _cx: &App) -> bool {
        self.fade.is_live()
    }

    fn on_design(&mut self, _: Design, _: Option<&mut Window>, cx: &mut Context<Self>) {
        // the chips are as wide as their texts in the new fonts
        self.apply_hovered(None, cx);
        self.refresh(cx);
        cx.notify();
    }
}

impl Render for EdgeHintsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl EdgeHintsPanel {
    pub(crate) fn render_lumen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = div().size_full().relative();
        let shown = self.fade.view();
        if self.fade.animating() {
            window.request_animation_frame();
        }
        if self.fade.take_gone() {
            self.ctx.shell.refresh_overlays(cx);
        }
        let Some(common::Shown { content: m, fade, travel, leaving }) = shown else {
            self.idle.disarm();
            return root;
        };
        let idle = self.idle.frame(idle_of, window, cx);
        if !idle.drawn() {
            return root;
        }
        let interactive = idle.interactive() && !leaving;
        let t = theme(cx).clone();
        let ws = m.ws;
        let focused = m.focused;
        root.child(exit_reset(cx)).children(m.hints.into_iter().enumerate().map(|(i, h)| {
            let flight = Flight { ws, center: h.center, zoom: h.zoom };
            let chip = div()
                .id(("edge-hint", i))
                .flex_none()
                .h(px(geom::HINT_H))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(8.))
                // like the small button of the design: solid, no shadow
                .bg(t.surface)
                .border_1()
                .border_color(t.line_2)
                .hover(|s| s.border_color(t.line_3))
                .rounded(px(radius::row()))
                .cursor_pointer()
                .child(hover_wash(t.surface_2, None, px(radius::row() - 1.0)))
                .child(icon(Icon::ArrowRight, 12.).with_rotation(gpui::radians(h.angle)).text_color(t.light()))
                .child(kit::small(h.name.clone(), cx).font_weight(FontWeight::MEDIUM).text_color(t.strong).whitespace_nowrap())
                .child(div().flex().gap(px(3.)).children(h.glyphs.iter().map(|g| icon(*g, GLYPH).text_color(t.subtle))))
                .child(kit::num(h.distance.clone(), cx).text_color(t.subtle))
                .on_hover(cx.listener(move |this, inside: &bool, _, cx| this.set_hovered(i, *inside, cx)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    nav::fly(&this.ctx.niri_handle, !focused, flight, cx);
                }));
            // as wide as its text, in the middle of the place its estimated width got
            let at = div()
                .absolute()
                .flex()
                .justify_center()
                .w(px(h.w))
                .left(px(h.x - h.w / 2.0))
                .top(px(h.y - geom::HINT_H / 2.0 + SWAP_TRAVEL * (1.0 - travel)))
                .opacity(fade * idle.opacity);
            // (nearly) transparent chips leave the input region: an invisible chip eats no click
            if interactive { at.child(hit_area(chip)) } else { at.child(chip) }
        }))
    }
}

/// Clears the chip hover when the pointer leaves the surface (no `on_hover(false)` reaches
/// the chip then, GPUI-NOTES G8).
pub(crate) fn exit_reset(cx: &mut Context<EdgeHintsPanel>) -> impl IntoElement {
    let this = cx.entity().downgrade();
    canvas(
        |_, _, _| {},
        move |_, _, window: &mut Window, _| {
            let this = this.clone();
            window.on_mouse_event(move |_: &MouseExitEvent, _, _, cx| {
                let _ = this.update(cx, |t, cx| t.apply_hovered(None, cx));
            });
        },
    )
    .absolute()
    .size_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: (f32, f32, f32, f32) = (64.0, 0.0, 1856.0, 1028.0);

    #[test]
    fn chips_sit_on_the_edge_towards_their_group() {
        let p = place(AREA, &[((1000.0, 0.0), 160.0), ((0.0, -500.0), 120.0), ((-300.0, 300.0), 100.0)]);
        // right edge, vertically centred
        assert_eq!(p[0], (64.0 + 1856.0 - geom::HINT_MARGIN - 80.0, 514.0));
        // top edge, horizontally centred
        assert_eq!(p[1], (992.0, geom::HINT_MARGIN + geom::HINT_H / 2.0));
        // down-left: the bottom edge is reached first (the area is wider than tall)
        assert!((p[2].1 - (1028.0 - geom::HINT_MARGIN - geom::HINT_H / 2.0)).abs() < 0.01);
        assert!(p[2].0 < 992.0);
    }

    #[test]
    fn overlapping_chips_stack_along_their_edge() {
        let p = place(AREA, &[((1000.0, 0.0), 160.0), ((1000.0, 1.0), 160.0), ((1000.0, -1.0), 160.0)]);
        assert_eq!(p[0].0, p[1].0);
        assert!((p[1].1 - p[0].1).abs() >= geom::HINT_H + geom::HINT_STACK_GAP - 0.01, "{p:?}");
        assert!((p[2].1 - p[0].1).abs() >= geom::HINT_H + geom::HINT_STACK_GAP - 0.01, "{p:?}");
        assert!((p[2].1 - p[1].1).abs() >= geom::HINT_H + geom::HINT_STACK_GAP - 0.01, "{p:?}");
    }

    #[test]
    fn only_groups_entirely_off_screen() {
        let g = |name: &str, x: f64| Group { name: name.into(), rect: PlaneRect::new(x, 0.0, 500.0, 500.0), windows: vec![1], region: true };
        let empty = Group { windows: vec![], ..g("empty", 5000.0) };
        let groups = [g("here", 100.0), g("edge", 1800.0), g("away", 5000.0), empty];
        let off = off_screen(&groups, &PlaneRect::new(0.0, 0.0, 1920.0, 1080.0));
        assert_eq!(off.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["away"], "a group with no windows gets no chip");
    }

    #[test]
    fn width_grows_with_content() {
        assert!(chip_width("research", 4, "4 · 5.1k") > chip_width("refs", 1, "1 · 900"));
    }
}
