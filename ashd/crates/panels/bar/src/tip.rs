//! What a mark of the bar means, in words over it: the kit's tip. The bar's surface is too low for
//! GPUI's own tooltip, so it is a passive panel, as the dock's is; the pointer stays on the bar.

use ashd_shell_core::{ModalAnchor, Panel, PanelContext, PanelId, Placement, ShellHandle, Spot};
use ashd_ui::{anim::{self, motion}, kit};
use gpui::{AnimationExt as _, App, Context, DisplayId, Global, IntoElement, ParentElement as _, Render, Styled as _, Window, div};

/// Room for the longest one.
const MAX_W: f32 = 320.0;

#[derive(Clone, PartialEq)]
struct Tip {
    display: DisplayId,
    text: &'static str,
    /// The mark, output-local.
    over: ModalAnchor,
}

#[derive(Default)]
struct Shown(Option<Tip>);

impl Global for Shown {}

fn set(tip: Option<Tip>, shell: &ShellHandle, cx: &mut App) {
    if cx.default_global::<Shown>().0 != tip {
        cx.default_global::<Shown>().0 = tip;
        shell.refresh_overlays(cx);
    }
}

pub(crate) fn show(display: DisplayId, text: &'static str, over: ModalAnchor, shell: &ShellHandle, cx: &mut App) {
    set(Some(Tip { display, text, over }), shell, cx);
}

pub(crate) fn hide(shell: &ShellHandle, cx: &mut App) {
    set(None, shell, cx);
}

pub struct BarTipPanel {
    ctx: PanelContext,
}

impl BarTipPanel {
    fn tip(&self, cx: &App) -> Option<Tip> {
        let display = self.ctx.display.as_ref()?.id;
        cx.try_global::<Shown>()?.0.clone().filter(|t| t.display == display)
    }
}

impl Panel for BarTipPanel {
    const ID: PanelId = PanelId("bar-tip");
    const PLACEMENT: Placement = Placement::Passive;

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<Shown>(|_, cx| cx.notify()).detach();
        Self { ctx }
    }

    fn is_live(&self, cx: &App) -> bool {
        self.tip(cx).is_some()
    }
}

impl Render for BarTipPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().size_full().relative();
        let Some(tip) = self.tip(cx) else { return root };
        let place = self.ctx.shell.passive_place(tip.display, Spot::Over(tip.over), MAX_W, cx);
        root.child(place.put(div()).flex().justify_center().child(kit::tip(tip.text, None, cx).with_animation(
            tip.text,
            anim::tween(motion::lumen::HOVER, motion::EASE_MOVE),
            |el, p| el.opacity(p),
        )))
    }
}
