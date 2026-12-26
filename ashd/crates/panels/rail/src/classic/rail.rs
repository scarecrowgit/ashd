//! Left workspace rail (desk-05: `left 0 top 0 width 64`): header cell with the output
//! name, one button per workspace of this output (number, window-count dots, active
//! marker) and the dashed "new workspace" button, which stands for the empty workspace niri keeps
//! at the end.

use std::path::PathBuf;

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, ScrollEvent,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, div, px,
};
use ashd_niri::niri_ipc::Action;
use ashd_shell_core::{apps::app_for_app_id, apps::app_glyph};
use ashd_tokens::metrics::classic;
use ashd_ui::{
    Icon, Theme,
    anim::{EASE_STANDARD, SPRING_WORKSPACE, SpringValue, timing},
    fx::{follow, hover_wash, mix},
    icon,
    presence::Timing,
    theme,
};

use super::geom;
use crate::{RailKind, RailPanel, RailWorkspace, rail_workspaces};

/// The classic rail's own state.
#[derive(Default)]
pub(crate) struct ClassicState {
    /// The y of the active marker (spring 1.0 / 1000 like niri's workspace switch): it slides
    /// from workspace to workspace instead of jumping.
    marker: Option<SpringValue>,
    /// Its height (a fullscreen entry is shorter than a desk button).
    marker_h: Option<SpringValue>,
}

/// The entries the classic rail lists: without the trailing empty desk, unless it is the active one or
/// the only one.
fn listed(mut all: Vec<RailWorkspace>) -> Vec<RailWorkspace> {
    if all.iter().filter(|w| !w.is_fullscreen()).count() > 1 {
        all.retain(|w| !w.spare || w.active);
    }
    all
}

impl RailPanel {
    /// Content of a button (desk-05): number and window-count dots; the active bar is the rail's
    /// sliding marker. `lit` (active or hovered) eases the colours (120 ms).
    fn classic_number(ws: &RailWorkspace, lit: bool, t: &Theme) -> Vec<AnyElement> {
        let (fg, muted, accent) = (t.fg, t.fg_muted, t.accent);
        let (active, windows, idx) = (ws.active, ws.windows, ws.idx);
        let (mono, id) = (t.font_mono.clone(), ws.id);
        let fx = follow(
            gpui::ElementId::NamedInteger("rail-num-fx".into(), id),
            if lit { 1.0 } else { 0.0 },
            Timing::new(timing::SWAP, EASE_STANDARD),
            move |p| {
                let dot = if active { accent } else { mix(muted, fg, p) };
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(geom::BUTTON_INNER_GAP))
                    .text_color(mix(muted, fg, p))
                    .child(
                        div()
                            .font_family(mono)
                            .text_size(px(geom::NUMBER_SIZE))
                            .line_height(px(geom::NUMBER_SIZE * 1.2))
                            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .child(format!("{idx:02}")),
                    )
                    .child(
                        div()
                            .flex()
                            .h(px(geom::DOT))
                            .gap(px(geom::DOT_GAP))
                            .children((0..windows.min(geom::MAX_DOTS)).map(|_| div().size(px(geom::DOT)).bg(dot))),
                    )
            },
        )
        .fade();
        vec![fx.into_any_element()]
    }

    /// Content of a fullscreen workspace's entry: the window's app icon
    /// in a compact row, tied to the desk above by a 1 px elbow. `lit` (active or hovered)
    /// eases the connector and the icon up (120 ms).
    fn classic_fullscreen(ws: &RailWorkspace, icon_path: Option<PathBuf>, glyph: Icon, lit: bool, t: &Theme) -> Vec<AnyElement> {
        let (line, accent, muted, fg, active, id) = (t.line, t.accent, t.fg_muted, t.fg, ws.active, ws.id);
        let fx = follow(
            gpui::ElementId::NamedInteger("rail-fs-fx".into(), id),
            if lit { 1.0 } else { 0.0 },
            Timing::new(timing::SWAP, EASE_STANDARD),
            move |p| {
                let tie = if active { accent } else { mix(line, muted, p) };
                let icon_el: AnyElement = match &icon_path {
                    Some(path) => ashd_ui::theme_icon(path, geom::FS_ICON)
                        .opacity(0.6 + 0.4 * p)
                        .with_fallback(move || icon(glyph, geom::FS_ICON).text_color(mix(muted, fg, p)).into_any_element())
                        .into_any_element(),
                    None => icon(glyph, geom::FS_ICON).text_color(mix(muted, fg, p)).into_any_element(),
                };
                div()
                    .size_full()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    // elbow: down from the desk above, then across to the icon
                    .child(div().absolute().left(px(geom::FS_STEM_X)).top(px(-geom::BUTTON_GAP)).w(px(1.)).h(px(geom::FS_H / 2.0 + geom::BUTTON_GAP)).bg(tie))
                    .child(div().absolute().left(px(geom::FS_STEM_X)).top(px(geom::FS_H / 2.0)).w(px(geom::FS_FOOT)).h(px(1.)).bg(tie))
                    .child(icon_el)
            },
        )
        .fade();
        vec![fx.into_any_element()]
    }

    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let output = self.output(cx);
        let niri = self.ctx.niri.read(cx);
        let workspaces = output.as_deref().map(|o| rail_workspaces(niri, o)).unwrap_or_default();
        // The empty desk niri keeps at the end is the "+" button, not a number.
        let trailing = workspaces.iter().find(|w| w.spare).map(|w| w.id);
        let workspaces = listed(workspaces);
        let hovered = self.hover.read(cx).shown.map(|(id, _)| id);
        let (s2, muted) = (t.surface_2, t.fg_muted);
        let apps = self.ctx.services.apps.state.read(cx).apps.clone();
        let boxes = geom::entry_boxes(&workspaces.iter().map(RailWorkspace::is_fullscreen).collect::<Vec<_>>());

        // The active marker glides to the active entry's slot (and size: a fullscreen
        // entry is shorter than a desk button).
        let marker_target = workspaces.iter().position(|w| w.active).map(|ix| {
            let (top, h) = boxes[ix];
            let inset = if workspaces[ix].is_fullscreen() { geom::FS_BAR_INSET } else { geom::ACTIVE_BAR_INSET };
            (top + inset, h - 2.0 * inset)
        });
        let marker = match (marker_target, self.classic.marker.as_mut(), self.classic.marker_h.as_mut()) {
            (Some((y, h)), Some(m), Some(mh)) => {
                m.set_target(y);
                mh.set_target(h);
                let (at, moving) = m.drawn_now();
                let (hat, hmoving) = mh.drawn_now();
                if moving || hmoving {
                    window.request_animation_frame();
                }
                Some((at, hat))
            }
            (Some((y, h)), _, _) => {
                self.classic.marker = Some(SpringValue::new(y, SPRING_WORKSPACE));
                self.classic.marker_h = Some(SpringValue::new(h, SPRING_WORKSPACE));
                Some((y, h))
            }
            (None, _, _) => None,
        };
        let buttons = workspaces.into_iter().enumerate().map(|(index, ws)| {
            let id = ws.id;
            let top = boxes[index].0;
            let lit = ws.active || hovered == Some(id);
            let held = hovered == Some(id) && !ws.active;
            let content = match &ws.kind {
                RailKind::Fullscreen { app_id, .. } => {
                    let app_id = app_id.clone().unwrap_or_default();
                    let app = app_for_app_id(&apps, &app_id);
                    let path = app.and_then(|a| a.icon_path.clone());
                    Self::classic_fullscreen(&ws, path, app_glyph(app, &app_id), lit, &t)
                }
                RailKind::Desk => Self::classic_number(&ws, lit, &t),
            };
            div()
                .id(("rail-ws", id))
                .relative()
                .w_full()
                .h(px(boxes[index].1))
                .flex_none()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_color(if lit { t.fg } else { t.fg_muted })
                // Lit while its flyout is open (the pointer may be in the flyout): a plate
                // that fades with the flyout, under the hover wash.
                .child(
                    follow(
                        gpui::ElementId::NamedInteger("rail-plate".into(), id),
                        if held { 1.0 } else { 0.0 },
                        Timing::new(timing::SUBMENU_IN, EASE_STANDARD),
                        move |p| div().absolute().top_0().left_0().size_full().bg(mix(gpui::transparent_black(), s2, p)),
                    )
                    .fade(),
                )
                .child(hover_wash(s2, None, px(0.)))
                .children(content)
                .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                    let inside = *inside;
                    this.hover.update(cx, |h, cx| if inside { h.enter_button(id, top, cx) } else { h.leave_button(id, cx) });
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.focus(id, cx);
                    this.hover.update(cx, |h, cx| h.dismiss(cx));
                }))
        });

        // The active marker: a bar on top of the buttons.
        let bar = marker.map(|(y, h)| div().absolute().left_0().top(px(y)).w(px(geom::ACTIVE_BAR_W)).h(px(h.max(0.0))).bg(t.accent));

        let new_ws = div()
            .id("rail-new-workspace")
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
            .child(hover_wash(s2, None, t.radius_control))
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
                    .h(px(classic::RAIL_HEADER_H))
                    .flex_none()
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
                    .right_0()
                    .top(px(geom::BUTTONS_TOP))
                    .flex()
                    .flex_col()
                    .gap(px(geom::BUTTON_GAP))
                    .children(buttons),
            )
            .children(bar)
            .child(div().absolute().left_0().right_0().bottom(px(geom::NEW_BUTTON_BOTTOM)).flex().justify_center().child(new_ws))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desk(idx: u8, windows: usize, active: bool, spare: bool) -> RailWorkspace {
        RailWorkspace { id: idx.into(), idx, name: None, active, windows, spare, kind: RailKind::Desk }
    }

    fn ids(v: Vec<RailWorkspace>) -> Vec<u8> {
        listed(v).iter().map(|w| w.idx).collect()
    }

    #[test]
    fn the_trailing_empty_desk_is_the_plus_button() {
        assert_eq!(ids(vec![desk(1, 2, true, false), desk(2, 1, false, false), desk(3, 0, false, true)]), vec![1, 2]);
        assert_eq!(ids(vec![desk(1, 2, false, false), desk(2, 0, true, true)]), vec![1, 2], "it is the active one");
        assert_eq!(ids(vec![desk(1, 0, false, true)]), vec![1], "it is the only one");
        // an empty one in the middle is listed; a fullscreen window's entry does not count as a desk
        assert_eq!(ids(vec![desk(1, 1, true, false), desk(2, 0, false, false), desk(3, 0, false, true)]), vec![1, 2]);
        let fs = RailWorkspace { kind: RailKind::Fullscreen { origin: 9, app_id: None, title: None }, ..desk(1, 1, true, false) };
        assert_eq!(ids(vec![desk(1, 0, false, true), fs]), vec![1, 1]);
    }
}
