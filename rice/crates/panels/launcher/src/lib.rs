//! Launcher (det-04, 620px centred, 60 % dim): apps by default; prefix modes
//! `=` calc, `/` files, `>` run, `:` emoji, `!` web (`rice launcher --mode …` pre-fills
//! the prefix). Enter launches through niri (`ctx.shell.spawn`), Escape / outside click
//! closes.
//!
//! Owner: launcher. M0: opens/closes, focuses its input, lists nothing.

use gpui::{AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use rice_ipc::{LauncherMode, PanelOp, Request, Response};
use rice_shell_core::{ModalStyle, Panel, PanelContext, PanelId, Placement};
use rice_tokens::metrics;
use rice_ui::{TextInput, TextInputEvent, label, theme};

pub struct LauncherState {
    pub input: Entity<TextInput>,
    pub mode: Option<LauncherMode>,
    /// Highlighted result row.
    pub selected: usize,
}

pub struct LauncherPanel {
    pub ctx: PanelContext,
    pub state: LauncherState,
}

impl Panel for LauncherPanel {
    const ID: PanelId = PanelId("launcher");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle { scrim: true });

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("Search apps, = calc, / files, > run, : emoji, ! web", cx));
        cx.subscribe(&input, |this: &mut Self, _, ev: &TextInputEvent, cx| match ev {
            TextInputEvent::Cancel => this.ctx.shell.close_modal(cx),
            TextInputEvent::Changed => {
                this.state.selected = 0;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        cx.observe(&ctx.services.apps.state, |_, _, cx| cx.notify()).detach();
        Self { ctx, state: LauncherState { input, mode: None, selected: 0 } }
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        let Request::Launcher { op, mode } = request else { return None };
        let open = self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID);
        self.state.mode = *mode;
        match (op, open) {
            (PanelOp::Open, _) | (PanelOp::Toggle, false) => {
                let prefix = mode.map(|m| m.prefix().to_string()).unwrap_or_default();
                self.state.input.update(cx, |i, cx| i.set_text(prefix, cx));
                self.ctx.shell.open_modal(Self::ID, None, cx)
            }
            (PanelOp::Close, _) | (PanelOp::Toggle, true) => self.ctx.shell.close_modal(cx),
        }
        Some(Response::Ok)
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.input.focus_handle(cx).focus(window, cx);
    }

    fn on_close(&mut self, cx: &mut Context<Self>) {
        self.state.input.update(cx, |i, cx| i.set_text("", cx));
        self.state.selected = 0;
    }
}

impl Render for LauncherPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        div().size_full().flex().justify_center().items_start().child(
            rice_ui::overlay_panel(cx)
                .occlude()
                .mt(px(metrics::LAUNCHER_TOP))
                .w(px(metrics::LAUNCHER_W))
                .h_auto()
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .h(px(metrics::INPUT_H))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .border_1()
                        .border_color(t.accent)
                        .rounded(t.radius_control)
                        .bg(t.surface_2)
                        .text_color(t.fg)
                        .text_size(px(14.))
                        .child(self.state.input.clone()),
                )
                .child(label("apps", cx)),
        )
    }
}
