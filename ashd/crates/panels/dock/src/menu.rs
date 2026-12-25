//! The dock's context menu (right click on an app button; `DockPeek.dc.html`, "Right click"): "New
//! window", "Pin to the dock" / "Unpin from the dock", and for a running app "Close window" /
//! "Close N windows", which asks every window of the app (hidden scratchpad ones included) to
//! close. The first row is chosen when it opens; the pointer and ↑ ↓ move the choice, ↵ takes it.
//!
//! A `Modal` popup on the shell's overlay host: shell-core dismisses it on Escape and on a click
//! outside, fades it in and out, and `Panel::on_close` runs after the exit. It stands centred over
//! its button ([`Spot::Over`]).
//!
//! [`row`] is also what the window list's own row menu is made of ([`crate::preview`]).

use ashd_niri::niri_ipc::Action;
use ashd_shell_core::{ModalAnchor, ModalStyle, Panel, PanelContext, PanelId, Placement, ShellHandle, Spot, dock_pins};
use ashd_tokens::metrics;
use ashd_ui::{Icon, icon, kit, theme};
use gpui::{
    App, ClickEvent, Context, DisplayId, FocusHandle, Global, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Render, SharedString, Styled as _, Window, div, px,
};

use crate::{DockItem, geom};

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
    /// The desktop id "New window" starts. An app without a desktop entry has none: its window's
    /// app id is not known to be a command.
    pub launch: Option<String>,
}

impl MenuTarget {
    pub fn new(item: &DockItem, display: Option<DisplayId>) -> Self {
        Self {
            key: item.key.clone(),
            pinned: item.pinned,
            display,
            windows: item.windows.iter().chain(&item.hidden).copied().collect(),
            launch: item.app.as_ref().map(|a| a.id.clone()),
        }
    }
}

/// One row of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    NewWindow,
    Pin,
    Unpin,
    Close(usize),
}

impl Entry {
    pub fn label(self) -> SharedString {
        match self {
            Entry::NewWindow => "New window".into(),
            Entry::Pin => "Pin to the dock".into(),
            Entry::Unpin => "Unpin from the dock".into(),
            Entry::Close(1) => "Close window".into(),
            Entry::Close(n) => format!("Close {n} windows").into(),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Entry::NewWindow => Icon::Plus,
            Entry::Pin | Entry::Unpin => Icon::Pin,
            Entry::Close(_) => Icon::Close,
        }
    }

    /// The other way to do it, at the right end of the row.
    fn hint(self) -> Option<&'static str> {
        (self == Entry::NewWindow).then_some("Middle click")
    }
}

pub fn entries(t: &MenuTarget) -> Vec<Entry> {
    let mut v = Vec::with_capacity(3);
    if t.launch.is_some() {
        v.push(Entry::NewWindow);
    }
    v.push(if t.pinned { Entry::Unpin } else { Entry::Pin });
    if !t.windows.is_empty() {
        v.push(Entry::Close(t.windows.len()));
    }
    v
}

/// Height of a menu of `rows` rows (134 for the board's three).
pub fn height(rows: usize) -> f32 {
    rows as f32 * metrics::control::ITEM_H + 2.0 * (geom::MENU_PAD + 1.0)
}

/// The box of a dock menu: the kit's, with the board's 6 px inside its border.
#[track_caller]
pub fn menu_box(cx: &App) -> ashd_ui::light::Lit<gpui::Div> {
    kit::menu(cx).p(px(geom::MENU_PAD))
}

/// A row of a dock menu: an 18 px glyph, the label, a hint.
pub fn row(id: usize, on: bool, glyph: Icon, label: impl Into<SharedString>, hint: Option<&'static str>, cx: &App) -> kit::Item {
    let t = theme(cx);
    let tint = if on { t.strong } else { t.fg_muted };
    let item = kit::item(("dock-menu-row", id), on).lead(icon(glyph, geom::MENU_ICON).text_color(tint)).title(label);
    match hint {
        Some(h) => item.trailing(h),
        None => item,
    }
}

#[derive(Default)]
struct PendingMenu(Option<MenuTarget>);

impl Global for PendingMenu {}

/// Open the menu for `target`, above `anchor` (the clicked button, output-local).
pub fn begin(target: MenuTarget, anchor: Option<ModalAnchor>, shell: &ShellHandle, cx: &mut App) {
    let display = target.display;
    crate::set_opened(&target.key, display, cx);
    cx.set_global(PendingMenu(Some(target)));
    match display {
        Some(d) => shell.open_modal_on(DockMenuPanel::ID, d, anchor, cx),
        None => shell.open_modal(DockMenuPanel::ID, anchor, cx),
    }
}

pub struct DockMenuPanel {
    ctx: PanelContext,
    target: Option<MenuTarget>,
    on: usize,
    focus: FocusHandle,
}

impl DockMenuPanel {
    fn choose(&mut self, entry: Entry, cx: &mut Context<Self>) {
        // a second click while the menu fades out does nothing
        if self.ctx.shell.modal(cx).is_none_or(|m| m.panel != Self::ID) {
            return;
        }
        let Some(t) = self.target.clone() else { return };
        match entry {
            Entry::NewWindow => {
                if let Some(app) = &t.launch {
                    self.ctx.shell.launch(app, cx);
                }
            }
            Entry::Pin => {
                dock_pins::pin(&t.key, cx);
            }
            Entry::Unpin => {
                dock_pins::unpin(&t.key, cx);
            }
            // The app may still ask, e.g. about unsaved work.
            Entry::Close(_) => {
                for id in t.windows {
                    self.ctx.shell.niri_action(Action::CloseWindow { id: Some(id) }, cx);
                }
            }
        }
        self.ctx.shell.close_modal(cx);
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(rows) = self.target.as_ref().map(entries) else { return };
        match ev.keystroke.key.as_str() {
            "down" | "tab" => self.on = (self.on + 1) % rows.len(),
            "up" => self.on = (self.on + rows.len() - 1) % rows.len(),
            "enter" | "space" => return self.choose(rows[self.on.min(rows.len() - 1)], cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Panel for DockMenuPanel {
    const ID: PanelId = PanelId("dock-menu");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle::PLAIN);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        Self { ctx, target: None, on: 0, focus: cx.focus_handle() }
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.target = cx.try_global::<PendingMenu>().and_then(|p| p.0.clone());
        self.on = 0;
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn on_close(&mut self, cx: &mut Context<Self>) {
        if let Some(t) = self.target.take() {
            crate::preview::suppress(t.key, cx);
        }
        cx.set_global(PendingMenu(None));
    }
}

impl Render for DockMenuPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().size_full().relative().track_focus(&self.focus).on_key_down(cx.listener(Self::on_key_down));
        let Some(target) = self.target.clone() else { return root };
        let spot = self.ctx.shell.modal_anchor(Self::ID, cx).map_or(Spot::Middle, Spot::Over);
        let place = self.ctx.shell.popup_place(spot, metrics::MENU_W, cx);
        let rows = entries(&target).into_iter().enumerate().map(|(i, e)| {
            row(i, self.on == i, e.icon(), e.label(), e.hint(), cx)
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    if *over && this.on != i {
                        this.on = i;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    if ev.standard_click() {
                        this.choose(e, cx);
                    }
                }))
        });
        let rows: Vec<_> = rows.collect();
        root.child(place.put(menu_box(cx)).children(rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(pinned: bool, windows: usize, known: bool) -> MenuTarget {
        MenuTarget {
            key: "kitty".into(),
            pinned,
            display: None,
            windows: (0..windows as u64).collect(),
            launch: known.then(|| "kitty".into()),
        }
    }

    fn labels(t: &MenuTarget) -> Vec<String> {
        entries(t).into_iter().map(|e| e.label().to_string()).collect()
    }

    /// DockPeek.dc.html, view "menu".
    #[test]
    fn the_board_menu_of_a_pinned_app_with_four_windows() {
        assert_eq!(labels(&target(true, 4, true)), ["New window", "Unpin from the dock", "Close 4 windows"]);
        assert_eq!(height(3), 134.0);
        assert_eq!(Entry::NewWindow.hint(), Some("Middle click"));
    }

    #[test]
    fn the_entries_follow_the_pin_state_and_the_windows() {
        assert_eq!(labels(&target(true, 0, true)), ["New window", "Unpin from the dock"]);
        assert_eq!(labels(&target(false, 1, true)), ["New window", "Pin to the dock", "Close window"]);
        // no desktop entry: nothing is known to start it
        assert_eq!(labels(&target(false, 1, false)), ["Pin to the dock", "Close window"]);
    }
}
