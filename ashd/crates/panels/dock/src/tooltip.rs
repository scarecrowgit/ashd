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
use ashd_ui::{anim::{self, motion}, kit::{self, KeyTone}};
use gpui::{
    AnimationExt as _, App, Context, DisplayId, Global, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, div, prelude::FluentBuilder as _, px,
};

use crate::geom;

#[derive(Clone, Debug, PartialEq)]
struct Tip {
    text: SharedString,
    key: Option<SharedString>,
    /// The button, output-local.
    anchor: ModalAnchor,
    /// Bumped per tip: restarts the fade-in.
    seq: u64,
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
    ctx: PanelContext,
}

impl DockTooltipPanel {
    fn tip(&self, cx: &App) -> Option<Tip> {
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().size_full().relative();
        let Some(tip) = self.tip(cx) else { return root };
        let Some(display) = self.ctx.display.as_ref().map(|d| d.id) else { return root };
        // The place is as wide as the tip may get; the tip hugs its text in the middle of it.
        let place = self.ctx.shell.passive_place(display, Spot::Over(tip.anchor), geom::TIP_MAX_W, cx);
        root.child(
            place.put(div()).flex().justify_center().child(
                // The kit's box with a text of our own in it: a long title gives way ("…"), the keycap
                // never does. (The kit's is one bare text that cannot shrink.)
                kit::tip("", None, cx)
                    .gap(px(0.))
                    .when(tip.key.is_some(), |d| d.pr(px(10.)))
                    .child(kit::clip(div()).child(tip.text.clone()))
                    .children(tip.key.clone().map(|k| kit::keycap(k, KeyTone::Subtle, cx).ml(px(10.))))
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
}
