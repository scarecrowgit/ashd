//! Left workspace rail (desk-05: `left 0 top 0 width 64`): header cell with the output
//! name, one button per workspace of this output (number, window-count dots, active
//! marker), the dashed "new workspace" button, and the hover flyout.
//!
//! Panels exported (register all three in `rice-shell`):
//! - [`RailPanel`] — `Frame(Rail)`: the column itself. Click focuses a workspace, the
//!   wheel switches, the bottom button focuses the trailing empty workspace.
//! - [`RailFlyoutPanel`] — `Passive`: the workspace flyout (title, column strip, window
//!   list, Rename / Move / Canvas) next to the hovered button.
//! - [`RailRenamePanel`] — `Modal`: the inline rename field (needs the keyboard, which a
//!   passive overlay never gets) → niri `SetWorkspaceName`.
//!
//! Owner: shell frame.

mod flyout;
pub mod geom;
mod hover;
mod rename;

use gpui::{
    Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render, ScrollDelta,
    ScrollEvent, StatefulInteractiveElement as _, Styled as _, Window, div, prelude::*, px,
};
pub use flyout::RailFlyoutPanel;
use hover::RailHover;
pub use rename::RailRenamePanel;
use rice_niri::{
    NiriState,
    niri_ipc::{Action, WorkspaceReferenceArg},
};
use rice_shell_core::{Panel, PanelContext, PanelId, Placement, Slot};
use rice_tokens::metrics;
use rice_ui::{Icon, icon, theme};

/// One row of the rail, derived from niri state.
#[derive(Clone, Debug, PartialEq)]
pub struct RailWorkspace {
    pub id: u64,
    pub idx: u8,
    pub name: Option<String>,
    pub active: bool,
    pub windows: usize,
}

/// The workspaces shown for `output`: niri's list in order, minus the trailing empty
/// workspace niri always keeps (that one is the "new workspace" button) unless it is the
/// active one.
pub fn rail_workspaces(niri: &NiriState, output: &str) -> Vec<RailWorkspace> {
    let mut v: Vec<RailWorkspace> = niri
        .workspaces_on(output)
        .into_iter()
        .map(|w| RailWorkspace {
            id: w.id,
            idx: w.idx,
            name: w.name.clone(),
            active: w.is_active,
            windows: niri.windows.values().filter(|win| win.workspace_id == Some(w.id)).count(),
        })
        .collect();
    if v.len() > 1 && v.last().is_some_and(|w| w.windows == 0 && !w.active && w.name.is_none()) {
        v.pop();
    }
    v
}

/// The workspace the "new workspace" button focuses: the trailing empty one.
pub fn trailing_empty(niri: &NiriState, output: &str) -> Option<u64> {
    let all = niri.workspaces_on(output);
    let last = all.last()?;
    let empty = !niri.windows.values().any(|w| w.workspace_id == Some(last.id));
    empty.then_some(last.id)
}

/// Workspace `steps` away from the active one on `output` (clamped), for the wheel.
pub fn neighbour(niri: &NiriState, output: &str, steps: i32) -> Option<u64> {
    let all = niri.workspaces_on(output);
    let cur = all.iter().position(|w| w.is_active)? as i32;
    let to = (cur + steps).clamp(0, all.len() as i32 - 1) as usize;
    (to as i32 != cur).then(|| all[to].id)
}

/// "02 · code" — index and name as in the flyout title.
pub fn workspace_title(idx: u8, name: Option<&str>) -> String {
    match name {
        Some(n) if !n.is_empty() => format!("{idx:02} · {n}"),
        _ => format!("{idx:02}"),
    }
}

pub struct RailState {
    /// Smooth-scroll accumulator (pixels), for touchpads.
    pub scroll_acc: f32,
}

pub struct RailPanel {
    pub ctx: PanelContext,
    pub state: RailState,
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
        // The output name arrives from niri after the surface exists.
        if let Some(shell) = ctx.shell.entity() {
            cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        }
        Self { ctx, state: RailState { scroll_acc: 0.0 }, hover }
    }
}

impl Render for RailPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let output = self.output(cx);
        let niri = self.ctx.niri.read(cx);
        let workspaces = output.as_deref().map(|o| rail_workspaces(niri, o)).unwrap_or_default();
        let trailing = output.as_deref().and_then(|o| trailing_empty(niri, o));
        let hovered = self.hover.read(cx).shown.map(|(id, _)| id);
        let (s2, muted) = (t.surface_2, t.fg_muted);

        let buttons = workspaces.into_iter().enumerate().map(|(index, ws)| {
            let id = ws.id;
            let lit = ws.active || hovered == Some(id);
            let dot = if ws.active { t.accent } else { t.fg_muted };
            div()
                .id(("rail-ws", id))
                .relative()
                .w(t.rail_w)
                .h(px(geom::BUTTON_H))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(geom::BUTTON_INNER_GAP))
                .cursor_pointer()
                .text_color(if lit { t.fg } else { t.fg_muted })
                .when(hovered == Some(id) && !ws.active, |d| d.bg(s2))
                .hover(move |s| s.bg(s2))
                .when(ws.active, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(geom::ACTIVE_BAR_INSET))
                            .bottom(px(geom::ACTIVE_BAR_INSET))
                            .w(px(geom::ACTIVE_BAR_W))
                            .bg(t.accent),
                    )
                })
                .child(
                    div()
                        .font_family(t.font_mono.clone())
                        .text_size(px(geom::NUMBER_SIZE))
                        .line_height(px(geom::NUMBER_SIZE * 1.2))
                        .font_weight(if ws.active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                        .child(format!("{:02}", ws.idx)),
                )
                .child(
                    div()
                        .flex()
                        .h(px(geom::DOT))
                        .gap(px(geom::DOT_GAP))
                        .children((0..ws.windows.min(geom::MAX_DOTS)).map(|_| div().size(px(geom::DOT)).bg(dot))),
                )
                .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                    let inside = *inside;
                    this.hover.update(cx, |h, cx| if inside { h.enter_button(id, index, cx) } else { h.leave_rail(cx) });
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.focus(id, cx);
                    this.hover.update(cx, |h, cx| h.dismiss(cx));
                }))
        });

        let new_ws = div()
            .id("rail-new-workspace")
            .absolute()
            .bottom(px(geom::NEW_BUTTON_BOTTOM))
            .left((t.rail_w - px(geom::NEW_BUTTON)) / 2.)
            .size(px(geom::NEW_BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .border_dashed()
            .border_color(t.line)
            .rounded(t.radius_control)
            .text_color(muted)
            .cursor_pointer()
            .hover(move |s| s.bg(s2))
            .child(icon(Icon::Plus, geom::NEW_ICON).text_color(muted))
            .on_click(cx.listener(move |this, _, _, cx| match trailing {
                Some(id) => this.focus(id, cx),
                // Config without an empty trailing workspace: go one past the last.
                None => this.ctx.shell.niri_action(Action::FocusWorkspaceDown {}, cx),
            }));

        div()
            .id("rail")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| this.on_scroll(ev, cx)))
            .child(
                div()
                    .h(px(metrics::RAIL_HEADER_H))
                    .flex_none()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_b_1()
                    .border_color(t.line)
                    .font_family(t.font_mono.clone())
                    .text_size(px(geom::HEADER_SIZE))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.fg)
                    .child(output.unwrap_or_else(|| "—".into())),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(geom::BUTTONS_TOP))
                    .flex()
                    .flex_col()
                    .gap(px(geom::BUTTON_GAP))
                    .children(buttons),
            )
            .child(new_ws)
    }
}

#[cfg(test)]
mod tests {
    use rice_niri::niri_ipc::{Event, Window, WindowLayout, Workspace};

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
            },
            focus_timestamp: None,
        }
    }

    #[test]
    fn trailing_empty_is_hidden_and_targeted() {
        let mut n = NiriState::default();
        n.apply(Event::WorkspacesChanged { workspaces: vec![ws(1, 1, true), ws(2, 2, false), ws(3, 3, false)] });
        n.apply(Event::WindowsChanged { windows: vec![win(10, 1), win(11, 1), win(12, 2)] });
        let v = rail_workspaces(&n, "DP-1");
        assert_eq!(v.iter().map(|w| (w.idx, w.windows)).collect::<Vec<_>>(), vec![(1, 2), (2, 1)]);
        assert_eq!(trailing_empty(&n, "DP-1"), Some(3));
        assert_eq!(neighbour(&n, "DP-1", 1), Some(2));
        assert_eq!(neighbour(&n, "DP-1", -1), None);
        assert_eq!(workspace_title(2, Some("code")), "02 · code");
    }
}
