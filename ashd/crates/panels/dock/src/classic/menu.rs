//! The dock's context menu (right click on an app button): "Pin to dock" for a running app
//! that is not pinned, "Unpin from dock" for a pinned one, and for a running app a
//! destructive "Close window" / "Close N windows" that asks every window of the app
//! (hidden scratchpad ones included) to close.
//!
//! A `Modal` popup on the shell's overlay host, like every other popup out of the bar
//! (quick settings, calendar, session): shell-core dismisses it on Escape and on a click
//! outside, fades it in and out, and `Panel::on_close` runs after the exit. The look is the
//! shared menu of `ashd-ui` ([`ashd_ui::menu`] / [`ashd_ui::MenuItem`], sys-04 "Menu",
//! det-02 context menu), placed above the clicked button the way the other popups sit above
//! the bar (`POPUP_GAP`).

use gpui::{
    App, ClickEvent, Context, DisplayId, Global, IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};
use ashd_niri::niri_ipc::Action;
use gpui::prelude::FluentBuilder as _;
use ashd_shell_core::{ModalAnchor, ModalStyle, Panel, PanelContext, PanelId, Placement, ShellHandle, dock_pins};
use ashd_tokens::{LayoutVariant, metrics};
use ashd_ui::{Icon, MenuItem, theme};

/// What the menu is for (set by the dock right before it opens the modal).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuTarget {
    /// The pin identity of the button (`DockItem::key`): a desktop id, else the window app id.
    pub key: String,
    /// The button is pinned now: the entry unpins, else it pins.
    pub pinned: bool,
    /// The display of the dock that was clicked (not necessarily the focused one).
    pub display: Option<DisplayId>,
    /// The app's windows (shown and hidden); empty for a pinned app that is not running.
    pub windows: Vec<u64>,
}

/// Entry text: sentence case like the other menus ("Pin to sidebar", "Move to trash").
pub fn entry_label(pinned: bool) -> &'static str {
    if pinned { "Unpin from dock" } else { "Pin to dock" }
}

/// The close entry: `None` when the app has no window.
pub fn close_label(windows: usize) -> Option<String> {
    match windows {
        0 => None,
        1 => Some("Close window".into()),
        n => Some(format!("Close {n} windows")),
    }
}

#[derive(Default)]
struct PendingMenu(Option<MenuTarget>);

impl Global for PendingMenu {}

/// Open the menu for `target`, above `anchor` (the clicked button, output-local).
pub fn begin(target: MenuTarget, anchor: Option<ModalAnchor>, shell: &ShellHandle, cx: &mut App) {
    let display = target.display;
    cx.set_global(PendingMenu(Some(target)));
    match display {
        Some(d) => shell.open_modal_on(DockMenuPanel::ID, d, anchor, cx),
        None => shell.open_modal(DockMenuPanel::ID, anchor, cx),
    }
}

pub struct DockMenuPanel {
    ctx: PanelContext,
    target: Option<MenuTarget>,
}

impl DockMenuPanel {
    fn choose(&mut self, cx: &mut Context<Self>) {
        if let Some(t) = self.target.take() {
            if t.pinned {
                dock_pins::unpin(&t.key, cx);
            } else {
                dock_pins::pin(&t.key, cx);
            }
        }
        self.ctx.shell.close_modal(cx);
    }

    /// Ask every window of the app to close (the app may still prompt, e.g. unsaved work).
    fn close_windows(&mut self, cx: &mut Context<Self>) {
        if let Some(t) = self.target.take() {
            for id in t.windows {
                self.ctx.shell.niri_action(Action::CloseWindow { id: Some(id) }, cx);
            }
        }
        self.ctx.shell.close_modal(cx);
    }
}

impl Panel for DockMenuPanel {
    const ID: PanelId = PanelId("dock-menu");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle { scrim: false });

    fn new(ctx: PanelContext, _cx: &mut Context<Self>) -> Self {
        Self { ctx, target: None }
    }

    fn on_open(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.target = cx.try_global::<PendingMenu>().and_then(|p| p.0.clone());
        cx.notify();
    }

    fn on_close(&mut self, cx: &mut Context<Self>) {
        self.target = None;
        cx.set_global(PendingMenu(None));
    }
}

impl Render for DockMenuPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let root = div().size_full().relative();
        let Some(target) = self.target.clone() else { return root };

        // Above the bar like the other popups, centred on the button, kept on the output.
        let anchor = self.ctx.shell.modal_anchor(Self::ID, cx);
        let output_w: f32 = self.ctx.shell.modal_display(cx).map(|d| d.size().width.into()).unwrap_or(1920.0);
        let margin = if t.layout == LayoutVariant::Floating { f32::from(t.gap) } else { 0.0 };
        let bottom = f32::from(t.bar_h) + margin + metrics::POPUP_GAP;
        let centre = anchor.map(|a| f32::from(a.origin.x + a.size.width / 2.0)).unwrap_or(output_w / 2.0);
        let left = (centre - metrics::MENU_W / 2.0).clamp(margin, (output_w - metrics::MENU_W - margin).max(margin));

        let close = close_label(target.windows.len()).map(|label| {
            MenuItem::new("dock-menu-close", label).icon(Icon::Close).destructive().build(cx).on_click(cx.listener(
                |this, ev: &ClickEvent, _, cx| {
                    if ev.standard_click() {
                        this.close_windows(cx);
                    }
                },
            ))
        });

        root.child(
            ashd_ui::menu(cx)
                .absolute()
                .left(px(left))
                .bottom(px(bottom))
                .child(
                    MenuItem::new("dock-menu-entry", entry_label(target.pinned))
                        .icon(Icon::Pin)
                        .build(cx)
                        .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                            if ev.standard_click() {
                                this.choose(cx);
                            }
                        })),
                )
                .when_some(close, |m, close| m.child(ashd_ui::menu_separator(cx)).child(close)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_follows_the_pin_state() {
        assert_eq!(entry_label(false), "Pin to dock");
        assert_eq!(entry_label(true), "Unpin from dock");
    }

    #[test]
    fn the_close_entry_counts_the_windows() {
        assert_eq!(close_label(0), None);
        assert_eq!(close_label(1).as_deref(), Some("Close window"));
        assert_eq!(close_label(3).as_deref(), Some("Close 3 windows"));
    }
}
