//! The dock's context menu (right click on an app button; `DockPeek.dc.html`, "Right click"): "New
//! window", "Pin to the dock" / "Unpin from the dock", and for a running app "Close window" /
//! "Close N windows", which asks every window of the app (hidden scratchpad ones included) to
//! close. The first row is chosen when it opens; the pointer and ↑ ↓ move the choice, ↵ takes it.
//!
//! A `Modal` popup on the shell's overlay host: shell-core dismisses it on Escape and on a click
//! outside, fades it in and out, and `Panel::on_close` runs after the exit. It stands centred over
//! its button ([`Spot::Over`]).
//!
//! The same panel shows the apps that found no room in the dock ([`crate::overflow`]): a row per
//! app that does what its button would (click, middle click; right click: its menu, in place).
//!
//! [`row`] is also what the window list's own row menu is made of ([`crate::preview`]).

use ashd_niri::niri_ipc::Action;
use ashd_shell_core::{ModalAnchor, ModalStyle, Panel, PanelContext, PanelId, Placement, ShellHandle, Spot, dock_pins};
use ashd_tokens::metrics;
use ashd_ui::{Icon, kit, theme};
use gpui::{
    App, ClickEvent, Context, DisplayId, Div, FocusHandle, Global, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Pixels, Render, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    Window, div, px,
};

use crate::{DockItem, Light, Mark, geom};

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

/// `kit::menu`'s padding inside its border.
const MENU_PAD: f32 = 6.0;

/// Height of a menu of `rows` rows (134 for the board's three).
pub fn height(rows: usize) -> f32 {
    rows as f32 * metrics::control::ITEM_H + 2.0 * (MENU_PAD + 1.0)
}

/// A row of a dock menu: an 18 px glyph, the label, a hint.
pub fn row(id: usize, on: bool, glyph: Icon, label: impl Into<SharedString>, hint: Option<&'static str>) -> kit::Item {
    let item = kit::item(("dock-menu-row", id), on).icon(glyph).icon_size(geom::MENU_ICON).title(label);
    match hint {
        Some(h) => item.trailing(h),
        None => item,
    }
}

/// What the panel shows.
#[derive(Clone, Debug)]
enum Shown {
    App(MenuTarget),
    /// The apps (by their `DockItem::key`) behind the dock's last button, whose own key comes
    /// first.
    Rest(String, Vec<String>),
}

impl Shown {
    /// The key of the button it belongs to.
    fn button(self) -> String {
        match self {
            Shown::App(t) => t.key,
            Shown::Rest(button, _) => button,
        }
    }
}

#[derive(Default)]
struct PendingMenu(Option<Shown>);

impl Global for PendingMenu {}

/// Open the menu for `target`, above `anchor` (the clicked button, output-local).
pub fn begin(target: MenuTarget, anchor: Option<ModalAnchor>, shell: &ShellHandle, cx: &mut App) {
    let display = target.display;
    open(Shown::App(target), display, anchor, shell, cx);
}

/// Open the list of the apps `keys` above the dock's last button (`button`, at `anchor`).
pub fn begin_rest(
    button: &str,
    keys: Vec<String>,
    display: Option<DisplayId>,
    anchor: Option<ModalAnchor>,
    shell: &ShellHandle,
    cx: &mut App,
) {
    open(Shown::Rest(button.into(), keys), display, anchor, shell, cx);
}

fn open(what: Shown, display: Option<DisplayId>, anchor: Option<ModalAnchor>, shell: &ShellHandle, cx: &mut App) {
    crate::set_opened(&what.clone().button(), display, cx);
    cx.set_global(PendingMenu(Some(what)));
    match display {
        Some(d) => shell.open_modal_on(DockMenuPanel::ID, d, anchor, cx),
        None => shell.open_modal(DockMenuPanel::ID, anchor, cx),
    }
}

pub struct DockMenuPanel {
    pub(crate) ctx: PanelContext,
    shown: Option<Shown>,
    /// The list of the rest, when it is longer than the screen.
    scroll: ScrollHandle,
    on: usize,
    focus: FocusHandle,
}

impl DockMenuPanel {
    /// The app whose menu is open (`None`: closed, or the list of the rest).
    pub(crate) fn app(&self) -> Option<MenuTarget> {
        match &self.shown {
            Some(Shown::App(t)) => Some(t.clone()),
            _ => None,
        }
    }

    pub(crate) fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// (a second click while the menu fades out does nothing)
    fn is_open(&self, cx: &App) -> bool {
        self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID)
    }

    /// The apps of the list as they are now (one that was closed meanwhile is gone).
    fn rest(&self, cx: &App) -> Vec<DockItem> {
        let Some(Shown::Rest(_, keys)) = &self.shown else { return Vec::new() };
        crate::items_now(&self.ctx, cx).into_iter().filter(|i| keys.contains(&i.key)).collect()
    }

    /// Do what `f` does to the app of row `i`, and close.
    fn take(&mut self, i: usize, f: fn(&PanelContext, &DockItem, &mut App), cx: &mut Context<Self>) {
        if !self.is_open(cx) {
            return;
        }
        if let Some(item) = self.rest(cx).get(i) {
            f(&self.ctx, item, cx);
        }
        self.ctx.shell.close_modal(cx);
    }

    /// The menu of the app of row `i`, in place of the list.
    fn menu_of(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(item) = self.rest(cx).get(i) {
            let display = self.ctx.shell.modal(cx).map(|m| m.display);
            self.shown = Some(Shown::App(MenuTarget::new(item, display)));
            self.on = 0;
            cx.notify();
        }
    }

    fn hover(&mut self, i: usize, over: bool, cx: &mut Context<Self>) {
        if over && self.on != i {
            self.on = i;
            cx.notify();
        }
    }

    pub(crate) fn choose(&mut self, entry: Entry, cx: &mut Context<Self>) {
        if !self.is_open(cx) {
            return;
        }
        let Some(Shown::App(t)) = self.shown.clone() else { return };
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
        let rows = match &self.shown {
            Some(Shown::App(t)) => entries(t).len(),
            Some(Shown::Rest(..)) => self.rest(cx).len(),
            None => 0,
        };
        if rows == 0 {
            return;
        }
        self.on = self.on.min(rows - 1);
        match ev.keystroke.key.as_str() {
            "down" | "tab" => self.on = (self.on + 1) % rows,
            "up" => self.on = (self.on + rows - 1) % rows,
            "enter" | "space" => {
                return match &self.shown {
                    Some(Shown::App(t)) => self.choose(entries(t)[self.on], cx),
                    _ => self.take(self.on, crate::activate, cx),
                };
            }
            _ => return,
        }
        self.scroll.scroll_to_item(self.on);
        cx.stop_propagation();
        cx.notify();
    }
}

impl Panel for DockMenuPanel {
    const ID: PanelId = PanelId("dock-menu");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle::PLAIN);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        // the list of the rest follows the windows
        cx.observe(&ctx.niri, |this, _, cx| {
            if matches!(this.shown, Some(Shown::Rest(..))) {
                cx.notify();
            }
        })
        .detach();
        Self { ctx, shown: None, scroll: ScrollHandle::new(), on: 0, focus: cx.focus_handle() }
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = cx.try_global::<PendingMenu>().and_then(|p| p.0.clone());
        self.on = 0;
        self.scroll.set_offset(Default::default());
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn on_close(&mut self, cx: &mut Context<Self>) {
        if let Some(what) = self.shown.take() {
            crate::preview::suppress(what.button(), cx);
        }
        cx.set_global(PendingMenu(None));
    }
}

impl Render for DockMenuPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl DockMenuPanel {
    pub(crate) fn render_lumen(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = div().size_full().relative().track_focus(&self.focus).on_key_down(cx.listener(Self::on_key_down));
        let Some(shown) = self.shown.clone() else { return root };
        let spot = self.ctx.shell.modal_anchor(Self::ID, cx).map_or(Spot::Middle, Spot::Over);
        let place = self.ctx.shell.popup_place(spot, metrics::MENU_W, cx);
        let Shown::App(target) = shown else {
            return root.child(place.put(kit::menu(cx)).child(self.rest_rows(place.max_height, cx)));
        };
        let rows = entries(&target).into_iter().enumerate().map(|(i, e)| {
            row(i, self.on == i, e.icon(), e.label(), e.hint())
                .on_hover(cx.listener(move |this, over: &bool, _, cx| this.hover(i, *over, cx)))
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    if ev.standard_click() {
                        this.choose(e, cx);
                    }
                }))
        });
        let rows: Vec<_> = rows.collect();
        root.child(place.put(kit::menu(cx)).children(rows))
    }
}

impl DockMenuPanel {
    /// The apps without a button of their own: mark, name, how many windows.
    fn rest_rows(&self, max_h: Pixels, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = theme(cx).clone();
        let items = self.rest(cx);
        let on = self.on.min(items.len().saturating_sub(1));
        let rows = items.iter().enumerate().map(|(i, item)| {
            // as bright as its button would be
            let lead = Mark::of(item).draw_as(Light::of(item), geom::MENU_ICON, &t);
            let mut row = kit::item(("dock-rest-row", i), i == on).lead(lead).title(crate::item_name(item));
            if !item.windows.is_empty() {
                row = row.trailing(item.windows.len().to_string());
            }
            let row = row
                .on_hover(cx.listener(move |this, over: &bool, _, cx| this.hover(i, *over, cx)))
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    if ev.standard_click() {
                        this.take(i, crate::activate, cx);
                    }
                }));
            div().id(("dock-rest-app", i)).flex_none().child(row).on_aux_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.is_middle_click() {
                    this.take(i, |ctx, item, cx| crate::launch(ctx, item, cx), cx);
                } else if ev.is_right_click() {
                    this.menu_of(i, cx);
                }
            }))
        });
        let rows: Vec<_> = rows.collect();
        div()
            .id("dock-rest-list")
            .flex()
            .flex_col()
            .max_h(max_h - px(2.0 * (MENU_PAD + 1.0)))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows)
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
