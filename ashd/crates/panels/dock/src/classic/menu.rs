//! The old context menu of a dock button (right click): "Pin to dock" for a running app that is not
//! pinned, "Unpin from dock" for a pinned one, and for a running app a destructive "Close window" /
//! "Close N windows". The shared menu of `ashd-ui` ([`ashd_ui::menu`] / [`ashd_ui::MenuItem`],
//! sys-04 "Menu", det-02 context menu), above the clicked button as the old popups stood above the
//! bar. What an entry does is [`crate::menu`]'s; this menu has no keyboard but Escape.

use ashd_shell_core::Panel as _;
use ashd_tokens::{
    LayoutVariant,
    metrics::{self, classic as old},
};
use ashd_ui::{Icon, MenuItem, theme};
use gpui::{
    ClickEvent, Context, IntoElement, InteractiveElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};

use crate::menu::{DockMenuPanel, Entry};

/// Entry text: sentence case like the other menus ("Pin to sidebar", "Move to trash").
fn entry_label(pinned: bool) -> &'static str {
    if pinned { "Unpin from dock" } else { "Pin to dock" }
}

/// The close entry: `None` when the app has no window.
fn close_label(windows: usize) -> Option<String> {
    match windows {
        0 => None,
        1 => Some("Close window".into()),
        n => Some(format!("Close {n} windows")),
    }
}

impl DockMenuPanel {
    pub(crate) fn render_classic(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let root = div().size_full().relative().track_focus(self.focus_handle());
        let Some(target) = self.app() else { return root };

        // Above the bar like the other popups, centred on the button, kept on the output.
        let anchor = self.ctx.shell.modal_anchor(Self::ID, cx);
        let output_w: f32 = self.ctx.shell.modal_display(cx).map(|d| d.size().width.into()).unwrap_or(1920.0);
        let margin = if t.layout == LayoutVariant::Floating { f32::from(t.gap) } else { 0.0 };
        let bottom = f32::from(t.bar_h) + margin + old::POPUP_GAP;
        let centre = anchor.map(|a| f32::from(a.origin.x + a.size.width / 2.0)).unwrap_or(output_w / 2.0);
        let left = (centre - metrics::MENU_W / 2.0).clamp(margin, (output_w - metrics::MENU_W - margin).max(margin));

        let windows = target.windows.len();
        let pin = if target.pinned { Entry::Unpin } else { Entry::Pin };
        let close = close_label(windows).map(|label| {
            MenuItem::new("dock-menu-close", label).icon(Icon::Close).destructive().build(cx).on_click(cx.listener(
                move |this, ev: &ClickEvent, _, cx| {
                    if ev.standard_click() {
                        this.choose(Entry::Close(windows), cx);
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
                        .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                            if ev.standard_click() {
                                this.choose(pin, cx);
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
