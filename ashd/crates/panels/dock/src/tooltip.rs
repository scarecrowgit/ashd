//! The dock button's tooltip (`DockPeek.dc.html`, "Hover"), for an app with no window or one:
//! its name (and the title of its one window) and the key that starts it ([`crate::binds`]), in
//! the kit's tip, centred over the button at the popups' height. It never takes the light.
//!
//! The bar surface is only `bar_h` tall, so a GPUI tooltip of the button would be cut off;
//! the tooltip is a passive overlay panel instead (click-through: it marks no `hit_area`, so
//! the pointer stays on the bar and the button keeps its hover). The dock sets the tip of its
//! display in a global and asks the shell to refresh the passive overlays.

use std::collections::HashMap;

use ashd_shell_core::{ModalAnchor, Panel, PanelContext, PanelId, Placement, ShellHandle, Spot};
use ashd_ui::{anim::{self, motion}, kit};
use gpui::{
    AnimationExt as _, App, Context, DisplayId, Global, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, div, px,
};

use crate::geom;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tip {
    pub(crate) text: SharedString,
    key: Option<SharedString>,
    /// The button, output-local.
    pub(crate) anchor: ModalAnchor,
    /// Bumped per tip: restarts the fade-in.
    pub(crate) seq: u64,
}

impl Tip {
    /// The same tip (place, key, fade) with another text; `None` when it says that already.
    fn corrected(mut self, text: String) -> Option<Self> {
        (self.text.as_ref() != text).then(|| {
            self.text = text.into();
            self
        })
    }
}

#[derive(Default)]
struct Tips {
    by_display: HashMap<DisplayId, Tip>,
    seq: u64,
}

impl Global for Tips {}

/// Show `text` (and the keycap `key`) above `anchor` on `display`.
pub fn show(
    display: DisplayId,
    text: impl Into<SharedString>,
    key: Option<String>,
    anchor: ModalAnchor,
    shell: &ShellHandle,
    cx: &mut App,
) {
    let tips = cx.default_global::<Tips>();
    tips.seq += 1;
    let seq = tips.seq;
    tips.by_display.insert(display, Tip { text: text.into(), key: key.map(Into::into), anchor, seq });
    shell.refresh_overlays(cx);
}

pub fn is_shown(display: DisplayId, cx: &App) -> bool {
    cx.try_global::<Tips>().is_some_and(|t| t.by_display.contains_key(&display))
}

/// Change what the tooltip of `display` says, in its place and without a new fade.
pub fn retext(display: DisplayId, text: String, cx: &mut App) {
    let now = cx.try_global::<Tips>().and_then(|t| t.by_display.get(&display)).cloned();
    if let Some(tip) = now.and_then(|t| t.corrected(text)) {
        cx.default_global::<Tips>().by_display.insert(display, tip);
    }
}

/// Hide the tooltip of `display` (if any).
pub fn hide(display: DisplayId, shell: &ShellHandle, cx: &mut App) {
    let had = cx.try_global::<Tips>().is_some_and(|t| t.by_display.contains_key(&display));
    if had {
        cx.default_global::<Tips>().by_display.remove(&display);
        shell.refresh_overlays(cx);
    }
}

/// The tooltip text of an app button: the app's name, `name · title` for one window.
pub fn text(name: &str, title: Option<&str>) -> String {
    match title.map(str::trim).filter(|t| !t.is_empty() && *t != name) {
        Some(t) => {
            let t: String = if t.chars().count() > geom::TIP_TITLE_MAX {
                t.chars().take(geom::TIP_TITLE_MAX - 1).chain(['…']).collect()
            } else {
                t.to_string()
            };
            format!("{name} · {t}")
        }
        None => name.to_string(),
    }
}

/// Passive overlay panel drawing the tooltip of its display.
pub struct DockTooltipPanel {
    pub(crate) ctx: PanelContext,
}

impl DockTooltipPanel {
    pub(crate) fn tip(&self, cx: &App) -> Option<Tip> {
        let display = self.ctx.display.as_ref()?.id;
        cx.try_global::<Tips>()?.by_display.get(&display).cloned()
    }
}

impl Panel for DockTooltipPanel {
    const ID: PanelId = PanelId("dock-tooltip");
    const PLACEMENT: Placement = Placement::Passive;

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<Tips>(|_, cx| cx.notify()).detach();
        Self { ctx }
    }

    fn is_live(&self, cx: &App) -> bool {
        self.tip(cx).is_some()
    }
}

impl Render for DockTooltipPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl DockTooltipPanel {
    pub(crate) fn render_lumen(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = div().size_full().relative();
        let Some(tip) = self.tip(cx) else { return root };
        let Some(display) = self.ctx.display.as_ref().map(|d| d.id) else { return root };
        // The place is as wide as the tip may get; the tip hugs its text in the middle of it.
        let place = self.ctx.shell.passive_place(display, Spot::Over(tip.anchor), geom::TIP_MAX_W, cx);
        root.child(
            place.put(div()).flex().justify_center().child(
                kit::tip(tip.text.clone(), tip.key.clone(), cx)
                    .max_w(px(geom::TIP_MAX_W))
                    .overflow_hidden()
                    .with_animation(
                        gpui::ElementId::NamedInteger("dock-tip".into(), tip.seq),
                        anim::tween(motion::lumen::HOVER, motion::EASE_MOVE),
                        |el, p| el.opacity(p),
                    ),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_is_the_name_and_the_title_of_a_single_window() {
        assert_eq!(text("Obsidian", None), "Obsidian");
        assert_eq!(text("Obsidian", Some("  ")), "Obsidian");
        assert_eq!(text("Obsidian", Some("Obsidian")), "Obsidian");
        assert_eq!(text("kitty", Some("~/dots — zsh")), "kitty · ~/dots — zsh");
        let long = "x".repeat(200);
        assert_eq!(text("a", Some(&long)).chars().count(), "a · ".chars().count() + geom::TIP_TITLE_MAX);
    }

    /// Retest T1: the title of a window that was closed stayed up while the pointer rested.
    #[test]
    fn a_tooltip_that_is_up_can_be_corrected() {
        let tip = Tip { text: "kitty · build".into(), key: Some("Super+Return".into()), anchor: ModalAnchor::default(), seq: 7 };
        assert_eq!(tip.clone().corrected("kitty · build".into()), None, "nothing to redraw");
        assert_eq!(tip.clone().corrected("kitty".into()), Some(Tip { text: "kitty".into(), ..tip }), "the same tip, no new fade");
    }
}
