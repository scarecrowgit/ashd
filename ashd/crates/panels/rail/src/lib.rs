//! The rail (kit/mock Rail.png): 64 px at the left edge above the bar. The prism (opens the
//! overview), then a number per workspace of this output, the empty one at the end a shade
//! darker. A white tick on the rail's hairline stands at the current one, and at the prism
//! while the overview is open.
//!
//! Panels exported (register all three in `ashd-shell`):
//! - [`RailPanel`] — `Frame(Rail)`: the column itself. Click focuses a workspace, the wheel
//!   switches. A window in fullscreen has a compact entry under its desk.
//! - [`RailFlyoutPanel`] — `Passive`: the card beside the hovered number (title, columns,
//!   windows, Rename / Move / Canvas).
//! - [`RailRenamePanel`] — `Modal`: the rename field (needs the keyboard, which a passive
//!   overlay never gets) → niri `SetWorkspaceName`.
//!
//! Owner: shell frame.

mod classic;
mod flyout;
pub mod geom;
mod hover;
mod rename;

use std::path::PathBuf;

use gpui::{
    AnyElement, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render, ScrollDelta,
    ScrollEvent, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, div, px,
};
pub use flyout::RailFlyoutPanel;
use hover::RailHover;
pub use rename::RailRenamePanel;
use ashd_ipc::{OverviewPage, PanelOp, Request};
use ashd_niri::{
    CanvasWindow, NiriState, PlaneRect,
    niri_ipc::{Action, WorkspaceReferenceArg},
};
use ashd_shell_core::{
    Panel, PanelContext, PanelId, Placement, Slot,
    apps::{app_for_app_id, app_glyph, dock_glyph},
};
use ashd_tokens::metrics::text;
use ashd_ui::{
    Design, Icon, Theme,
    anim::{SPRING_WORKSPACE, SpringValue, motion},
    fx::{follow, hover_wash, mix},
    icon,
    presence::Timing,
    row_tick, theme, tick,
};

/// Colours and plates of the rail: 180 ms on the moving curve.
const FADE: Timing = Timing::new(motion::lumen::HOVER, motion::EASE_MOVE);

/// What a rail entry stands for.
#[derive(Clone, Debug, PartialEq)]
pub enum RailKind {
    /// A numbered desk.
    Desk,
    /// A workspace the compositor made for a fullscreen window (`fullscreen-workspaces`):
    /// drawn as a compact app entry under its origin desk, not as a desk.
    Fullscreen {
        /// The desk the window came from (its number is `RailWorkspace::idx`).
        origin: u64,
        /// The window's app id and title (`None` for the moment its window has just left).
        app_id: Option<String>,
        title: Option<String>,
    },
}

/// One row of the rail, derived from niri state.
#[derive(Clone, Debug, PartialEq)]
pub struct RailWorkspace {
    pub id: u64,
    /// The number shown: 1-based among the *desks* of the output (hidden scratch and
    /// fullscreen workspaces are not counted; niri's own `idx` is 0 for both). A fullscreen
    /// entry carries its origin desk's number (0 when that desk is gone).
    pub idx: u8,
    pub name: Option<String>,
    pub active: bool,
    pub windows: usize,
    /// The empty desk niri always keeps at the end (or nothing but it).
    pub spare: bool,
    pub kind: RailKind,
}

impl RailWorkspace {
    pub fn is_fullscreen(&self) -> bool {
        matches!(self.kind, RailKind::Fullscreen { .. })
    }
}

/// The workspaces shown for `output`, in on-screen order (hidden scratch workspaces left
/// out; a fullscreen workspace stands right after its origin desk). The empty desk at the end
/// is marked: "Workspace 6, empty" of Rail.png.
pub fn rail_workspaces(niri: &NiriState, output: &str) -> Vec<RailWorkspace> {
    let mut desk = 0usize;
    let mut v: Vec<RailWorkspace> = niri
        .workspaces_on(output)
        .into_iter()
        .map(|w| {
            let count = niri.windows.values().filter(|win| win.workspace_id == Some(w.id)).count();
            let kind = match w.fullscreen_origin_id {
                None => {
                    desk += 1;
                    RailKind::Desk
                }
                Some(origin) => {
                    let win = niri.fullscreen_window(w.id).or_else(|| niri.windows_on(w.id).into_iter().next());
                    RailKind::Fullscreen {
                        origin,
                        app_id: win.and_then(|x| x.app_id.clone()).filter(|a| !a.is_empty()),
                        title: win.and_then(|x| x.title.clone()).filter(|t| !t.is_empty()),
                    }
                }
            };
            let number = match kind {
                RailKind::Desk => desk,
                RailKind::Fullscreen { .. } => niri.desk_number(w.id).unwrap_or(0),
            };
            RailWorkspace {
                id: w.id,
                idx: number.min(u8::MAX as usize) as u8,
                name: w.name.clone(),
                active: w.is_active,
                windows: count,
                spare: false,
                kind,
            }
        })
        .collect();
    // (not one a fullscreen window came from: that window comes back to it)
    if let Some(last) = v.iter().rposition(|w| !w.is_fullscreen()) {
        let origin = v.iter().any(|w| matches!(w.kind, RailKind::Fullscreen { origin, .. } if origin == v[last].id));
        v[last].spare = v[last].windows == 0 && v[last].name.is_none() && !origin;
    }
    v
}

/// Workspace `steps` away from the active one on `output` (clamped), for the wheel: fullscreen
/// workspaces are on the way (workspace up/down reaches them too).
pub fn neighbour(niri: &NiriState, output: &str, steps: i32) -> Option<u64> {
    let all = niri.workspaces_on(output);
    let cur = all.iter().position(|w| w.is_active)? as i32;
    let to = (cur + steps).clamp(0, all.len() as i32 - 1) as usize;
    (to as i32 != cur).then(|| all[to].id)
}

/// Canvas window rects (focused flag, rect) scaled into a `w × h` box keeping the
/// aspect, centred.
pub fn canvas_preview_rects(windows: &[CanvasWindow], w: f64, h: f64) -> Vec<(bool, PlaneRect)> {
    let Some(b) = ashd_niri::canvas::bounds(windows, &[]) else { return Vec::new() };
    let scale = (w / b.w.max(1.0)).min(h / b.h.max(1.0));
    let (sx, sy) = ((w - b.w * scale) / 2.0, (h - b.h * scale) / 2.0);
    windows
        .iter()
        .map(|win| {
            let r = win.rect;
            (win.focused, PlaneRect::new((r.x - b.x) * scale + sx, (r.y - b.y) * scale + sy, r.w * scale, r.h * scale))
        })
        .collect()
}

/// A tiny canvas map: window rects in a `w × h` box, drawn like the cells of the bar's column map.
pub(crate) fn canvas_map(windows: &[CanvasWindow], w: f32, h: f32, t: &Theme) -> gpui::Div {
    div().relative().w(px(w)).h(px(h)).flex_none().children(canvas_preview_rects(windows, w as f64, h as f64).into_iter().map(
        |(focused, r)| {
            div()
                .absolute()
                .left(px(r.x as f32))
                .top(px(r.y as f32))
                .w(px((r.w as f32).max(2.0)))
                .h(px((r.h as f32).max(2.0)))
                .border_1()
                .border_color(if focused { t.light() } else { t.subtle })
                .bg(if focused { t.light() } else { t.surface })
        },
    ))
}

/// "Workspace 2", or "2 · code" for one with a name.
pub fn workspace_title(idx: u8, name: Option<&str>) -> String {
    match name {
        Some(n) if !n.is_empty() => format!("{idx} · {n}"),
        _ => format!("Workspace {idx}"),
    }
}

pub struct RailState {
    /// Smooth-scroll accumulator (pixels), for touchpads.
    pub scroll_acc: f32,
    /// Where the tick of the current entry is (its top, spring 1.0 / 1000 like niri's workspace
    /// switch): it slides from workspace to workspace instead of jumping.
    tick: Option<SpringValue>,
    /// How far the entries are scrolled up (more of them than the rail is high).
    scrolled: f32,
}

pub struct RailPanel {
    pub ctx: PanelContext,
    pub state: RailState,
    classic: classic::ClassicState,
    hover: Entity<RailHover>,
}

impl RailPanel {
    fn output(&self, cx: &gpui::App) -> Option<String> {
        let id = self.ctx.display.as_ref()?.id;
        self.ctx.shell.display(id, cx).and_then(|d| d.output)
    }

    fn focus(&self, id: u64, cx: &gpui::App) {
        self.ctx.shell.niri_action(Action::FocusWorkspace { reference: WorkspaceReferenceArg::Id(id) }, cx);
    }

    fn on_scroll(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        // Wheel down (negative y) = next workspace, like niri's own bindings.
        let steps = match ev.delta {
            ScrollDelta::Lines(p) => -p.y.signum() as i32 * (p.y.abs() >= 0.5) as i32,
            ScrollDelta::Pixels(p) => {
                let dy = f32::from(p.y);
                if dy * self.state.scroll_acc < 0.0 {
                    self.state.scroll_acc = 0.0; // direction changed
                }
                self.state.scroll_acc += dy;
                let n = (self.state.scroll_acc / geom::SCROLL_STEP_PX).trunc();
                self.state.scroll_acc -= n * geom::SCROLL_STEP_PX;
                -(n as i32)
            }
        };
        if steps == 0 {
            return;
        }
        let Some(output) = self.output(cx) else { return };
        if let Some(id) = neighbour(self.ctx.niri.read(cx), &output, steps) {
            self.focus(id, cx);
        }
    }
}

impl Panel for RailPanel {
    const ID: PanelId = PanelId("rail");
    const PLACEMENT: Placement = Placement::Frame(Slot::Rail);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.niri, |_, _, cx| cx.notify()).detach();
        let hover = hover::for_display(ctx.display.as_ref().map(|d| d.id), &ctx.shell, cx);
        cx.observe(&hover, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.apps.state, |_, _, cx| cx.notify()).detach();
        // The output name arrives from niri after the surface exists.
        if let Some(shell) = ctx.shell.entity() {
            cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        }
        Self { ctx, state: RailState { scroll_acc: 0.0, tick: None, scrolled: 0.0 }, classic: Default::default(), hover }
    }

    /// The entries stand elsewhere in the other design: the mark starts where it belongs, the card
    /// beside the old place goes.
    fn on_design(&mut self, _design: Design, _window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.state.tick = None;
        self.state.scrolled = 0.0;
        self.classic = Default::default();
        self.hover.update(cx, |h, cx| h.dismiss(cx));
        cx.notify();
    }
}

/// The number of a desk: 14/20 mono; medium and strong when current, `subtle` when it is the
/// spare one (also under the pointer), else `fg_muted` turning strong while `lit`.
fn number(ws: &RailWorkspace, lit: bool, t: &Theme) -> impl IntoElement + use<> {
    let (active, idx) = (ws.active, ws.idx);
    let (rest, strong) = (if ws.spare { t.subtle } else { t.fg_muted }, t.strong);
    let to = if active || (lit && !ws.spare) { 1.0 } else { 0.0 };
    let mono = t.font_mono.clone();
    follow("number", to, FADE, move |p| {
        div()
            .font_family(mono)
            .text_size(px(text::BODY.0))
            .line_height(px(text::BODY.1))
            .font_weight(if active { FontWeight::MEDIUM } else { FontWeight::NORMAL })
            .text_color(mix(rest, strong, p))
            .child(idx.to_string())
    })
    .fade()
}

/// The entry of a fullscreen workspace: the window's app, tied to the desk above by an elbow.
fn fullscreen_entry(ws: &RailWorkspace, own_icon: Option<PathBuf>, glyph: Icon, lit: bool, t: &Theme) -> impl IntoElement + use<> {
    let tie = if ws.active { t.light() } else { t.line_2 };
    let (muted, strong) = (t.fg_muted, t.strong);
    follow("fullscreen", if ws.active || lit { 1.0 } else { 0.0 }, FADE, move |p| {
        let color = mix(muted, strong, p);
        let app: AnyElement = match own_icon {
            Some(path) => ashd_ui::theme_icon(path, geom::FS_ICON)
                .opacity(0.6 + 0.4 * p)
                .with_fallback(move || icon(glyph, geom::FS_ICON).text_color(color).into_any_element())
                .into_any_element(),
            None => icon(glyph, geom::FS_ICON).text_color(color).into_any_element(),
        };
        let line = || div().absolute().left(px(geom::FS_STEM_X)).bg(tie);
        div()
            .size_full()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .child(line().top(px(-geom::FS_STEM_UP)).w(px(1.)).h(px(geom::FS_H / 2.0 + geom::FS_STEM_UP)))
            .child(line().top(px(geom::FS_H / 2.0)).w(px(geom::FS_FOOT)).h(px(1.)))
            .child(app)
    })
    .fade()
}

impl Render for RailPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl RailPanel {
    pub(crate) fn render_lumen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let output = self.output(cx);
        let niri = self.ctx.niri.read(cx);
        let workspaces = output.as_deref().map(|o| rail_workspaces(niri, o)).unwrap_or_default();
        let overview = niri.overview_open;
        let shown = self.hover.read(cx).shown.map(|(id, _)| id);
        let apps = self.ctx.services.apps.state.read(cx).apps.clone();

        // ── where the entries stand, and the tick ──
        let boxes = geom::entry_boxes(workspaces.iter().map(RailWorkspace::is_fullscreen));
        let active = workspaces.iter().position(|w| w.active).map(|ix| boxes[ix]);
        let total = boxes.last().map_or(0.0, |(top, h)| top + h);
        // The surface may reach under the bar (it does over a fullscreen window): no entries there.
        let height = f32::from(window.viewport_size().height);
        let output_h = self.ctx.display.as_ref().and_then(|d| self.ctx.shell.display(d.id, cx)).map(|d| f32::from(d.size().height));
        let room = geom::entries_room(height, output_h, f32::from(t.bar_h));
        self.state.scrolled = geom::keep_visible(self.state.scrolled, active, total, room);
        let scrolled = self.state.scrolled;
        let tick_y = match active {
            None => {
                self.state.tick = None;
                None
            }
            Some((top, h)) => {
                let y = top + (h - geom::TICK_H) / 2.0;
                let spring = self.state.tick.get_or_insert_with(|| SpringValue::new(y, SPRING_WORKSPACE));
                spring.set_target(y);
                let (at, moving) = spring.drawn_now();
                if moving {
                    window.request_animation_frame();
                }
                Some(at)
            }
        };

        let plate = t.surface;
        let entries = workspaces.into_iter().zip(boxes).map(|(ws, (top, h))| {
            let id = ws.id;
            // the card beside it is open: the pointer may be in there
            let held = shown == Some(id);
            let content = match &ws.kind {
                RailKind::Desk => number(&ws, held, &t).into_any_element(),
                RailKind::Fullscreen { app_id, .. } => {
                    let app_id = app_id.clone().unwrap_or_default();
                    let app = app_for_app_id(&apps, &app_id);
                    // like the dock: the design's glyph for the apps it draws, their own icon for the others
                    let drawn = dock_glyph(app, &app_id, &app_id);
                    let own = app.and_then(|a| a.icon_path.clone()).filter(|_| drawn.is_none());
                    fullscreen_entry(&ws, own, drawn.unwrap_or_else(|| app_glyph(app, &app_id)), held, &t).into_any_element()
                }
            };
            let at = geom::CELLS_TOP + top - scrolled;
            div()
                .id(("rail-ws", id))
                .relative()
                .w_full()
                .h(px(h))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(
                    follow("held", if held { 1.0 } else { 0.0 }, FADE, move |p| {
                        div().absolute().top_0().left_0().size_full().bg(mix(gpui::transparent_black(), plate, p))
                    })
                    .fade(),
                )
                .child(hover_wash(plate, None, px(0.)))
                .child(content)
                .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                    let inside = *inside;
                    this.hover.update(cx, |h, cx| if inside { h.enter_button(id, at, cx) } else { h.leave_button(id, cx) });
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.focus(id, cx);
                    this.hover.update(cx, |h, cx| h.dismiss(cx));
                }))
        });

        let prism = div()
            .id("rail-prism")
            .relative()
            .flex_none()
            .w_full()
            .h(px(geom::CELLS_TOP))
            // (22 px in 63 stand on half a pixel: right, as on the board)
            .pl(px(1.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(icon(Icon::Prism, geom::PRISM_ICON).text_color(t.strong))
            .child(row_tick(overview, geom::TICK_H, cx))
            .on_click(cx.listener(|this, _, _, cx| {
                this.ctx.shell.request(Request::Overview { op: PanelOp::Toggle, page: OverviewPage::Windows }, None, cx);
            }));

        // The tick stands on the hairline right of this panel's box, so what clips the entries reaches
        // 1 px further than they do.
        let entries = div().absolute().top(px(-scrolled)).left_0().right(px(1.)).flex().flex_col().children(entries);
        div()
            .id("rail")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| this.on_scroll(ev, cx)))
            .child(prism)
            .child(
                div()
                    .absolute()
                    .top(px(geom::CELLS_TOP))
                    .left_0()
                    .right(px(-1.))
                    .h(px(room))
                    .overflow_hidden()
                    .child(entries)
                    .children(tick_y.map(|y| tick(geom::TICK_H, cx).absolute().right_0().top(px(y - scrolled)))),
            )
    }
}

#[cfg(test)]
mod tests {
    use ashd_niri::niri_ipc::{Event, Window, WindowLayout, Workspace};

    use super::*;

    fn ws(id: u64, idx: u8, active: bool) -> Workspace {
        Workspace {
            id,
            idx,
            name: None,
            output: Some("DP-1".into()),
            is_urgent: false,
            is_active: active,
            is_focused: active,
            active_window_id: None,
            mode: Default::default(),
            is_hidden: false,
            fullscreen_window_id: None,
            fullscreen_origin_id: None,
        }
    }

    fn win(id: u64, ws: u64) -> Window {
        Window {
            id,
            title: None,
            app_id: None,
            pid: None,
            workspace_id: Some(ws),
            is_focused: false,
            is_floating: false,
            is_urgent: false,
            layout: WindowLayout {
                pos_in_scrolling_layout: Some((1, 1)),
                tile_size: (100.0, 100.0),
                window_size: (100, 100),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0.0, 0.0),
                pos_in_canvas: None,
                is_pinned: false,
            },
            focus_timestamp: None,
            hidden_from_workspace_id: None,
        }
    }

    #[test]
    fn the_trailing_empty_desk_is_listed_as_the_spare_one() {
        let mut n = NiriState::default();
        n.apply(Event::WorkspacesChanged { workspaces: vec![ws(1, 1, true), ws(2, 2, false), ws(3, 3, false)] });
        n.apply(Event::WindowsChanged { windows: vec![win(10, 1), win(11, 1), win(12, 2)] });
        let v = rail_workspaces(&n, "DP-1");
        // Rail.png: "Workspace 6, empty" is a number like the others
        assert_eq!(v.iter().map(|w| (w.idx, w.windows, w.spare)).collect::<Vec<_>>(), vec![(1, 2, false), (2, 1, false), (3, 0, true)]);
        assert_eq!(neighbour(&n, "DP-1", 1), Some(2));
        assert_eq!(neighbour(&n, "DP-1", -1), None);
        assert_eq!(workspace_title(2, Some("code")), "2 · code");
        assert_eq!(workspace_title(2, None), "Workspace 2");

        // A hidden scratch workspace (idx 1) is not shown and does not shift the numbers.
        let mut scratch = ws(4, 1, false);
        scratch.is_hidden = true;
        scratch.name = Some("scratch".into());
        n.apply(Event::WorkspacesChanged { workspaces: vec![scratch, ws(1, 2, true), ws(2, 3, false), ws(3, 4, false)] });
        let v = rail_workspaces(&n, "DP-1");
        assert_eq!(v.iter().map(|w| (w.id, w.idx)).collect::<Vec<_>>(), vec![(1, 1), (2, 2), (3, 3)]);
        assert!(v[2].spare);

        // The current fork: hidden workspaces have idx 0, the rest their visual index.
        let mut scratch = ws(4, 0, false);
        scratch.is_hidden = true;
        n.apply(Event::WorkspacesChanged { workspaces: vec![scratch, ws(1, 1, true), ws(2, 2, false), ws(3, 3, false)] });
        let v = rail_workspaces(&n, "DP-1");
        assert_eq!(v.iter().map(|w| (w.id, w.idx)).collect::<Vec<_>>(), vec![(1, 1), (2, 2), (3, 3)]);
        assert!(v[2].spare);
    }

    fn fs(id: u64, origin: u64, window: Option<u64>, active: bool) -> Workspace {
        let mut w = ws(id, 0, active);
        w.fullscreen_origin_id = Some(origin);
        w.fullscreen_window_id = window;
        w
    }

    fn app_win(id: u64, ws: u64, app: &str, title: &str) -> Window {
        let mut w = win(id, ws);
        w.app_id = Some(app.into());
        w.title = Some(title.into());
        w
    }

    /// Desks 1, 2, 3 (ids 1..3, 3 empty and trailing), a fullscreen workspace (id 10) from desk 2
    /// holding a video player.
    fn with_fullscreen() -> NiriState {
        let mut n = NiriState::default();
        n.apply(Event::WorkspacesChanged { workspaces: vec![ws(1, 1, false), ws(2, 2, false), fs(10, 2, Some(20), true), ws(3, 3, false)] });
        n.apply(Event::WindowsChanged {
            windows: vec![win(11, 1), win(12, 2), app_win(20, 10, "mpv", "movie.mkv"), win(13, 2)],
        });
        n
    }

    #[test]
    fn a_fullscreen_workspace_is_an_app_entry_under_its_desk_and_the_numbers_do_not_move() {
        let n = with_fullscreen();
        let v = rail_workspaces(&n, "DP-1");
        // desks keep 1, 2; the entry follows desk 2 and carries its number, not a number of its own
        assert_eq!(v.iter().map(|w| (w.id, w.idx, w.is_fullscreen())).collect::<Vec<_>>(), vec![(1, 1, false), (2, 2, false), (10, 2, true), (3, 3, false)]);
        assert_eq!(
            v[2].kind,
            RailKind::Fullscreen { origin: 2, app_id: Some("mpv".into()), title: Some("movie.mkv".into()) }
        );
        assert!(v[2].active && v[2].windows == 1);
        // the trailing empty desk is still the spare one
        assert_eq!(v.iter().map(|w| w.spare).collect::<Vec<_>>(), vec![false, false, false, true]);
        // the wheel passes through it: desk 2 -> fullscreen entry -> (trailing desk 3)
        assert_eq!(neighbour(&n, "DP-1", -1), Some(2));
        assert_eq!(neighbour(&n, "DP-1", 1), Some(3));
    }

    #[test]
    fn two_fullscreen_workspaces_from_one_desk_the_newest_nearest() {
        let mut n = with_fullscreen();
        // workspace 11 is newer than 10: it stands right under desk 2
        n.apply(Event::WorkspacesChanged {
            workspaces: vec![ws(1, 1, false), ws(2, 2, false), fs(10, 2, Some(20), false), fs(11, 2, Some(21), true), ws(3, 3, false)],
        });
        n.apply(Event::WindowOpenedOrChanged { window: app_win(21, 11, "firefox", "video") });
        let v = rail_workspaces(&n, "DP-1");
        assert_eq!(v.iter().map(|w| (w.id, w.idx)).collect::<Vec<_>>(), vec![(1, 1), (2, 2), (11, 2), (10, 2), (3, 3)]);
        assert!(v[2].active && !v[3].active && v[4].spare);
    }

    #[test]
    fn a_fullscreen_workspace_whose_window_just_left_is_still_listed_without_an_app() {
        let mut n = with_fullscreen();
        // the window left: fullscreen_window_id is None and the workspace holds nothing any more
        n.apply(Event::WorkspacesChanged { workspaces: vec![ws(1, 1, false), ws(2, 2, false), fs(10, 2, None, true), ws(3, 3, false)] });
        n.apply(Event::WindowClosed { id: 20 });
        let v = rail_workspaces(&n, "DP-1");
        assert_eq!(v.iter().map(|w| (w.id, w.idx, w.windows)).collect::<Vec<_>>(), vec![(1, 1, 1), (2, 2, 2), (10, 2, 0), (3, 3, 0)]);
        assert_eq!(v[2].kind, RailKind::Fullscreen { origin: 2, app_id: None, title: None });
    }

    #[test]
    fn a_desk_that_only_exists_as_an_origin_is_not_the_trailing_empty_one() {
        let mut n = NiriState::default();
        // desk 1 with nothing on it but a fullscreen window's origin; desk 2 is niri's trailing empty one
        n.apply(Event::WorkspacesChanged { workspaces: vec![ws(1, 1, false), fs(10, 1, Some(20), true), ws(2, 2, false)] });
        n.apply(Event::WindowsChanged { windows: vec![app_win(20, 10, "mpv", "m")] });
        let v = rail_workspaces(&n, "DP-1");
        assert_eq!(v.iter().map(|w| (w.id, w.idx)).collect::<Vec<_>>(), vec![(1, 1), (10, 1), (2, 2)]);
        assert_eq!(v.iter().map(|w| w.spare).collect::<Vec<_>>(), vec![false, false, true]);
        // and when the trailing desk is itself the origin it is not a spare one
        let mut m = NiriState::default();
        m.apply(Event::WorkspacesChanged { workspaces: vec![ws(1, 1, false), ws(2, 2, false), fs(10, 2, Some(20), true)] });
        m.apply(Event::WindowsChanged { windows: vec![win(11, 1), app_win(20, 10, "mpv", "m")] });
        assert_eq!(rail_workspaces(&m, "DP-1").iter().map(|w| (w.id, w.spare)).collect::<Vec<_>>(), vec![(1, false), (2, false), (10, false)]);
    }

    #[test]
    fn only_the_last_of_several_empty_desks_is_the_spare_one() {
        let mut n = NiriState::default();
        // desks 1, 2 (empty), 3 (empty), 4 and the trailing empty 5: the middle ones are listed
        n.apply(Event::WorkspacesChanged {
            workspaces: vec![ws(1, 1, true), ws(7, 2, false), ws(8, 3, false), ws(4, 4, false), ws(5, 5, false)],
        });
        n.apply(Event::WindowsChanged { windows: vec![win(10, 1), win(11, 4)] });
        let v = rail_workspaces(&n, "DP-1");
        assert_eq!(v.iter().map(|w| (w.id, w.idx, w.windows)).collect::<Vec<_>>(), vec![(1, 1, 1), (7, 2, 0), (8, 3, 0), (4, 4, 1), (5, 5, 0)]);
        assert_eq!(v.iter().filter(|w| w.spare).map(|w| w.id).collect::<Vec<_>>(), vec![5]);
    }

    #[test]
    fn canvas_preview_maps_window_rects() {
        let windows = [
            CanvasWindow { id: 1, rect: PlaneRect::new(0.0, 0.0, 1000.0, 500.0), focused: true, pinned: false },
            CanvasWindow { id: 2, rect: PlaneRect::new(1000.0, 500.0, 1000.0, 500.0), focused: false, pinned: false },
        ];
        let r = canvas_preview_rects(&windows, 60.0, 30.0);
        assert_eq!(r.len(), 2);
        assert!(r.iter().all(|(_, m)| m.x >= -1e-6 && m.y >= -1e-6 && m.right() <= 60.0 + 1e-6 && m.bottom() <= 30.0 + 1e-6));
        assert!(r[0].0 && !r[1].0);
        assert!(canvas_preview_rects(&[], 60.0, 30.0).is_empty());
    }
}
