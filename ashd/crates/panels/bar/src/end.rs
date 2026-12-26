//! The bar's right end (kit/mock Bar.png, BarStates.png): a running recording (click: stop), the
//! column map with "2/3", strip | canvas, the scratchpad with the number of hidden windows, the
//! session menu.
//!
//! On a canvas there are no columns: the zoom stands alone. On an empty workspace it says "empty".
//! On a fullscreen workspace (ashd niri fork) there is one button, pressed: it leaves fullscreen.

use std::{sync::Arc, time::Duration};

use gpui::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::*, px,
};
use ashd_ipc::{PanelOp, Request, ScratchOp};
use ashd_niri::{
    LiveViews, NiriState,
    niri_ipc::{Action, WorkspaceMode, WorkspaceReferenceArg},
};
use ashd_shell_core::{
    Panel, PanelContext, PanelId, Placement, Slot, bridge,
    frame::{self, BarFit},
    recording::{self, RecordingState},
};
use ashd_tokens::metrics::{bar, radius};
use ashd_ui::{Design, Icon, Theme, anim::motion, follow, icon, mix, open_line, presence::Timing, theme};

use crate::{
    BoundsStore, FADE,
    classic::ClassicEnd,
    colmap::{self, HeaderColumn},
    control, geom, ids, is_open, lights, num, num_width,
};

/// What the active workspace of this output is.
#[derive(Clone, Debug, PartialEq)]
enum View {
    /// The columns of the strip, and the width a full one has. No columns and `floating`: only
    /// floating windows, which the map does not know.
    Strip { columns: Vec<HeaderColumn>, area_w: f64, floating: bool },
    /// Percent, when niri has said.
    Canvas { zoom: Option<u32> },
    /// The window that covers the output.
    Fullscreen { window: Option<u64> },
}

/// Everything of niri the end group shows; it redraws when this changes and not before (a view
/// that moves tells once per frame).
#[derive(Clone, Debug, PartialEq)]
struct Model {
    workspace: u64,
    view: View,
}

pub struct BarEndPanel {
    pub ctx: PanelContext,
    views: Entity<Arc<LiveViews>>,
    recording: Entity<RecordingState>,
    model: Option<Model>,
    /// Windows on niri's hidden workspace.
    hidden: usize,
    pub(crate) bounds: BoundsStore,
    pub(crate) classic: ClassicEnd,
}

/// Windows on a hidden workspace: what the scratchpad lists.
pub fn hidden_windows(niri: &NiriState) -> usize {
    niri.windows.values().filter(|w| w.workspace_id.and_then(|id| niri.workspaces.get(&id)).is_some_and(|ws| ws.is_hidden)).count()
}

/// "2/3", "empty", "62%"; `None` when there is nothing true to say.
fn count_label(view: &View) -> Option<String> {
    match view {
        View::Strip { columns, floating, .. } if columns.is_empty() => (!floating).then(|| "empty".into()),
        View::Strip { columns, .. } => {
            let n = columns.len();
            Some(columns.iter().position(|c| c.focused).map_or_else(|| n.to_string(), |at| format!("{}/{n}", at + 1)))
        }
        View::Canvas { zoom } => zoom.map(|z| format!("{z}%")),
        View::Fullscreen { .. } => None,
    }
}

/// `00:14`, `12:03`, `1:02:09`: as wide from the first second to the last minute.
fn rec_clock(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

/// Room for the map's cells: from the dock to the end of the bar, less `others` (everything else
/// in the group). Reckoned with the dock where it stands without the group, or a wide map would
/// push it away and get more room for that.
fn map_room(fit: Option<BarFit>, others: f32) -> f32 {
    let Some(f) = fit else { return colmap::MAP_FULL * 3.0 };
    let dock_right = frame::dock_left(f.width, f.status, f.dock, 0.0) + f.dock;
    (f.width - dock_right - bar::DOCK_ROOM - others).max(0.0)
}

impl BarEndPanel {
    fn compute(&self, cx: &App) -> Option<Model> {
        let niri = self.ctx.niri.read(cx);
        if !niri.connected {
            return None;
        }
        let info = self.ctx.display.as_ref().and_then(|d| self.ctx.shell.display(d.id, cx));
        let ws = match info.as_ref().and_then(|d| d.output.as_deref()) {
            Some(o) => niri.active_workspace(o),
            None => niri.focused_workspace(),
        }?;
        let live = self.views.read(cx);
        let view = if ashd_niri::is_fullscreen_workspace(ws) {
            View::Fullscreen { window: niri.fullscreen_window(ws.id).map(|w| w.id) }
        } else if niri.is_canvas(ws.id) {
            let v = live.canvas(ws.id).or_else(|| niri.canvas_view(ws.id));
            View::Canvas { zoom: v.map(|v| (v.zoom * 100.0).round().max(0.0) as u32) }
        } else {
            let strip = niri.strip(ws.id);
            let rail_w = f64::from(f32::from(theme(cx).rail_w));
            let v = live.strip(ws.id).or_else(|| niri.strip_view(ws.id));
            let area_w = v
                .map(|v| v.working_area_width)
                .filter(|w| *w > 1.0)
                .or_else(|| info.as_ref().map(|d| f64::from(f32::from(d.size().width)) - rail_w))
                .unwrap_or(1.0);
            // (right after a column came or went the two do not match yet)
            let xs = v.filter(|v| v.column_xs.len() == strip.columns.len());
            let columns = strip
                .columns
                .iter()
                .enumerate()
                .filter_map(|(i, c)| {
                    let seen = xs.is_some_and(|v| colmap::column_seen(v.column_xs[i], c.width, v.view_offset + rail_w, area_w));
                    Some(HeaderColumn { first_window: *c.windows.first()?, width: c.width, focused: c.focused, seen })
                })
                .collect();
            View::Strip { columns, area_w, floating: !strip.floating.is_empty() }
        };
        Some(Model { workspace: ws.id, view })
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let (model, hidden) = (self.compute(cx), hidden_windows(self.ctx.niri.read(cx)));
        let changed = model != self.model || hidden != self.hidden;
        (self.model, self.hidden) = (model, hidden);
        match theme(cx).design {
            Design::Classic => self.classic_refresh(cx),
            Design::Lumen if changed => cx.notify(),
            Design::Lumen => {}
        }
    }

    /// Set this display's workspace to `mode` (`set-workspace-mode` acts on the focused
    /// workspace: focus it first when it is not).
    pub(crate) fn set_mode(&self, canvas: bool, cx: &mut App) {
        let Some(m) = &self.model else { return };
        if matches!(m.view, View::Canvas { .. }) == canvas {
            return;
        }
        let id = m.workspace;
        let focused = self.ctx.niri.read(cx).workspaces.get(&id).is_some_and(|w| w.is_focused);
        let mode = if canvas { WorkspaceMode::Canvas } else { WorkspaceMode::Strip };
        let handle = self.ctx.niri_handle.clone();
        cx.spawn(async move |_| {
            if !focused && handle.action(Action::FocusWorkspace { reference: WorkspaceReferenceArg::Id(id) }).await.is_err() {
                return;
            }
            // Fire-and-forget: ashd-niri logs a failure.
            handle.send_action(Action::SetWorkspaceMode { mode });
        })
        .detach();
    }

    /// One cell of the map. The whole height of the bar takes the click: a cell is 12 px high
    /// and may be 2 wide.
    fn cell(&self, i: usize, c: &HeaderColumn, w: f32, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = c.first_window;
        let (off, seen, light) = (t.line_2, t.subtle, t.light());
        let (is_seen, focused) = (if c.seen { 1. } else { 0. }, if c.focused { 1. } else { 0. });
        let on_click = cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
            this.ctx.shell.niri_action(Action::FocusWindow { id }, cx);
        });
        // A resized column glides, the fill fades from column to column.
        follow(("bar-col-w", i), w, Timing::new(motion::lumen::BASE, motion::EASE_MOVE), move |w| {
            div().id(("bar-col", i)).flex_none().w(px(w)).h(px(geom::BUTTON_H)).pt(px(1.)).flex().items_center().cursor_pointer().on_click(on_click).child(
                follow("seen", is_seen, FADE, move |s| {
                    follow("focused", focused, FADE, move |f| {
                        div()
                            .size_full()
                            .h(px(colmap::CELL_H))
                            .border_1()
                            .border_color(mix(mix(off, seen, s), light, f))
                            .bg(mix(gpui::transparent_black(), light, f))
                    })
                    .fade()
                })
                .fade(),
            )
        })
    }

    /// A button of the mode switch: 34×30 to the eye, a plate while pressed; to the pointer as high
    /// as the bar, like every control.
    fn mode(id: &'static str, ic: Icon, pressed: bool, t: &Theme) -> Stateful<gpui::Div> {
        let plate = t.line;
        control(id).child(lights(pressed, t.fg_muted, t, move |c| {
            div()
                .relative()
                .w(px(geom::MODE_W))
                .h(px(geom::MODE_H))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    follow("plate", if pressed { 1. } else { 0. }, FADE, move |p| {
                        div().absolute().top_0().left_0().size_full().rounded(px(radius::row())).bg(mix(gpui::transparent_black(), plate, p))
                    })
                    .fade(),
                )
                .child(icon(ic, geom::END_ICON).text_color(c))
        }))
    }
}

impl Panel for BarEndPanel {
    const ID: PanelId = PanelId("bar-end");
    const PLACEMENT: Placement = Placement::Frame(Slot::BarEnd);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let views = cx.new(|_| Arc::<LiveViews>::default());
        bridge(ctx.niri_handle.subscribe_views(), views.clone(), cx);
        cx.observe(&ctx.niri, |this: &mut Self, _, cx| this.refresh(cx)).detach();
        cx.observe(&views, |this, _, cx| this.refresh(cx)).detach();
        let recording = recording::state(cx);
        // (the classic row has no recording item: the capture's own frame says it)
        cx.observe(&recording, |_, _, cx| {
            if theme(cx).design == Design::Lumen {
                cx.notify();
            }
        })
        .detach();
        if let Some(shell) = ctx.shell.entity() {
            cx.observe(&shell, |this, _, cx| {
                // (the output's name arrives after the surface exists)
                this.refresh(cx);
                cx.notify();
            })
            .detach();
        }
        let bounds = BoundsStore::new(&ctx);
        let mut this = Self { ctx, views, recording, model: None, hidden: 0, bounds, classic: ClassicEnd::default() };
        this.refresh(cx);
        this
    }

    fn on_design(&mut self, _design: Design, _window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.refresh(cx);
        cx.notify();
    }
}

impl Render for BarEndPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl BarEndPanel {
    pub(crate) fn render_lumen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let view = self.model.as_ref().map(|m| m.view.clone());
        let nw = |s: &str| num_width(s, &t, window);

        // ── texts and the room they leave to the map ──
        let rec = self.recording.read(cx).current.as_ref().map(|r| (rec_clock(r.started.elapsed()), r.stopping));
        let count = view.as_ref().and_then(count_label);
        let hidden = (self.hidden > 0).then(|| self.hidden.to_string());
        let fullscreen = matches!(view, Some(View::Fullscreen { .. }));
        let others = rec.as_ref().map_or(0.0, |(s, _)| geom::REC_DOT + geom::ICON_GAP + nw(s) + bar::END_GAP)
            + count.as_ref().map_or(0.0, |s| geom::MAP_COUNT_GAP + nw(s) + bar::END_GAP)
            + if fullscreen { geom::MODE_W } else { 2.0 * geom::MODE_W + geom::MODE_GAP }
            + bar::END_GAP
            + geom::END_ICON
            + hidden.as_ref().map_or(0.0, |s| geom::ICON_GAP + nw(s))
            + bar::END_GAP
            + geom::SESSION_W
            + bar::END_PAD;

        // ── recording: a white dot and the time, everywhere until it stops ──
        let rec = rec.map(|(clock, stopping)| {
            control("bar-recording")
                .pt(px(1.))
                .gap(px(geom::ICON_GAP))
                .child(div().flex_none().size(px(geom::REC_DOT)).rounded_full().bg(t.light()))
                .child(num(clock, t.strong, &t))
                .when(stopping, |d| d.opacity(0.5).cursor_default())
                .when(!stopping, |d| d.on_click(cx.listener(|this, _, _, cx| recording::stop(&this.ctx.shell, cx))))
        });

        // ── the column map and the count ──
        let cells = match &view {
            Some(View::Strip { columns, area_w, .. }) => {
                let fit = self.ctx.display.as_ref().and_then(|d| frame::bar_fit(d.id, cx));
                let widths = colmap::bar_widths(columns, *area_w, map_room(fit, others));
                columns.iter().zip(widths).enumerate().map(|(i, (c, w))| self.cell(i, c, w, &t, cx).into_any_element()).collect()
            }
            _ => Vec::new(),
        };
        let map = count.map(|count| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(geom::MAP_COUNT_GAP))
                .when(!cells.is_empty(), |d| d.child(div().flex().flex_none().gap(px(colmap::CELL_GAP)).children(cells)))
                .child(num(count, t.fg_muted, &t).mt(px(1.)))
        });

        // ── strip | canvas: this display's workspace mode (a stock niri always says strip) ──
        let modes = div().h_full().flex().flex_none().gap(px(geom::MODE_GAP));
        let modes = match &view {
            Some(View::Fullscreen { window }) => {
                let window = *window;
                modes.child(Self::mode("bar-mode-fullscreen", Icon::Fullscreen, true, &t).on_click(cx.listener(move |this, _, _, _| {
                    this.ctx.niri_handle.send_action(Action::FullscreenWindow { id: window });
                })))
            }
            _ => {
                let canvas = matches!(view, Some(View::Canvas { .. }));
                modes
                    .child(Self::mode("bar-mode-scroll", Icon::MODE_STRIP, !canvas, &t).on_click(cx.listener(|this, _, _, cx| this.set_mode(false, cx))))
                    .child(Self::mode("bar-mode-canvas", Icon::MODE_CANVAS, canvas, &t).on_click(cx.listener(|this, _, _, cx| this.set_mode(true, cx))))
            }
        };

        // ── scratchpad ──
        let scratch_open = self.ctx.shell.entity().is_some_and(|s| s.read(cx).scratch_visible);
        let scratch = {
            let tt = t.clone();
            control("bar-scratchpad")
                .child(lights(scratch_open, t.fg_muted, &t, move |c| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(geom::ICON_GAP))
                        .child(icon(Icon::Scratchpad, geom::END_ICON).text_color(c))
                        .children(hidden.map(|n| num(n, tt.fg, &tt)))
                }))
                .child(open_line(scratch_open, cx))
                .on_click(cx.listener(|this, _, _, cx| this.ctx.shell.request(Request::Scratch(ScratchOp::Toggle), None, cx)))
        };

        // ── session ──
        let session_open = is_open(ids::SESSION, &self.ctx, cx);
        // The bar's padding on the right is the button's: a pointer thrown into the corner is on it. The
        // line and the popup's anchor go by the 40 px of the board.
        let session = control("bar-session")
            .child(lights(session_open, t.fg_muted, &t, move |c| {
                div()
                    .w(px(geom::SESSION_W + bar::END_PAD))
                    .pr(px(bar::END_PAD))
                    .flex()
                    .justify_center()
                    .child(icon(Icon::Power, geom::END_ICON).text_color(c))
            }))
            .child(
                div()
                    .id("bar-session-box")
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(geom::SESSION_W))
                    .h_full()
                    .child(open_line(session_open, cx))
                    .child(self.bounds.track("session")),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                let anchor = this.bounds.anchor("session", &this.ctx, cx);
                this.ctx.shell.request(Request::Session { op: PanelOp::Toggle }, anchor, cx);
            }));

        div()
            .h_full()
            .flex()
            .items_center()
            .gap(px(bar::END_GAP))
            .children(rec)
            .children(map)
            .child(modes)
            .child(scratch)
            .child(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(focused: bool) -> HeaderColumn {
        HeaderColumn { first_window: 1, width: 600.0, focused, seen: true }
    }

    fn strip(columns: Vec<HeaderColumn>, floating: bool) -> View {
        View::Strip { columns, area_w: 1856.0, floating }
    }

    #[test]
    fn the_count_says_what_the_boards_say() {
        // Bar.png "2/3", Main "empty", BarStates.png "62%"
        assert_eq!(count_label(&strip(vec![col(false), col(true), col(false)], false)).as_deref(), Some("2/3"));
        assert_eq!(count_label(&strip(vec![], false)).as_deref(), Some("empty"));
        assert_eq!(count_label(&View::Canvas { zoom: Some(62) }).as_deref(), Some("62%"));
        // a floating window has the focus: how many there are; only floating windows: not "empty"
        assert_eq!(count_label(&strip(vec![col(false), col(false)], true)).as_deref(), Some("2"));
        assert_eq!(count_label(&strip(vec![], true)), None);
        assert_eq!(count_label(&View::Fullscreen { window: None }), None);
    }

    #[test]
    fn every_button_takes_the_pointer_down_to_the_edge_of_the_screen() {
        // 1 px of hairline and 51 of button are the 52 of the bar
        assert_eq!(geom::BUTTON_H + 1.0, ashd_tokens::tokens(ashd_tokens::ThemeName::Lumen).shape.dock_height);
        let t = Theme::get(ashd_tokens::ThemeName::Lumen);
        for mut b in [control("any"), BarEndPanel::mode("mode", Icon::MODE_STRIP, true, &t), BarEndPanel::mode("mode", Icon::MODE_CANVAS, false, &t)] {
            assert_eq!(b.style().size.height, Some(px(geom::BUTTON_H).into()));
        }
    }

    #[test]
    fn recording_clock() {
        assert_eq!([14, 723, 3729].map(|s| rec_clock(Duration::from_secs(s))), ["00:14", "12:03", "1:02:09"]);
    }

    #[test]
    fn the_map_stays_clear_of_the_dock() {
        // Bar.png: the dock ends at 1222 on 1920
        let fit = BarFit { width: 1920.0, status: 602.0, dock: 523.0, end: 360.0, dock_left: 699.0 };
        assert_eq!(map_room(Some(fit), 240.0), 1920.0 - 1222.0 - 24.0 - 240.0);
        // the Surface with a wide status block: the dock starts after it
        let fit = BarFit { width: 1664.0, status: 605.0, dock_left: 560.0, ..fit };
        assert_eq!(map_room(Some(fit), 240.0), 1664.0 - (629.0 + 523.0) - 24.0 - 240.0);
        assert_eq!(map_room(Some(fit), 900.0), 0.0);
        // thirty columns still fit there
        assert_eq!(colmap::bar_widths(&vec![col(false); 30], 1600.0, map_room(Some(fit), 240.0)).len(), 30);
    }
}
