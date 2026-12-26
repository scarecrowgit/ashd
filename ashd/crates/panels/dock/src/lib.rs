//! Dock (`Bar.dc.html` `.s-dock`, `DockPeek.dc.html`; without the board's launcher button, which the
//! owner did not want: the launcher has its key): the app buttons: pinned apps (`shell.json` `dock`) followed by other running apps (niri windows
//! matched to desktop entries).
//!
//! Every button is 42 wide and as high as the bar, without a plate or a border: the glyph says the
//! state. Pinned but not running `subtle`, running `code`, the app in focus `strong`; under the
//! pointer it goes to `strong` in 180 ms. The apps of the glyph table
//! (`ashd_tokens::app_glyphs`) draw the board's line glyphs, every other app keeps its
//! own icon (half as bright while it does not run). A button whose popup is open has the bar's
//! white line over it.
//!
//! Under the glyph ([`model::pips`]): one 4×4 mark per window up to four, the window in focus 16
//! wide in the spectrum (Ash: the accent); from five windows on one mark and the total. Hidden
//! scratchpad windows are not counted.
//!
//! Click: cycle the app's windows in MRU order ([`cycle`]; launch it when it has none).
//! Middle click: new window. Wheel: cycle. Right click: the menu ([`menu`]). Hover 300 ms: the
//! windows ([`preview`]) for two or more of them, else the tooltip ([`tooltip`]).
//!
//! Apps that do not fit between the status block and the end group ([`overflow`]) are behind one
//! last button that opens the list of them ([`menu`]).
//!
//! Where the row stands is the bar surface's business (`ashd_shell_core::frame::dock_left`): this
//! view is as wide as its buttons.
//!
//! The pins are `ashd_shell_core::dock_pins::pins`: the Nix list of `shell.json` until the user
//! edits it (menu, `ashd dock`), then `<state>/dock.json`.
//!
//! Owner: shell frame.

use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc, time::Instant};

mod classic;
pub mod binds;
pub mod cycle;
pub mod menu;
pub mod model;
pub mod overflow;
pub mod preview;
pub mod thumbs;
pub mod tooltip;
pub use menu::DockMenuPanel;
pub use preview::DockWindowsPanel;
pub use tooltip::DockTooltipPanel;

use gpui::{
    AnyElement, App, ClickEvent, Context, DisplayId, Div, Global, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, ScrollDelta, ScrollEvent, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::*, px,
};
use ashd_niri::{NiriState, niri_ipc::Action};
use ashd_shell_core::{
    ModalAnchor, Panel, PanelContext, PanelId, Placement, Slot,
    apps::{app_for_app_id, app_glyph, dock_glyph, pin_app},
    dock_pins, frame,
};
use ashd_svc_apps::App as DesktopApp;
use ashd_tokens::dock_pins::same_pin;
use ashd_ui::{
    Icon, Theme,
    anim::{EASE_OUT_EXPO, EASE_OUT_QUAD, motion, timing},
    fx::{follow, hovered, mix},
    icon, open_line,
    presence::{PresenceList, Timing},
    spectrum_bar, theme,
};

/// Geometry and timing (`ashd.css` `.s-dock`, `.s-pips`, `.s-peek`; `DockPeek.dc.html`).
pub mod geom {
    use std::time::Duration;

    use ashd_tokens::metrics::bar;

    /// A button: 42 wide, as high as the bar under its hairline.
    pub const BUTTON_W: f32 = bar::DOCK_BUTTON_W;
    pub const BUTTON_H: f32 = bar::BUTTON_H;
    /// The glyph is centred in what is left over this.
    pub const GLYPH_PAD_BOTTOM: f32 = 5.0;
    pub const GLYPH: f32 = 20.0;
    /// Opacity of the colour icon of a pinned app that does not run: reads as `subtle`.
    pub const IDLE_OPACITY: f32 = 0.5;
    /// Touchpad pixels per window step (GPUI scales Wayland axis values ×3).
    pub const SCROLL_STEP_PX: f32 = 240.0;

    // ── marks under the glyph ──
    pub const PIP: f32 = 4.0;
    pub const PIP_FOCUSED_W: f32 = 16.0;
    pub const PIP_GAP: f32 = 3.0;
    pub const PIP_BOTTOM: f32 = 8.0;
    /// Up to this many windows have a mark each.
    pub const MAX_PIPS: usize = 4;
    /// The total: mono 10/8, 2 px further from the mark.
    pub const TOTAL: (f32, f32) = (10.0, 8.0);
    pub const TOTAL_GAP: f32 = 2.0;

    // ── hover ──
    /// Hover a button this long: the windows (two or more) or the tooltip.
    pub const HOVER_DELAY: Duration = Duration::from_millis(300);
    /// The pointer outside the button and the popup this long: it closes.
    pub const LEAVE_DELAY: Duration = Duration::from_millis(200);
    /// A popup closed under the pointer stays closed until the pointer leaves the button;
    /// leaves within this time of the close are the surface going away, not the pointer.
    pub const SUPPRESS_SETTLE: Duration = Duration::from_millis(600);
    /// Tooltip: at most this wide; a single window's title is cut after this many chars.
    pub const TIP_MAX_W: f32 = 420.0;
    pub const TIP_TITLE_MAX: usize = 48;

    // ── menu ──
    pub const MENU_ICON: f32 = 18.0;

    // ── windows: cards ──
    /// Up to this many windows: cards; more: the list.
    pub const MAX_CARDS: usize = 5;
    pub const CARD_W: f32 = 192.0;
    pub const CARD_PAD: f32 = 8.0;
    /// Between the cards, and around them.
    pub const CARD_GAP: f32 = 8.0;
    /// The picture's box, its border included, and its distance from the title.
    pub const VIEW_W: f32 = 176.0;
    pub const VIEW_H: f32 = 110.0;
    pub const VIEW_TOP: f32 = 8.0;
    /// The app's mark in a view without its picture yet.
    pub const VIEW_MARK: f32 = 22.0;

    // ── windows: list ──
    pub const SEARCH_H: f32 = 52.0;
    /// The scrolling part keeps its height whatever is typed.
    pub const LIST_H: f32 = 328.0;
    pub const LIST_PAD: f32 = 6.0;
    pub const GROUP_H: f32 = 32.0;
    pub const ROW_H: f32 = 34.0;
    pub const ROW_PAD_X: f32 = 10.0;
    pub const FOOT_H: f32 = 44.0;
    /// Side padding of the search row and the footer.
    pub const SIDE: f32 = 16.0;
    /// Closing more windows than this at once asks once.
    pub const CONFIRM_OVER: usize = 10;
}

/// One dock button.
#[derive(Clone, Debug, PartialEq)]
pub struct DockItem {
    /// Desktop id if known, else the niri app id.
    pub key: String,
    pub app: Option<DesktopApp>,
    /// niri app id the windows carry (for matching / cycling).
    pub app_id: String,
    pub pinned: bool,
    /// Window ids, most recently focused first (not the hidden scratchpad ones).
    pub windows: Vec<u64>,
    /// The app's windows on a hidden (scratchpad) workspace: they keep the button, but the
    /// indicator does not count them.
    pub hidden: Vec<u64>,
    pub focused: bool,
}

impl DockItem {
    /// The app has a window, shown or hidden.
    pub fn running(&self) -> bool {
        !self.windows.is_empty() || !self.hidden.is_empty()
    }
}

/// Windows of `app_id`, most recently focused first (the window that has or gets back the focus,
/// see [`model::current_window`], then `focus_timestamp`, then newest id).
pub fn windows_mru(niri: &NiriState, app_id: &str) -> Vec<u64> {
    let current = model::current_window(niri);
    let mut v: Vec<_> = niri.windows.values().filter(|w| w.app_id.as_deref() == Some(app_id)).collect();
    v.sort_by(|a, b| {
        (current == Some(b.id))
            .cmp(&(current == Some(a.id)))
            .then_with(|| {
                let ts = |w: &&ashd_niri::niri_ipc::Window| w.focus_timestamp.map(|t| (t.secs, t.nanos));
                ts(b).cmp(&ts(a))
            })
            .then(b.id.cmp(&a.id))
    });
    v.into_iter().map(|w| w.id).collect()
}

/// [`windows_mru`] without the hidden scratchpad windows.
pub fn visible_windows_mru(niri: &NiriState, app_id: &str) -> Vec<u64> {
    let mut v = windows_mru(niri, app_id);
    v.retain(|id| niri.windows.get(id).is_some_and(|w| !model::is_hidden(niri, w)));
    v
}

/// Pinned apps (in config order) then running apps (by first window id).
pub fn dock_items(pins: &[String], apps: &[DesktopApp], niri: &NiriState) -> Vec<DockItem> {
    let focused_app = model::current_window(niri).and_then(|id| niri.windows.get(&id)).and_then(|w| w.app_id.clone());
    let mut items: Vec<DockItem> = Vec::new();
    for pin in pins {
        // A pin is an id as written (`kitty`, `kitty.desktop`, `com.ayugram.desktop`), or a
        // window app id: the installed app it names (as written first), else the pin itself.
        let app = pin_app(apps, pin).cloned();
        let key = app.as_ref().map(|a| a.id.clone()).unwrap_or_else(|| pin.clone());
        let app_id = app.as_ref().map(|a| a.window_app_id().to_string()).unwrap_or_else(|| pin.clone());
        if items.iter().any(|i| same_pin(&i.key, &key)) {
            continue;
        }
        items.push(DockItem { key, app, app_id, pinned: true, windows: Vec::new(), hidden: Vec::new(), focused: false });
    }
    // Running app ids in order of their oldest window.
    let mut running: Vec<(u64, String)> = Vec::new();
    for w in niri.windows.values() {
        let Some(id) = w.app_id.clone().filter(|s| !s.is_empty()) else { continue };
        match running.iter_mut().find(|(_, a)| *a == id) {
            Some(r) => r.0 = r.0.min(w.id),
            None => running.push((w.id, id)),
        }
    }
    running.sort();
    for (_, app_id) in running {
        let app = app_for_app_id(apps, &app_id);
        // A pinned item owns the windows of its app.
        let slot = items.iter().position(|i| {
            same_pin(&i.app_id, &app_id) || app.is_some_and(|a| a.id == i.key)
        });
        let ix = match slot {
            Some(ix) => ix,
            None => {
                items.push(DockItem {
                    key: app.map(|a| a.id.clone()).unwrap_or_else(|| app_id.clone()),
                    app: app.cloned(),
                    app_id: app_id.clone(),
                    pinned: false,
                    windows: Vec::new(),
                    hidden: Vec::new(),
                    focused: false,
                });
                items.len() - 1
            }
        };
        let item = &mut items[ix];
        // The windows carry this app id (it may differ from the desktop guess).
        item.app_id = app_id.clone();
        for id in windows_mru(niri, &app_id) {
            let hidden = niri.windows.get(&id).is_some_and(|w| model::is_hidden(niri, w));
            if hidden { item.hidden.push(id) } else { item.windows.push(id) }
        }
        item.focused |= focused_app.as_deref() == Some(app_id.as_str());
    }
    items
}

/// The way back for an app whose windows are all in the scratchpad: the most recently used one
/// returns to the desk it was hidden from and gets the focus. (Focusing it is not enough: a hidden
/// workspace never becomes active.)
pub fn bring_back(item: &DockItem) -> Option<Action> {
    if !item.windows.is_empty() {
        return None;
    }
    item.hidden.first().map(|&id| Action::UnhideWindow { id: Some(id) })
}

/// The app's name as the dock shows it (tooltip, preview header).
pub fn item_name(item: &DockItem) -> String {
    item.app.as_ref().map(|a| a.name.clone()).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| item.app_id.clone())
}

/// What stands for an app: a line glyph (the board's for the apps of the glyph table, a generic
/// one for an app without an icon) or the application's own icon.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Glyph(Icon),
    Own(PathBuf),
}

impl Mark {
    pub fn of(item: &DockItem) -> Self {
        match (dock_glyph(item.app.as_ref(), &item.app_id, &item.key), item.app.as_ref().and_then(|a| a.icon_path.clone())) {
            (Some(g), _) => Mark::Glyph(g),
            (None, Some(path)) => Mark::Own(path),
            (None, None) => Mark::Glyph(app_glyph(item.app.as_ref(), &item.app_id)),
        }
    }

    /// `tint` colours a glyph, `opacity` dims an icon with colours of its own.
    pub fn draw(self, size: f32, tint: Hsla, opacity: f32) -> AnyElement {
        match self {
            Mark::Glyph(g) => icon(g, size).text_color(tint).into_any_element(),
            Mark::Own(path) => ashd_ui::theme_icon(path, size).opacity(opacity).into_any_element(),
        }
    }
}

impl Mark {
    /// The mark as a button with this light has it, without its easing.
    pub fn draw_as(self, light: Light, size: f32, t: &Theme) -> AnyElement {
        self.draw(size, tint_at(t, light.level()), if light == Light::Idle { geom::IDLE_OPACITY } else { 1.0 })
    }
}

/// How a button's glyph is lit: not running, running, in focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    Idle,
    Running,
    Focused,
}

impl Light {
    pub fn of(item: &DockItem) -> Self {
        match (item.focused && !item.windows.is_empty(), item.running()) {
            (true, _) => Light::Focused,
            (_, true) => Light::Running,
            _ => Light::Idle,
        }
    }

    /// The way from idle (0) over running (1) to focused (2), for a colour that eases.
    fn level(self) -> f32 {
        self as u8 as f32
    }
}

/// The glyph's colour at `level` ([`Light::level`]).
fn tint_at(t: &Theme, level: f32) -> Hsla {
    if level <= 1.0 { mix(t.subtle, t.code, level) } else { mix(t.code, t.strong, level - 1.0) }
}

const FADE: Timing = Timing::new(motion::lumen::HOVER, motion::EASE_MOVE);

/// The face of a dock button: its mark, `level` bright, `strong` under the pointer or while its
/// popup is `open`; both changes ease.
fn face(mark: Mark, light: Light, open: bool, t: &Theme) -> impl IntoElement + use<> {
    let t = t.clone();
    let goal = if open { 2.0 } else { light.level() };
    hovered("face", move |under| {
        follow("light", goal, FADE, move |level| {
            let tint = mix(tint_at(&t, level), t.strong, under);
            let opacity = geom::IDLE_OPACITY + (1.0 - geom::IDLE_OPACITY) * level.max(under).min(1.0);
            div()
                .w(px(geom::BUTTON_W))
                .h(px(geom::BUTTON_H))
                .pb(px(geom::GLYPH_PAD_BOTTOM))
                .flex()
                .items_center()
                .justify_center()
                .child(mark.draw(geom::GLYPH, tint, opacity))
        })
        .fade()
    })
}

/// The marks under the glyph.
fn marks(windows: &[(u64, bool)], t: &Theme) -> Option<Div> {
    let pips = model::pips(windows);
    if pips.marks.is_empty() {
        return None;
    }
    let subtle = t.subtle;
    let marks = pips.marks.into_iter().map(|(id, focused)| {
        follow(gpui::ElementId::NamedInteger("pip".into(), id), if focused { 1.0 } else { 0.0 }, FADE, move |p| {
            let w = geom::PIP + (geom::PIP_FOCUSED_W - geom::PIP) * p;
            if focused {
                spectrum_bar(w, geom::PIP, geom::PIP / 2.0).into_any_element()
            } else {
                div().flex_none().w(px(w)).h(px(geom::PIP)).rounded(px(geom::PIP / 2.0)).bg(subtle).into_any_element()
            }
        })
    });
    let total = pips.total.map(|n| {
        div()
            .flex_none()
            .ml(px(geom::TOTAL_GAP))
            .font_family(t.font_mono.clone())
            .text_size(px(geom::TOTAL.0))
            .line_height(px(geom::TOTAL.1))
            .text_color(t.fg_muted)
            .child(n.to_string())
    });
    Some(
        div()
            .absolute()
            .bottom(px(geom::PIP_BOTTOM))
            .left_0()
            .right_0()
            .h(px(geom::PIP))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(geom::PIP_GAP))
            .children(marks)
            .children(total),
    )
}

/// The button (key, display) whose windows or menu were opened last.
#[derive(Default)]
struct Opened(Option<(String, Option<DisplayId>)>);

impl Global for Opened {}

/// The windows or the menu of `key`'s button on `display` are about to open.
pub(crate) fn set_opened(key: &str, display: Option<DisplayId>, cx: &mut App) {
    cx.set_global(Opened(Some((key.to_string(), display))));
}

/// Window steps of a wheel event (touchpads accumulate in `acc`): + = next, − = previous.
pub fn scroll_steps(ev: &ScrollEvent, acc: &mut f32) -> i32 {
    match ev.delta {
        ScrollDelta::Lines(p) => -p.y.signum() as i32 * (p.y.abs() >= 0.5) as i32,
        ScrollDelta::Pixels(p) => {
            let dy = f32::from(p.y);
            if dy * *acc < 0.0 {
                *acc = 0.0;
            }
            *acc += dy;
            let n = (*acc / geom::SCROLL_STEP_PX).trunc();
            *acc -= n * geom::SCROLL_STEP_PX;
            -(n as i32)
        }
    }
}

pub struct DockState {
    pub scroll_acc: f32,
    /// The button under the pointer, and a counter that cancels stale hover timers.
    pub hovered: Option<String>,
    pub hover_seq: u64,
    /// The buttons as drawn: a new app's button grows in, a closed app's shrinks away and
    /// the others glide (the row is laid out each frame while it moves).
    items: PresenceList<String, DockItem>,
    /// The least room the bar's other groups take, learnt from its measurements.
    sides: overflow::Sides,
}

impl Default for DockState {
    fn default() -> Self {
        Self {
            scroll_acc: 0.0,
            hovered: None,
            hover_seq: 0,
            items: PresenceList::new(
                Timing::new(timing::ITEM_IN, EASE_OUT_EXPO),
                Timing::new(timing::ITEM_OUT, EASE_OUT_QUAD),
            ),
            sides: overflow::Sides::default(),
        }
    }
}

pub struct DockPanel {
    pub ctx: PanelContext,
    pub state: DockState,
    classic: classic::ClassicState,
    /// Where each app button was painted (bar-local), for the menu's anchor.
    button_bounds: Rc<RefCell<HashMap<String, gpui::Bounds<gpui::Pixels>>>>,
}

/// The dock's apps now: the pins, then the other running ones.
pub(crate) fn items_now(ctx: &PanelContext, cx: &App) -> Vec<DockItem> {
    dock_items(&dock_pins::pins(cx), &ctx.services.apps.state.read(cx).apps, ctx.niri.read(cx))
}

/// Click: cycle the app's windows (most recent first when it does not have the focus);
/// only hidden windows: bring the newest back; none: launch it.
pub(crate) fn activate(ctx: &PanelContext, item: &DockItem, cx: &mut App) {
    if cycle::cycle(&ctx.shell, &ctx.niri, &item.key, &item.windows, 1, cx) {
        return;
    }
    match bring_back(item) {
        Some(action) => ctx.shell.niri_action(action, cx),
        None => launch(ctx, item, cx),
    }
}

/// Another window of the app (or its first).
pub(crate) fn launch(ctx: &PanelContext, item: &DockItem, cx: &App) {
    let what = item.app.as_ref().map(|a| a.id.clone()).unwrap_or_else(|| item.app_id.clone());
    ctx.shell.launch(&what, cx);
}

/// The key of the button behind which the apps are that do not fit (no app has it).
const REST: &str = "\u{0}rest";

/// How the button of the rest looks: as bright as the brightest app behind it, and with one mark
/// while any of them runs, lit when it is the one in focus.
fn rest_look(rest: &[DockItem], current: Option<u64>) -> (Light, Vec<(u64, bool)>) {
    let light = rest.iter().map(Light::of).max_by_key(|l| *l as u8).unwrap_or(Light::Idle);
    let mut windows = rest.iter().flat_map(|i| &i.windows).peekable();
    if windows.peek().is_none() {
        return (light, Vec::new());
    }
    (light, vec![(0, windows.any(|id| current == Some(*id)))])
}

impl DockPanel {
    fn items(&self, cx: &App) -> Vec<DockItem> {
        items_now(&self.ctx, cx)
    }

    /// This panel's niri output, once known.
    fn output(&self, cx: &App) -> Option<String> {
        self.ctx.display.as_ref().and_then(|d| self.ctx.shell.display(d.id, cx)).and_then(|d| d.output)
    }

    /// The button of `key`, output-local (popup anchors).
    fn button_anchor(&self, key: &str, cx: &App) -> Option<ModalAnchor> {
        let bounds = self.button_bounds.borrow().get(key).copied()?;
        let info = self.ctx.shell.display(self.ctx.display.as_ref()?.id, cx)?;
        Some(info.bar_to_output(bounds, theme(cx)))
    }

    /// Right click: the menu above the button.
    fn open_menu(&self, item: &DockItem, cx: &mut App) {
        let anchor = self.button_anchor(&item.key, cx);
        let target = menu::MenuTarget::new(item, self.ctx.display.as_ref().map(|d| d.id));
        menu::begin(target, anchor, &self.ctx.shell, cx);
    }

    /// The button of this dock whose windows or menu are open.
    fn opened(&self, cx: &App) -> Option<String> {
        let modal = self.ctx.shell.modal(cx)?.panel;
        if modal != DockWindowsPanel::ID && modal != DockMenuPanel::ID {
            return None;
        }
        let (key, display) = cx.try_global::<Opened>()?.0.clone()?;
        (display == self.ctx.display.as_ref().map(|d| d.id)).then_some(key)
    }

    /// The tooltip of `item`: its name, and the title of its only window.
    fn tip_text(&self, item: &DockItem, cx: &App) -> String {
        let title = match item.windows.as_slice() {
            [id] => self.ctx.niri.read(cx).windows.get(id).and_then(|w| w.title.clone()),
            _ => None,
        };
        tooltip::text(&item_name(item), title.as_deref())
    }

    /// The windows changed while a tooltip is up: say what is true now.
    fn refresh_tooltip(&self, cx: &mut App) {
        let (Some(display), Some(key)) = (self.ctx.display.as_ref().map(|d| d.id), self.state.hovered.as_deref()) else { return };
        if key == REST || !tooltip::is_shown(display, cx) {
            return;
        }
        match self.items(cx).iter().find(|i| i.key == key) {
            Some(item) => tooltip::retext(display, self.tip_text(item, cx), cx),
            // its button goes with the app: nobody will see the pointer leave it
            None => tooltip::hide(display, &self.ctx.shell, cx),
        }
    }

    fn hide_tooltip(&self, cx: &mut App) {
        if let Some(d) = &self.ctx.display {
            tooltip::hide(d.id, &self.ctx.shell, cx);
        }
    }

    /// The pointer entered / left the button of `key`.
    fn hover(&mut self, key: &str, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            preview::clear_suppressed(key, cx);
            self.state.hovered = Some(key.to_string());
            self.state.hover_seq += 1;
            let seq = self.state.hover_seq;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(geom::HOVER_DELAY).await;
                this.update(cx, |this, cx| {
                    if this.state.hover_seq == seq {
                        this.hover_elapsed(cx);
                    }
                })
                .ok();
            })
            .detach();
        } else if self.state.hovered.as_deref() == Some(key) {
            self.state.hovered = None;
            self.state.hover_seq += 1;
            self.hide_tooltip(cx);
            preview::clear_suppressed(key, cx);
        }
    }

    /// The pointer rested on a button: its windows (two or more), else the tooltip.
    fn hover_elapsed(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.state.hovered.clone() else { return };
        // another popup is up (the bar is under it): leave it alone
        if self.ctx.shell.modal(cx).is_some() {
            return;
        }
        let Some(display) = self.ctx.display.as_ref().map(|d| d.id) else { return };
        let anchor = self.button_anchor(&key, cx);
        if key == REST {
            if let Some(anchor) = anchor {
                tooltip::show(display, "More apps", None, anchor, &self.ctx.shell, cx);
            }
            return;
        }
        let Some(item) = self.items(cx).into_iter().find(|i| i.key == key) else { return };
        if item.windows.len() >= 2 {
            if !preview::suppressed(&key, cx) {
                self.hide_tooltip(cx);
                let target =
                    preview::Target { item, display: Some(display), output: self.output(cx), icon: anchor };
                preview::begin(target, &self.ctx.shell, cx);
            }
        } else if let Some(anchor) = anchor {
            let seq = self.state.hover_seq;
            cx.spawn(async move |this, cx| {
                // read each time: a rebuild changes the binds under a running shell
                let binds = cx.background_executor().spawn(async { binds::load() }).await;
                this.update(cx, |this, cx| {
                    if this.state.hover_seq == seq {
                        let text = this.tip_text(&item, cx);
                        tooltip::show(display, text, binds::key_for(&binds, &item), anchor, &this.ctx.shell, cx);
                    }
                })
                .ok();
            })
            .detach();
        }
    }
}

impl Panel for DockPanel {
    const ID: PanelId = PanelId("dock");
    const PLACEMENT: Placement = Placement::Frame(Slot::BarCenter);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        // Re-render only when the dock's inputs change (not on every window move): windows,
        // their apps, focus and workspaces (hidden ones are not counted). A title matters to the
        // tooltip alone.
        type Key = (
            Vec<(u64, Option<String>, bool, Option<u64>)>,
            Option<u64>,
            Vec<u64>,
        );
        cx.observe(&ctx.niri, {
            let mut last: Option<Key> = None;
            move |this: &mut Self, niri, cx| {
                let n = niri.read(cx);
                let mut wins: Vec<_> = n.windows.values().map(|w| (w.id, w.app_id.clone(), w.is_focused, w.workspace_id)).collect();
                wins.sort_unstable();
                let mut hidden: Vec<u64> = n.workspaces.values().filter(|w| w.is_hidden).map(|w| w.id).collect();
                hidden.sort_unstable();
                let key = (wins, model::current_window(n), hidden);
                this.refresh_tooltip(cx);
                if last.as_ref() != Some(&key) {
                    last = Some(key);
                    cx.notify();
                }
            }
        })
        .detach();
        cx.observe(&ctx.services.apps.state, |_, _, cx| cx.notify()).detach();
        // The user's pins changed (menu, `ashd dock`, an edit of dock.json).
        cx.observe_global::<dock_pins::DockPins>(|_, cx| cx.notify()).detach();
        if let Some(shell) = ctx.shell.entity() {
            cx.observe(&shell, |_, _, cx| cx.notify()).detach();
        }
        Self { ctx, state: DockState::default(), classic: Default::default(), button_bounds: Default::default() }
    }

    /// The buttons are somewhere else now: what hung over one of them goes.
    fn on_design(&mut self, _: ashd_ui::Design, _: Option<&mut Window>, cx: &mut Context<Self>) {
        self.hide_tooltip(cx);
        self.state.hovered = None;
        self.state.hover_seq += 1;
        self.button_bounds.borrow_mut().clear();
    }
}

impl Render for DockPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl DockPanel {
    pub(crate) fn render_lumen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let mut items = self.items(cx);
        let current = model::current_window(self.ctx.niri.read(cx));
        let opened = self.opened(cx);

        let now = Instant::now();
        // What does not fit goes behind the last button. (A button that grows in or shrinks away
        // makes no measurement worth learning from.)
        if let Some(fit) = self.ctx.display.as_ref().and_then(|d| frame::bar_fit(d.id, cx))
            && !self.state.items.is_animating(now)
            && self.state.sides.learn(fit)
        {
            window.request_animation_frame();
        }
        let rest = items.split_off(self.state.sides.shown(items.len()));
        self.state.items.sync(now, items.iter().map(|i| (i.key.clone(), i.clone())));
        if self.state.items.is_animating(now) {
            window.request_animation_frame();
        }
        let shown: Vec<_> = self.state.items.entries(now).to_vec();

        // The apps' width as laid out now (slots grow in and shrink away with the presence).
        let buttons: Vec<_> = shown.into_iter().map(|entry| {
            let (fade, grow, alive) = (entry.presence.value(now), entry.presence.movement(now), entry.is_present());
            let item = entry.value;
            let windows: Vec<(u64, bool)> = item.windows.iter().map(|id| (*id, current == Some(*id))).collect();
            let open = opened.as_deref() == Some(item.key.as_str());
            let (click, aux, wheel) = (item.clone(), item.clone(), item.clone());
            let bounds = self.button_bounds.clone();
            let (bounds_key, hover_key) = (item.key.clone(), item.key.clone());
            let button = div()
                .id(gpui::SharedString::from(format!("dock-app-{}", item.key)))
                .relative()
                .flex_none()
                .w(px(geom::BUTTON_W))
                .h(px(geom::BUTTON_H))
                .when(alive, |d| d.cursor_pointer())
                .child(face(Mark::of(&item), Light::of(&item), open, &t))
                .children(marks(&windows, &t))
                .child(open_line(open, cx))
                .child(
                    gpui::canvas(
                        move |b, _, _| {
                            bounds.borrow_mut().insert(bounds_key.clone(), b);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if alive || !*hovered {
                        this.hover(&hover_key, *hovered, cx);
                    }
                }))
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    if alive && ev.standard_click() {
                        this.hide_tooltip(cx);
                        activate(&this.ctx, &click, cx);
                    }
                }))
                .on_aux_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    if !alive {
                        return;
                    }
                    this.hide_tooltip(cx);
                    if ev.is_middle_click() {
                        launch(&this.ctx, &aux, cx);
                    } else if ev.is_right_click() {
                        this.open_menu(&aux, cx);
                    }
                }))
                .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _, cx| {
                    let steps = scroll_steps(ev, &mut this.state.scroll_acc);
                    if alive && steps != 0 {
                        cycle::cycle(&this.ctx.shell, &this.ctx.niri, &wheel.key, &wheel.windows, steps, cx);
                    }
                }));
            // The button sits in a slot whose width follows the presence (grows in, shrinks
            // away). It clips only then: the open line stands above it, on the bar's hairline.
            div()
                .flex_none()
                .h(px(geom::BUTTON_H))
                .w(px(geom::BUTTON_W * grow))
                .when(grow < 1.0, |d| d.overflow_hidden())
                .opacity(fade)
                .child(button)
        }).collect();

        let rest = (!rest.is_empty()).then(|| {
            let open = opened.as_deref() == Some(REST);
            let (light, windows) = rest_look(&rest, current);
            let keys: Vec<String> = rest.into_iter().map(|i| i.key).collect();
            let bounds = self.button_bounds.clone();
            div()
                .id("dock-rest")
                .relative()
                .flex_none()
                .w(px(geom::BUTTON_W))
                .h(px(geom::BUTTON_H))
                .cursor_pointer()
                .child(face(Mark::Glyph(Icon::Dots), light, open, &t))
                .children(marks(&windows, &t))
                .child(open_line(open, cx))
                .child(
                    gpui::canvas(
                        move |b, _, _| {
                            bounds.borrow_mut().insert(REST.into(), b);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.hover(REST, *hovered, cx)))
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    if ev.standard_click() {
                        this.hide_tooltip(cx);
                        let anchor = this.button_anchor(REST, cx);
                        let display = this.ctx.display.as_ref().map(|d| d.id);
                        menu::begin_rest(REST, keys.clone(), display, anchor, &this.ctx.shell, cx);
                    }
                }))
        });
        // As wide as its content: the bar's surface puts it in the middle of the output
        // (`ashd_shell_core::frame::bar_row`).
        div().flex().flex_none().items_start().children(buttons).children(rest)
    }
}

#[cfg(test)]
mod tests {
    use ashd_niri::niri_ipc::{Event, Window, WindowLayout};

    use super::*;

    fn win(id: u64, app: &str, focused: bool) -> Window {
        Window {
            id,
            title: None,
            app_id: Some(app.into()),
            pid: None,
            workspace_id: Some(1),
            is_focused: focused,
            is_floating: false,
            is_urgent: false,
            layout: WindowLayout {
                pos_in_scrolling_layout: Some((1, 1)),
                tile_size: (1.0, 1.0),
                window_size: (1, 1),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0.0, 0.0),
                pos_in_canvas: None,
                is_pinned: false,
            },
            focus_timestamp: None,
            hidden_from_workspace_id: None,
        }
    }

    fn app(id: &str) -> DesktopApp {
        DesktopApp { id: id.into(), name: id.into(), exec: vec![id.into()], ..Default::default() }
    }

    #[test]
    fn pinned_then_running() {
        let mut n = NiriState::default();
        n.apply(Event::WindowsChanged {
            windows: vec![win(5, "foot", false), win(3, "firefox", true), win(9, "firefox", false)],
        });
        let apps = vec![app("kitty"), app("firefox"), app("foot")];
        let items = dock_items(&["kitty".into(), "firefox".into()], &apps, &n);
        let keys: Vec<_> = items.iter().map(|i| (i.key.as_str(), i.pinned, i.windows.len(), i.focused)).collect();
        assert_eq!(keys, vec![("kitty", true, 0, false), ("firefox", true, 2, true), ("foot", false, 1, false)]);
        // Most recent first: the focused one.
        assert_eq!(items[1].windows.first(), Some(&3));
    }

    /// "Hidden scratchpad windows are not counted": they keep the app's button, but neither
    /// the indicator nor the preview nor a click cycles through them.
    #[test]
    fn hidden_scratchpad_windows_keep_the_button_but_are_not_counted() {
        use ashd_niri::niri_ipc::Workspace;
        let ws = |id: u64, hidden: bool| Workspace {
            id,
            idx: if hidden { 0 } else { 1 },
            name: None,
            output: Some("DP-1".into()),
            is_urgent: false,
            is_active: !hidden,
            is_focused: !hidden,
            active_window_id: None,
            mode: Default::default(),
            is_hidden: hidden,
            fullscreen_window_id: None,
            fullscreen_origin_id: None,
        };
        let mut n = NiriState::default();
        n.apply(Event::WorkspacesChanged { workspaces: vec![ws(1, false), ws(9, true)] });
        let mut hidden = win(4, "kitty", false);
        hidden.workspace_id = Some(9);
        n.apply(Event::WindowsChanged { windows: vec![win(2, "kitty", true), hidden.clone()] });
        let items = dock_items(&[], &[app("kitty")], &n);
        assert_eq!((items[0].windows.clone(), items[0].hidden.clone()), (vec![2], vec![4]));
        assert_eq!(visible_windows_mru(&n, "kitty"), vec![2]);
        // only hidden windows: still a running button, with nothing to count
        n.apply(Event::WindowsChanged { windows: vec![hidden] });
        let items = dock_items(&[], &[app("kitty")], &n);
        assert!(items[0].running() && items[0].windows.is_empty());
        // and a click takes it out of the scratchpad; one that has other windows cycles those
        assert!(matches!(bring_back(&items[0]), Some(Action::UnhideWindow { id: Some(4) })));
        let mut shown = items[0].clone();
        shown.windows.push(2);
        assert!(bring_back(&shown).is_none());
        shown.windows.clear();
        shown.hidden.clear();
        assert!(bring_back(&shown).is_none(), "nothing to bring back: it is launched");
    }

    /// What the menu stores is `DockItem::key`; feeding it back through `dock_items` must pin
    /// exactly that button, with its windows, whether or not a desktop entry is known.
    #[test]
    fn a_pinned_key_comes_back_as_the_same_button() {
        let mut n = NiriState::default();
        n.apply(Event::WindowsChanged {
            windows: vec![win(2, "kitty", true), win(4, "Mystery-App", false), win(6, "firefox", false)],
        });
        let apps = vec![app("kitty"), app("firefox")];
        // nothing pinned: running apps in window order; the desktop id when known, else the window app id
        let before = dock_items(&[], &apps, &n);
        let keys: Vec<_> = before.iter().map(|i| (i.key.as_str(), i.pinned)).collect();
        assert_eq!(keys, vec![("kitty", false), ("Mystery-App", false), ("firefox", false)]);
        for item in &before {
            // pin it (the menu's "Pin to the dock") ...
            let pins = ashd_tokens::dock_pins::with_pin(&[], &item.key).unwrap();
            let after = dock_items(&pins, &apps, &n);
            assert_eq!(after.len(), before.len(), "{}: no second button", item.key);
            let pinned = after.iter().find(|i| i.key == item.key).unwrap();
            assert!(pinned.pinned, "{}", item.key);
            assert_eq!(pinned.windows, item.windows, "{}: keeps its windows", item.key);
            assert_eq!(after.iter().filter(|i| i.pinned).count(), 1);
            // ... and unpin it again: a running app stays as a running button
            let pins = ashd_tokens::dock_pins::without_pin(&pins, &item.key).unwrap();
            assert_eq!(dock_items(&pins, &apps, &n), before, "{}", item.key);
        }
    }

    #[test]
    fn an_app_without_a_desktop_entry_is_pinned_by_its_window_app_id() {
        let mut n = NiriState::default();
        n.apply(Event::WindowsChanged { windows: vec![win(3, "mystery-app", true)] });
        // pinned, running: one button that owns the window (the match ignores case)
        let items = dock_items(&["Mystery-App".into()], &[], &n);
        assert_eq!(items.len(), 1);
        assert!(items[0].pinned && items[0].app.is_none() && items[0].focused);
        assert_eq!(items[0].windows, vec![3]);
        // pinned, not running: still there, launched by its id
        let items = dock_items(&["mystery-app".into()], &[], &NiriState::default());
        assert_eq!((items.len(), items[0].pinned, items[0].windows.len()), (1, true, 0));
        // unpinned and not running: gone
        assert!(dock_items(&[], &[], &NiriState::default()).is_empty());
    }

    /// `com.ayugram.desktop` is a whole desktop id (the file is `com.ayugram.desktop.desktop`):
    /// no pin spelling may turn it into `com.ayugram`.
    #[test]
    fn an_id_that_ends_in_dot_desktop_is_kept_whole() {
        use ashd_tokens::dock_pins::{with_pin, without_pin};
        let ayu = app("com.ayugram.desktop");
        let apps = vec![app("kitty"), ayu.clone()];
        let mut n = NiriState::default();
        n.apply(Event::WindowsChanged { windows: vec![win(1, "com.ayugram.desktop", false)] });
        let glyph = |i: &DockItem| dock_glyph(i.app.as_ref(), &i.app_id, &i.key);

        // from the UI: the running app's key is `App::id`, stored as is, and it matches the app
        let before = dock_items(&[], &apps, &n);
        assert_eq!((before[0].key.as_str(), before[0].pinned), ("com.ayugram.desktop", false));
        let pins = with_pin(&[], &before[0].key).unwrap();
        assert_eq!(pins, vec!["com.ayugram.desktop".to_string()]);
        let after = dock_items(&pins, &apps, &n);
        assert_eq!(after.len(), 1);
        assert!(after[0].pinned && after[0].app.as_ref() == Some(&ayu) && after[0].windows == vec![1]);
        assert_eq!(glyph(&after[0]), Some(Icon::AppAyugram), "the Telegram mark");
        // survives a round trip through the file
        let file = std::env::temp_dir().join(format!("ashd-dock-ayugram-{}.json", std::process::id()));
        ashd_tokens::dock_pins::write(&file, &pins).unwrap();
        assert_eq!(ashd_tokens::dock_pins::read(&file).unwrap(), Some(pins.clone()));
        let _ = std::fs::remove_file(&file);
        // either spelling unpins it; the running app stays as a running button
        for spelling in ["com.ayugram.desktop", "com.ayugram.desktop.desktop"] {
            let left = without_pin(&pins, spelling).unwrap();
            assert!(left.is_empty(), "{spelling}");
            assert_eq!(dock_items(&left, &apps, &n), before);
        }

        // the Nix list may spell it with or without the extra `.desktop`; a dock.json an older
        // version wrote (`com.ayugram`) still finds the app
        for pin in ["com.ayugram.desktop.desktop", "com.ayugram.desktop", "com.ayugram"] {
            let items = dock_items(&[pin.to_string()], &apps, &NiriState::default());
            assert_eq!(items.len(), 1, "{pin}");
            assert_eq!((items[0].key.as_str(), items[0].pinned), ("com.ayugram.desktop", true), "{pin}");
            assert_eq!(items[0].app.as_ref(), Some(&ayu), "{pin}");
            assert_eq!(glyph(&items[0]), Some(Icon::AppAyugram), "{pin}");
            // and it owns the app's windows
            let items = dock_items(&[pin.to_string()], &apps, &n);
            assert_eq!((items.len(), items[0].windows.clone()), (1, vec![1]), "{pin}");
        }
        // one button even when both spellings are in a list
        let both = dock_items(&["com.ayugram.desktop".into(), "com.ayugram.desktop.desktop".into()], &apps, &n);
        assert_eq!(both.len(), 1);
    }

    #[test]
    fn x_and_x_dot_desktop_match_the_same_app() {
        let apps = vec![app("kitty"), app("firefox")];
        for pin in ["kitty", "kitty.desktop"] {
            let items = dock_items(&[pin.to_string()], &apps, &NiriState::default());
            assert_eq!((items.len(), items[0].key.as_str(), items[0].pinned), (1, "kitty", true), "{pin}");
            assert_eq!(items[0].app.as_ref().map(|a| a.id.as_str()), Some("kitty"));
        }
        let items = dock_items(&["kitty".into(), "kitty.desktop".into(), "firefox".into()], &apps, &NiriState::default());
        assert_eq!(items.len(), 2);
    }

    /// Bar.dc.html: `is-idle` subtle, `is-run` code, `is-on` strong, in both themes three
    /// different brightnesses.
    #[test]
    fn a_glyph_says_idle_running_or_focused() {
        let item = |windows: Vec<u64>, hidden: Vec<u64>, focused| DockItem {
            key: "kitty".into(),
            app: None,
            app_id: "kitty".into(),
            pinned: true,
            windows,
            hidden,
            focused,
        };
        assert_eq!(Light::of(&item(vec![], vec![], false)), Light::Idle);
        assert_eq!(Light::of(&item(vec![1], vec![], false)), Light::Running);
        assert_eq!(Light::of(&item(vec![1], vec![], true)), Light::Focused);
        // only a hidden scratchpad window: running, never the one in focus
        assert_eq!(Light::of(&item(vec![], vec![4], true)), Light::Running);
        for name in ashd_tokens::ThemeName::ALL {
            let t = Theme::get(name);
            let l = |light: Light| tint_at(&t, light.level()).l;
            assert_eq!(tint_at(&t, 2.0), mix(t.code, t.strong, 1.0));
            assert!(l(Light::Idle) < l(Light::Running) && l(Light::Running) < l(Light::Focused), "{name}");
        }
    }

    /// While a popup holds the keyboard niri reports no focused window: the one that gets it back
    /// is still the most recent, whatever its (debounced) timestamp says.
    #[test]
    fn the_window_that_gets_the_focus_back_is_the_most_recent() {
        use ashd_niri::niri_ipc::{Timestamp, Workspace};
        let mut n = NiriState::default();
        n.apply(Event::WorkspacesChanged {
            workspaces: vec![Workspace {
                id: 1,
                idx: 1,
                name: None,
                output: Some("DP-1".into()),
                is_urgent: false,
                is_active: true,
                is_focused: true,
                active_window_id: Some(2),
                mode: Default::default(),
                is_hidden: false,
                fullscreen_window_id: None,
                fullscreen_origin_id: None,
            }],
        });
        let at = |id, secs| Window { focus_timestamp: Some(Timestamp { secs, nanos: 0 }), ..win(id, "kitty", false) };
        n.apply(Event::WindowsChanged { windows: vec![at(1, 90), at(2, 50), at(3, 70)] });
        assert_eq!(windows_mru(&n, "kitty"), vec![2, 1, 3]);
    }

    #[test]
    fn the_button_of_the_rest_speaks_for_the_apps_behind_it() {
        let item = |windows: Vec<u64>, focused| DockItem {
            key: "a".into(),
            app: None,
            app_id: "a".into(),
            pinned: true,
            windows,
            hidden: vec![],
            focused,
        };
        assert_eq!(rest_look(&[item(vec![], false)], Some(1)), (Light::Idle, vec![]));
        assert_eq!(rest_look(&[item(vec![], false), item(vec![3, 4], false)], Some(1)), (Light::Running, vec![(0, false)]));
        assert_eq!(rest_look(&[item(vec![3], true), item(vec![5], false)], Some(3)), (Light::Focused, vec![(0, true)]));
    }
}
