//! Left workspace rail (desk-05: `left 0 top 0 width 64`): header cell with the output
//! name, one button per workspace of this output, hover flyout (Rename / Move / Canvas,
//! a passive-overlay panel to add in this crate), new-workspace button.
//!
//! Owner: shell frame. M0: renders the live workspace list from niri and focuses a
//! workspace on click; styling per desk-05 is the owner's job.

use gpui::{Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window, div, px};
use rice_niri::niri_ipc::{Action, WorkspaceReferenceArg};
use rice_shell_core::{Panel, PanelContext, PanelId, Placement, Slot};
use rice_tokens::metrics;
use rice_ui::{label, theme};

#[derive(Default)]
pub struct RailState {
    /// Workspace id under the pointer (drives the flyout).
    pub hovered: Option<u64>,
}

pub struct RailPanel {
    pub ctx: PanelContext,
    pub state: RailState,
}

impl Panel for RailPanel {
    const ID: PanelId = PanelId("rail");
    const PLACEMENT: Placement = Placement::Frame(Slot::Rail);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.niri, |_, _, cx| cx.notify()).detach();
        Self { ctx, state: RailState::default() }
    }
}

impl Render for RailPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let display = self.ctx.display.as_ref().and_then(|d| self.ctx.shell.display(d.id, cx));
        let output = display.as_ref().and_then(|d| d.output.clone());
        let niri = self.ctx.niri.read(cx);
        let workspaces: Vec<(u64, u8, bool)> = match &output {
            Some(o) => niri.workspaces_on(o).iter().map(|w| (w.id, w.idx, w.is_active)).collect(),
            None => Vec::new(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .h(px(metrics::RAIL_HEADER_H))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_b_1()
                    .border_color(t.line)
                    .child(label(output.unwrap_or_else(|| "—".into()), cx)),
            )
            .child(div().flex().flex_col().gap(px(metrics::RAIL_BUTTON_GAP)).pt(px(metrics::RAIL_BUTTONS_TOP - metrics::RAIL_HEADER_H)).children(
                workspaces.into_iter().map(|(id, idx, active)| {
                    let shell = self.ctx.shell.clone();
                    div()
                        .id(("rail-ws", id))
                        .size(px(metrics::RAIL_BUTTON))
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(if active { t.accent } else { t.line })
                        .rounded(t.radius_control)
                        .font_family(t.font_mono.clone())
                        .text_size(px(12.))
                        .text_color(if active { t.fg } else { t.fg_muted })
                        .cursor_pointer()
                        .child(format!("{idx:02}"))
                        .on_click(move |_, _, cx| {
                            shell.niri_action(Action::FocusWorkspace { reference: WorkspaceReferenceArg::Id(id) }, cx)
                        })
                }),
            ))
    }
}
