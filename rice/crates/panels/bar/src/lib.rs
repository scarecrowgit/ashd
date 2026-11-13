//! Bottom row (desk-05 `top 1034, 1920 × 46`), two panels:
//!
//! - [`BarPanel`] (`Slot::BarStart`, STATUS_W 560): clock + date, cpu/mem meters, network,
//!   volume, battery, keyboard layout chip, bell. Buttons open popups growing upward:
//!   `ctx.shell.toggle_modal(PanelId("quick-settings"), Some(anchor), cx)` with `anchor`
//!   = the button bounds converted by `DisplayInfo::bar_to_output`.
//! - [`BarEndPanel`] (`Slot::BarEnd`): workspace label ("02 code") + Scroll | Canvas.
//!
//! Owner: shell frame. M0: placeholders with the final structure.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use rice_shell_core::{Panel, PanelContext, PanelId, Placement, Slot};
use rice_tokens::metrics;
use rice_ui::{Icon, icon, label, numeric, theme};

#[derive(Default)]
pub struct BarState {}

pub struct BarPanel {
    pub ctx: PanelContext,
    pub state: BarState,
}

impl Panel for BarPanel {
    const ID: PanelId = PanelId("bar");
    const PLACEMENT: Placement = Placement::Frame(Slot::BarStart);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.services.sysinfo.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.audio.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.niri, |_, _, cx| cx.notify()).detach();
        Self { ctx, state: BarState::default() }
    }
}

impl Render for BarPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let now = chrono::Local::now();
        let sys = self.ctx.services.sysinfo.state.read(cx).clone();
        let layout = self.ctx.niri.read(cx).current_layout().map(|l| l.chars().take(2).collect::<String>().to_uppercase());
        div()
            .size_full()
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(14.))
            .child(numeric(now.format("%H:%M").to_string(), cx))
            .child(label(now.format("%a %d %b").to_string(), cx))
            .child(label("cpu", cx))
            .child(rice_ui::meter(sys.cpu, 36., cx))
            .child(label("mem", cx))
            .child(rice_ui::meter(sys.mem_fraction(), 36., cx))
            .child(icon(Icon::Wifi, metrics::icon_size::STATUS).text_color(t.fg))
            .child(icon(Icon::Volume, metrics::icon_size::STATUS).text_color(t.fg))
            .child(icon(Icon::Battery, metrics::icon_size::STATUS).text_color(t.fg))
            .child(rice_ui::keycap(layout.unwrap_or_else(|| "EN".into()), cx))
    }
}

#[derive(Default)]
pub struct BarEndState {}

pub struct BarEndPanel {
    pub ctx: PanelContext,
    pub state: BarEndState,
}

impl Panel for BarEndPanel {
    const ID: PanelId = PanelId("bar-end");
    const PLACEMENT: Placement = Placement::Frame(Slot::BarEnd);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.niri, |_, _, cx| cx.notify()).detach();
        Self { ctx, state: BarEndState::default() }
    }
}

impl Render for BarEndPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let niri = self.ctx.niri.read(cx);
        let ws = niri
            .focused_workspace()
            .map(|w| format!("{:02} {}", w.idx, w.name.clone().unwrap_or_default()))
            .unwrap_or_default();
        div()
            .h_full()
            .pr(px(metrics::BAR_END_INSET))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(label(ws, cx))
            .child(rice_ui::segmented("mode", ["Scroll", "Canvas"], 0, |_, _, _| {}, cx))
    }
}
