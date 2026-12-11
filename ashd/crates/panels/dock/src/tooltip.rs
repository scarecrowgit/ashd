//! The dock button's tooltip ("One window: no preview on hover, just the tooltip"): the app
//! name (and the window title when it has one window) in the shared `ashd_ui::tooltip`,
//! centred above the button at the popups' height.
//!
//! The bar surface is only `bar_h` tall, so a GPUI tooltip of the button would be cut off;
//! the tooltip is a passive overlay panel instead (click-through: it marks no `hit_area`, so
//! the pointer stays on the bar and the button keeps its hover). The dock sets the tip of its
//! display in a global and asks the shell to refresh the passive overlays.

use std::collections::HashMap;

use ashd_shell_core::{ModalAnchor, Panel, PanelContext, PanelId, Placement, ShellHandle};
use ashd_tokens::{LayoutVariant, motion, metrics};
use ashd_ui::{anim, theme};
use gpui::{
    AnimationExt as _, App, Context, DisplayId, Global, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, div, px,
};

use crate::geom;

#[derive(Clone, Debug, PartialEq)]
struct Tip {
    text: SharedString,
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

/// Show `text` above `anchor` on `display`.
pub fn show(display: DisplayId, text: impl Into<SharedString>, anchor: ModalAnchor, shell: &ShellHandle, cx: &mut App) {
    let tips = cx.default_global::<Tips>();
    tips.seq += 1;
    let seq = tips.seq;
    tips.by_display.insert(display, Tip { text: text.into(), anchor, seq });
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
        let t = theme(cx).clone();
        let output_w: f32 =
            self.ctx.display.as_ref().and_then(|d| self.ctx.shell.display(d.id, cx)).map_or(1920.0, |d| d.size().width.into());
        let margin = if t.layout == LayoutVariant::Floating { f32::from(t.gap) } else { 0.0 };
        let bottom = f32::from(t.bar_h) + margin + metrics::POPUP_GAP;
        let centre = f32::from(tip.anchor.origin.x + tip.anchor.size.width / 2.0);
        // centred with a flex row as wide as the output (the tooltip hugs its text), kept on it
        let w = geom::TIP_MAX_W.min(output_w - 2.0 * margin);
        let left = (centre - w / 2.0).clamp(margin, (output_w - w - margin).max(margin));
        root.child(
            div().absolute().left(px(left)).bottom(px(bottom)).w(px(w)).flex().justify_center().child(
                ashd_ui::tooltip(tip.text.clone(), None, cx).max_w(px(w)).truncate().with_animation(
                    gpui::ElementId::NamedInteger("dock-tip".into(), tip.seq),
                    anim::tween(motion::timing::TOOLTIP_IN, motion::EASE_STANDARD),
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
