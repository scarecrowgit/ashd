//! The empty workspace (board DeskEmpty): "What goes here?" and five ways to fill it, under the
//! windows and under every popup ([`Placement::Desk`]: a surface of its own on the Bottom layer,
//! created while [`Panel::is_live`]).
//!
//! Per display, while its active workspace is a strip without a window and niri's overview is
//! closed. The keys shown are the real binds (`keybinds.json`); a bind that is missing has no
//! keycap, an app that is not configured no row. The keyboard way is those binds: the block only
//! takes the pointer, inside its rows.
//!
//! Owner: canvas UI.

use std::time::{Duration, Instant};

use gpui::{
    App, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};
use ashd_ipc::{PanelOp, Request};
use ashd_niri::{
    NiriState,
    niri_ipc::{Action, WorkspaceReferenceArg},
};
use ashd_panel_canvas_hud::common::{self, KeyBinds};
use ashd_shell_core::{Panel, PanelContext, PanelId, Placement, config::AppsConfig, hit_area};
use ashd_ui::{
    Icon,
    anim::motion,
    hover_wash, icon,
    kit::{self, KeyTone},
    metrics::radius,
    presence::{Presence, Timing},
    theme,
};

/// The block: 480 wide, in the middle of the output, its top at y 438 of the 1028 px over the bar.
const WIDTH: f32 = 480.0;
const TOP: f32 = 438.0 / 1028.0;
const LIST_GAP: f32 = 24.0;
const ROW_H: f32 = 44.0;
const ROW_GAP: f32 = 14.0;
/// The plate under the pointer reaches this far out of the row on both sides.
const PLATE_OUT: f32 = 12.0;

const FADE: Timing = Timing::new(motion::lumen::POPUP_IN, motion::EASE_MOVE);

/// What a row does.
#[derive(Clone, Debug, PartialEq)]
enum Way {
    Launcher,
    /// Start this app: a desktop id or a command.
    App(String),
    /// niri's overview: drag a window here from there.
    Bring,
}

struct Row {
    name: &'static str,
    icon: Icon,
    /// The title of its bind in `keybinds.json`.
    bind: &'static str,
    way: Way,
}

/// The rows: apps that are not configured are left out.
fn rows(apps: &AppsConfig) -> Vec<Row> {
    let app = |name, icon, bind, id: &Option<String>| {
        id.clone().filter(|id| !id.trim().is_empty()).map(|id| Row { name, icon, bind, way: Way::App(id) })
    };
    [
        Some(Row { name: "Launcher", icon: Icon::Search, bind: "Launcher", way: Way::Launcher }),
        app("Terminal", Icon::AppKitty, "Terminal", &apps.terminal),
        app("Files", Icon::Folder, "File manager", &apps.file_manager),
        app("Browser", Icon::Globe, "Browser", &apps.browser),
        Some(Row { name: "Bring a window here", icon: Icon::Prism, bind: "Overview", way: Way::Bring }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The workspace `output` shows, when it is a strip without a window and in sight. Not a canvas:
/// niri paints its plane over the Bottom layer, and rows nobody sees must not take clicks.
fn empty_workspace(niri: &NiriState, output: Option<&str>) -> Option<u64> {
    if !niri.connected || niri.overview_open {
        return None;
    }
    let ws = common::active_workspace(niri, output)?;
    (!niri.is_canvas(ws.id) && niri.windows_on(ws.id).is_empty()).then_some(ws.id)
}

/// Left and top of the block on an output of `w × h` with a bar `bar_h` high.
fn place(w: f32, h: f32, bar_h: f32) -> (f32, f32) {
    (((w - WIDTH) / 2.0).round(), (TOP * (h - bar_h)).round())
}

pub struct EmptyDeskPanel {
    pub ctx: PanelContext,
    binds: Entity<KeyBinds>,
    /// The empty workspace in sight.
    ws: Option<u64>,
    /// Fades in; it is gone at once, a window takes its place.
    presence: Presence,
}

impl EmptyDeskPanel {
    fn compute(&self, cx: &App) -> Option<u64> {
        let output = self.ctx.shell.display(self.ctx.display.as_ref()?.id, cx)?.output;
        empty_workspace(self.ctx.niri.read(cx), output.as_deref())
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let ws = self.compute(cx);
        if ws == self.ws {
            return;
        }
        let flips = ws.is_some() != self.ws.is_some();
        self.ws = ws;
        if flips {
            self.presence = Presence::entering(FADE, FADE, Instant::now());
            self.ctx.shell.refresh_overlays(cx);
        }
        cx.notify();
    }

    /// Do `way` on this display's workspace: niri starts apps on the focused one, so that one gets
    /// the focus first.
    fn go(&self, way: Way, cx: &mut Context<Self>) {
        let Some(ws) = self.ws else { return };
        let niri = self.ctx.niri_handle.clone();
        cx.spawn(async move |this, cx| {
            let focused = |this: &gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                this.update(cx, |this, cx| this.ctx.niri.read(cx).focused_workspace().is_some_and(|w| w.id == ws))
            };
            if !focused(&this, cx).unwrap_or(true) {
                if let Err(e) = niri.action(Action::FocusWorkspace { reference: WorkspaceReferenceArg::Id(ws) }).await {
                    tracing::warn!("empty desk: focus workspace {ws}: {e}");
                    return;
                }
                // The launcher opens on the display the shell knows as focused: wait for niri to say so.
                for _ in 0..20 {
                    if focused(&this, cx).unwrap_or(true) {
                        break;
                    }
                    cx.background_executor().timer(Duration::from_millis(10)).await;
                }
            }
            let _ = this.update(cx, |this, cx| match &way {
                Way::Launcher => this.ctx.shell.request(Request::Launcher { op: PanelOp::Open, mode: None }, None, cx),
                Way::App(id) => {
                    this.ctx.shell.launch(id, cx);
                }
                Way::Bring => this.ctx.niri_handle.send_action(Action::OpenOverview {}),
            });
        })
        .detach();
    }

    fn row(&self, i: usize, row: Row, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx);
        let keys = self.binds.read(cx).keys_titled(row.bind).map(str::to_string);
        let way = row.way;
        div()
            .id(("empty-desk", i))
            .relative()
            .h(px(ROW_H))
            .flex()
            .flex_none()
            // the hairline at its top counts
            .pt(px(1.))
            .items_center()
            .gap(px(ROW_GAP))
            .cursor_pointer()
            .child(div().absolute().top_0().left_0().right_0().h(px(1.)).bg(t.line))
            .child(
                hover_wash(t.surface_2, None, px(radius::row())).w(px(WIDTH + 2.0 * PLATE_OUT)).left(px(-PLATE_OUT)).top(px(1.)).h(px(ROW_H - 1.0)),
            )
            .child(icon(row.icon, 20.).flex_none().text_color(t.fg))
            .child(kit::body(row.name, cx).flex_1())
            .children(keys.map(|k| kit::keycap(k, KeyTone::Subtle, cx)))
            .on_click(cx.listener(move |this, _, _, cx| this.go(way.clone(), cx)))
    }
}

impl Panel for EmptyDeskPanel {
    const ID: PanelId = PanelId("empty-desk");
    const PLACEMENT: Placement = Placement::Desk;
    const DESIGNS: &'static [ashd_ui::Design] = &[ashd_ui::Design::Lumen];

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let binds = common::keybinds(cx);
        cx.observe(&ctx.niri, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&binds, |_, _, cx| cx.notify()).detach();
        if let Some(shell) = ctx.shell.entity() {
            // the output's name comes after the display
            cx.observe(&shell, |this, _, cx| this.refresh(cx)).detach();
        }
        let mut this = Self { ctx, binds, ws: None, presence: Presence::entering(FADE, FADE, Instant::now()) };
        this.ws = this.compute(cx);
        this
    }

    fn is_live(&self, _: &App) -> bool {
        self.ws.is_some()
    }
}

impl Render for EmptyDeskPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().size_full().relative();
        let display = self.ctx.display.as_ref().and_then(|d| self.ctx.shell.display(d.id, cx));
        let (Some(_), Some(display)) = (self.ws, display) else { return root };
        let now = Instant::now();
        if self.presence.is_animating(now) {
            window.request_animation_frame();
        }
        let size = display.size();
        let (left, top) = place(size.width.into(), size.height.into(), theme(cx).bar_h.into());
        let rows: Vec<_> = rows(&self.ctx.shell.config(cx).apps).into_iter().enumerate().map(|(i, r)| self.row(i, r, cx)).collect();
        root.child(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(WIDTH))
                .opacity(self.presence.value(now))
                .child(kit::display("What goes here?", cx).whitespace_nowrap())
                .child(div().mt(px(LIST_GAP)).child(hit_area(div().flex().flex_col().children(rows)))),
        )
    }
}

#[cfg(test)]
mod tests {
    use ashd_niri::niri_ipc::{Event, Window, WindowLayout, Workspace, WorkspaceMode};

    use super::*;

    fn ws(id: u64, output: &str, active: bool) -> Workspace {
        Workspace {
            id,
            idx: id as u8,
            name: None,
            output: Some(output.into()),
            is_urgent: false,
            is_active: active,
            is_focused: active && output == "A",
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
                tile_size: (800.0, 600.0),
                window_size: (800, 600),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0.0, 0.0),
                pos_in_canvas: None,
                is_pinned: false,
            },
            focus_timestamp: None,
            hidden_from_workspace_id: None,
        }
    }

    /// Two outputs: A shows workspace 1 (one window), B shows 3 (none).
    fn state() -> NiriState {
        let mut s = NiriState { connected: true, ..Default::default() };
        s.apply(Event::WorkspacesChanged { workspaces: vec![ws(1, "A", true), ws(2, "A", false), ws(3, "B", true)] });
        s.apply(Event::WindowsChanged { windows: vec![win(10, 1)] });
        s
    }

    #[test]
    fn only_where_there_is_no_window() {
        let mut s = state();
        assert_eq!(empty_workspace(&s, Some("A")), None);
        assert_eq!(empty_workspace(&s, Some("B")), Some(3));
        assert_eq!(empty_workspace(&s, None), None, "the focused workspace has one");
        s.overview_open = true;
        assert_eq!(empty_workspace(&s, Some("B")), None, "not in the overview");
        s.overview_open = false;
        if let Some(w) = s.workspaces.get_mut(&3) {
            w.mode = WorkspaceMode::Canvas;
        }
        assert_eq!(empty_workspace(&s, Some("B")), None, "niri paints a canvas over the block");
        if let Some(w) = s.workspaces.get_mut(&3) {
            w.mode = WorkspaceMode::default();
        }
        s.connected = false;
        assert_eq!(empty_workspace(&s, Some("B")), None, "nothing is known");
    }

    /// Board DeskEmpty: 720, 438 at 1920×1080; the Surface is 1664×1109.
    #[test]
    fn where_it_stands() {
        assert_eq!(place(1920.0, 1080.0, 52.0), (720.0, 438.0));
        assert_eq!(place(1664.0, 1109.0, 52.0), (592.0, 450.0));
    }

    #[test]
    fn an_app_nobody_configured_has_no_row() {
        let names = |a: &AppsConfig| rows(a).iter().map(|r| r.name).collect::<Vec<_>>();
        let mut apps = AppsConfig {
            terminal: Some("kitty".into()),
            browser: Some("zen".into()),
            file_manager: Some("ashd fm".into()),
        };
        assert_eq!(names(&apps), ["Launcher", "Terminal", "Files", "Browser", "Bring a window here"]);
        assert_eq!(rows(&apps)[2].way, Way::App("ashd fm".into()));
        apps.browser = None;
        apps.file_manager = Some(" ".into());
        assert_eq!(names(&apps), ["Launcher", "Terminal", "Bring a window here"]);
    }
}
