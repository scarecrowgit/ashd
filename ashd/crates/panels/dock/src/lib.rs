//! Dock (desk-05 l.1659–1744, sys-04 "Rail and dock"): bordered launcher button, a 1×24
//! separator, then the app buttons — pinned apps (`shell.json` `dock`) followed by other
//! running apps (niri windows matched to desktop entries).
//!
//! App button 34×34, 18px icon (`App::icon_path`, else a stroke glyph). The apps of the
//! glyph table (`ashd_shell_core::apps::DOCK_GLYPHS`: the det-15 kitty / mail / player glyphs,
//! the `rice-icons` marks of Zen, Obsidian, Discord, Spotify, Claude, AyuGram / Telegram and
//! the task monitors, and fm) draw their glyph instead, 19px. States: pinned but not running
//! (glyph in fg-muted / 55 % icon, no indicator: "Dock — several windows of one app"),
//! running (glyph in fg), focused (surface-2 plate, 160 ms standard), hover (surface-2).
//!
//! The indicator ("Dock — several windows of one app", [`model::indicator`]): one 4×2
//! segment per window, at most four, then a mono `+N`; the focused window's segment grows to
//! 10 (14 when it is the only window) and turns accent; windows on this desk are fg, on other
//! desks dimmed; hidden scratchpad windows are not counted. Segments ease (160 ms standard).
//!
//! Click: cycle the app's windows in MRU order ([`cycle`]; launch it when it has none).
//! Middle click: new window. Wheel: cycle. Right click: the menu ([`menu`]) that pins /
//! unpins the app and closes its windows. Hover 300 ms: the window preview ([`preview`]) for two or more windows,
//! else the tooltip ([`tooltip`]). Centred on `DOCK_CENTER_X` of the output.
//!
//! The pins are `ashd_shell_core::dock_pins::pins`: the Nix list of `shell.json` until the user
//! edits it (menu, `ashd dock`), then `<state>/dock.json`.
//!
//! Owner: shell frame.

use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Instant};

pub mod cycle;
pub mod menu;
pub mod model;
pub mod preview;
pub mod thumbs;
pub mod tooltip;
pub use menu::DockMenuPanel;
pub use preview::DockWindowsPanel;
pub use tooltip::DockTooltipPanel;

use gpui::{
    AnyElement, App, ClickEvent, Context, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, ScrollDelta, ScrollEvent, StatefulInteractiveElement as _, Styled as _, Window, div, prelude::*, px,
};
use ashd_ipc::{PanelOp, Request};
use ashd_niri::{NiriState, niri_ipc::Action};
use ashd_shell_core::{
    ModalAnchor, Panel, PanelContext, PanelId, Placement, Slot,
    apps::{app_for_app_id, app_glyph, dock_glyph, pin_app},
    dock_pins, frame,
};
use ashd_svc_apps::App as DesktopApp;
use ashd_tokens::{DockVariant, dock_pins::same_pin, metrics};
use ashd_ui::{
    Icon,
    anim::{EASE_OUT_EXPO, EASE_OUT_QUAD, EASE_STANDARD, timing},
    fx::{follow, hover_wash, mix},
    icon,
    presence::{PresenceList, Timing},
    theme,
};

use model::Seg;

/// Id of the launcher panel (no crate dependency between panels: ids only).
pub const LAUNCHER: PanelId = PanelId("launcher");

/// Geometry and timing (desk-05 l.1659–1682, sys-04 l.~760; the indicator and the preview:
/// "Dock — several windows of one app", "Dock — 40+ windows or tabs").
pub mod geom {
    use std::time::Duration;

    /// Dock row gap (launcher │ apps) and app-button gap.
    pub const GAP: f32 = 10.0;
    pub const APP_GAP: f32 = 4.0;
    /// Bar dock: the row's closest approach to the status block (a long row moves right).
    pub const BAR_MIN_LEFT: f32 = 28.0;
    /// Launcher glyph 15 in a 36 box (`metrics::DOCK_BUTTON`).
    pub const LAUNCHER_ICON: f32 = 15.0;
    pub const SEP_H: f32 = 24.0;
    /// Workspace label in the split dock's launcher pill (desk-06 l.1669): gap 10, index
    /// mono 11 (name / mode: the label size).
    pub const LABEL_GAP: f32 = 10.0;
    pub const LABEL_INDEX_SIZE: f32 = 11.0;
    /// App button of the Ash bar (split / pill docks: 38, `ashd_shell_core::frame::dock_app_size`).
    pub const APP: f32 = 40.0;
    /// The app glyphs in the dock row (`width="19"` in 40 px buttons).
    pub const GLYPH: f32 = 19.0;
    /// The glyph sits this much above the button's centre: room for the indicator under it.
    pub const GLYPH_LIFT: f32 = 2.0;
    /// Opacity of a pinned, not running app's (colour) icon: reads as fg-muted.
    pub const IDLE_OPACITY: f32 = 0.55;
    /// Touchpad pixels per window step (GPUI scales Wayland axis values ×3).
    pub const SCROLL_STEP_PX: f32 = 240.0;

    // ── indicator ("Indicator · under the 44 px dock tile") ──
    /// Segments: 2 high, 3 above the button's bottom, 2 apart.
    pub const IND_H: f32 = 2.0;
    pub const IND_BOTTOM: f32 = 3.0;
    pub const SEG_GAP: f32 = 2.0;
    /// A window 4 wide, the focused one 10, the focused only window 14.
    pub const SEG_W: f32 = 4.0;
    pub const SEG_FOCUSED: f32 = 10.0;
    pub const SEG_ONLY: f32 = 14.0;
    pub const MAX_SEGMENTS: usize = 4;
    /// `+N`: mono 8 / 500, 1 px after the segments.
    pub const COUNT_TEXT: f32 = 8.0;
    pub const COUNT_GAP: f32 = 1.0;
    /// A window on another desk: fg-muted at this opacity (`#696762` on the Ash surface).
    pub const DIM_ALPHA: f32 = 0.65;

    // ── hover ──
    /// Hover a button this long: the preview (two or more windows) or the tooltip.
    pub const HOVER_DELAY: Duration = Duration::from_millis(300);
    /// The pointer outside the button and the preview this long: it closes.
    pub const LEAVE_DELAY: Duration = Duration::from_millis(200);
    /// A preview closed under the pointer stays closed until the pointer leaves the button;
    /// leaves within this time of the close are the surface going away, not the pointer.
    pub const SUPPRESS_SETTLE: Duration = Duration::from_millis(600);
    /// Tooltip: at most this wide; a single window's title is cut after this many chars.
    pub const TIP_MAX_W: f32 = 420.0;
    pub const TIP_TITLE_MAX: usize = 48;

    // ── preview ──
    /// The card's bottom above the bar's top (room for the caret).
    pub const PREVIEW_GAP: f32 = 14.0;
    /// The caret: the lower half of a 10 px diamond (half diagonal 7).
    pub const CARET: f32 = 7.0;
    /// Up to this many windows: cards; more: the list.
    pub const MAX_CARDS: usize = 5;
    /// Cards: 176 × 110, 10 apart, padding 12; the inner width never below the key hints.
    pub const CARD_W: f32 = 176.0;
    pub const CARD_H: f32 = 110.0;
    pub const CARD_GAP: f32 = 10.0;
    pub const CARDS_PAD: f32 = 12.0;
    pub const CARDS_MIN_INNER_W: f32 = 400.0;
    /// The app mark on a card without its picture yet / in the list header / in the pane.
    pub const CARD_MARK: f32 = 24.0;
    pub const LIST_MARK: f32 = 16.0;
    pub const PANE_MARK: f32 = 28.0;
    /// Workspace chip: 16 high, mono 9.5 / 500.
    pub const CHIP_H: f32 = 16.0;
    pub const CHIP_TEXT: f32 = 9.5;
    /// Close buttons: 20 box, 11 glyph.
    pub const CLOSE_BOX: f32 = 20.0;
    pub const CLOSE_ICON: f32 = 11.0;
    /// "New window", "Go", "Move here": the 26 px small button.
    pub const SMALL_BUTTON_H: f32 = 26.0;
    /// Key hint text (sans 11, fg-muted).
    pub const HINT_TEXT: f32 = 11.0;
    /// List: 820 wide, padding 14; the list box a fixed 380, rows 30, group headers 26; the
    /// slot under it (selection bar) 34; the preview pane 220 with a 220 × 138 picture.
    pub const LIST_W: f32 = 820.0;
    pub const LIST_PAD: f32 = 14.0;
    pub const LIST_H: f32 = 380.0;
    pub const ROW_H: f32 = 30.0;
    pub const GROUP_H: f32 = 26.0;
    pub const BAR_SLOT_H: f32 = 34.0;
    pub const PANE_W: f32 = 220.0;
    pub const PANE_H: f32 = 138.0;
    /// Closing more ticked windows than this asks once.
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

/// Windows of `app_id`, most recently focused first (focused window, then
/// `focus_timestamp`, then newest id).
pub fn windows_mru(niri: &NiriState, app_id: &str) -> Vec<u64> {
    let mut v: Vec<_> = niri.windows.values().filter(|w| w.app_id.as_deref() == Some(app_id)).collect();
    v.sort_by(|a, b| {
        b.is_focused
            .cmp(&a.is_focused)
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

/// The app's name as the dock shows it (tooltip, preview header).
pub fn item_name(item: &DockItem) -> String {
    item.app.as_ref().map(|a| a.name.clone()).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| item.app_id.clone())
}

/// The app's mark: the det-15 glyph of the glyph table, else the application's own icon, else
/// the generic stroke glyph. `running` = fg (a not-running app: fg-muted / 55 % icon).
pub fn app_mark(item: &DockItem, running: bool, size: f32, cx: &App) -> AnyElement {
    let t = theme(cx);
    let tint = if running { t.fg } else { t.fg_muted };
    match (dock_glyph(item.app.as_ref(), &item.app_id, &item.key), item.app.as_ref().and_then(|a| a.icon_path.clone())) {
        (Some(g), _) => icon(g, size).text_color(tint).into_any_element(),
        (None, Some(path)) => {
            ashd_ui::theme_icon(path, size).when(!running, |i| i.opacity(geom::IDLE_OPACITY)).into_any_element()
        }
        (None, None) => icon(app_glyph(item.app.as_ref(), &item.app_id), size).text_color(tint).into_any_element(),
    }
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
        }
    }
}

pub struct DockPanel {
    pub ctx: PanelContext,
    pub state: DockState,
    launcher_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// Where each app button was painted (bar-local), for the menu's anchor.
    button_bounds: Rc<RefCell<HashMap<String, gpui::Bounds<gpui::Pixels>>>>,
}

impl DockPanel {
    fn items(&self, cx: &App) -> Vec<DockItem> {
        let apps = self.ctx.services.apps.state.read(cx).apps.clone();
        dock_items(&dock_pins::pins(cx), &apps, self.ctx.niri.read(cx))
    }

    /// Click: cycle the app's windows (most recent first when it does not have the focus);
    /// only hidden windows: bring the newest back; none: launch it.
    fn activate(&self, item: &DockItem, cx: &mut App) {
        if cycle::cycle(&self.ctx.shell, &self.ctx.niri, &item.key, &item.windows, 1, cx) {
            return;
        }
        match item.hidden.first() {
            Some(&id) => self.ctx.shell.niri_action(Action::FocusWindow { id }, cx),
            None => self.launch(item, cx),
        }
    }

    fn launch(&self, item: &DockItem, cx: &App) {
        let what = item.app.as_ref().map(|a| a.id.clone()).unwrap_or_else(|| item.app_id.clone());
        self.ctx.shell.launch(&what, cx);
    }

    /// (number the user sees, name, canvas mode) of the active workspace of this panel's
    /// output (focused one if the output is unknown) — the split dock's launcher pill shows
    /// it. The number skips hidden (scratchpad) workspaces, unlike niri's raw `idx`.
    fn workspace(&self, cx: &App) -> Option<(u8, Option<String>, &'static str)> {
        let niri = self.ctx.niri.read(cx);
        let output = self.output(cx);
        let ws = match output {
            Some(o) => niri.active_workspace(&o),
            None => niri.focused_workspace(),
        }?;
        // a fullscreen workspace is labelled as its desk
        let desk = niri.desk(ws.id).unwrap_or(ws);
        let n = niri.visible_number(desk.id).map_or(desk.idx.max(1), |n| n.min(u8::MAX as usize) as u8);
        let mode = if ashd_niri::is_fullscreen_workspace(ws) {
            "fullscreen"
        } else if niri.is_canvas(ws.id) {
            "canvas"
        } else {
            "scroll"
        };
        Some((n, desk.name.clone(), mode))
    }

    /// This panel's niri output, once known.
    fn output(&self, cx: &App) -> Option<String> {
        self.ctx.display.as_ref().and_then(|d| self.ctx.shell.display(d.id, cx)).and_then(|d| d.output)
    }

    fn launcher_anchor(&self, cx: &App) -> Option<ModalAnchor> {
        let b = self.launcher_bounds.get()?;
        let info = self.ctx.shell.display(self.ctx.display.as_ref()?.id, cx)?;
        Some(info.bar_to_output(b, theme(cx)))
    }

    /// The button of `key`, output-local (popup anchors).
    fn button_anchor(&self, key: &str, cx: &App) -> Option<ModalAnchor> {
        let bounds = self.button_bounds.borrow().get(key).copied()?;
        let info = self.ctx.shell.display(self.ctx.display.as_ref()?.id, cx)?;
        Some(info.bar_to_output(bounds, theme(cx)))
    }

    /// Right click: the pin / unpin menu above the button.
    fn open_menu(&self, item: &DockItem, cx: &mut App) {
        let anchor = self.button_anchor(&item.key, cx);
        let target = menu::MenuTarget {
            key: item.key.clone(),
            pinned: item.pinned,
            display: self.ctx.display.as_ref().map(|d| d.id),
            windows: item.windows.iter().chain(&item.hidden).copied().collect(),
        };
        menu::begin(target, anchor, &self.ctx.shell, cx);
    }

    fn hide_tooltip(&self, cx: &mut App) {
        if let Some(d) = &self.ctx.display {
            tooltip::hide(d.id, &self.ctx.shell, cx);
        }
    }

    /// The pointer entered / left the button of `key`.
    fn hover(&mut self, key: &str, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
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

    /// The pointer rested on a button: the preview (two or more windows), else the tooltip.
    fn hover_elapsed(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.state.hovered.clone() else { return };
        // another popup is up (the bar is under it): leave it alone
        if self.ctx.shell.modal(cx).is_some() {
            return;
        }
        let Some(item) = self.items(cx).into_iter().find(|i| i.key == key) else { return };
        let Some(display) = self.ctx.display.as_ref().map(|d| d.id) else { return };
        let anchor = self.button_anchor(&key, cx);
        if item.windows.len() >= 2 {
            if !preview::suppressed(&key, cx) {
                self.hide_tooltip(cx);
                let target =
                    preview::Target { item, display: Some(display), output: self.output(cx), icon: anchor };
                preview::begin(target, &self.ctx.shell, cx);
            }
        } else if let Some(anchor) = anchor {
            let title = item
                .windows
                .first()
                .and_then(|id| self.ctx.niri.read(cx).windows.get(id))
                .and_then(|w| w.title.clone());
            tooltip::show(display, tooltip::text(&item_name(&item), title.as_deref()), anchor, &self.ctx.shell, cx);
        }
    }
}

impl Panel for DockPanel {
    const ID: PanelId = PanelId("dock");
    const PLACEMENT: Placement = Placement::Frame(Slot::BarCenter);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        // Re-render only when the dock's inputs change (not on every window move): windows,
        // their apps, focus and workspaces (the indicator's here / elsewhere), and (split
        // dock: the launcher pill's label) the active workspace of this output.
        type Key = (
            Vec<(u64, Option<String>, bool, Option<u64>)>,
            (Option<u64>, Option<u64>),
            Vec<u64>,
            Option<(u8, Option<String>, &'static str)>,
        );
        cx.observe(&ctx.niri, {
            let mut last: Option<Key> = None;
            move |this: &mut Self, niri, cx| {
                let n = niri.read(cx);
                let mut wins: Vec<_> = n.windows.values().map(|w| (w.id, w.app_id.clone(), w.is_focused, w.workspace_id)).collect();
                wins.sort_unstable();
                let mut hidden: Vec<u64> = n.workspaces.values().filter(|w| w.is_hidden).map(|w| w.id).collect();
                hidden.sort_unstable();
                let here = model::here_desk(n, this.output(cx).as_deref());
                let key = (wins, (here, model::current_window(n)), hidden, this.workspace(cx));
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
        Self { ctx, state: DockState::default(), launcher_bounds: Default::default(), button_bounds: Default::default() }
    }
}

impl Render for DockPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let pins = dock_pins::pins(cx);
        let items = self.items(cx);
        let (fg, muted, s2, accent) = (t.fg, t.fg_muted, t.surface_2, t.accent);
        let dim = ashd_ui::alpha(muted, geom::DIM_ALPHA);
        let niri = self.ctx.niri.read(cx);
        let here = model::here_desk(niri, self.output(cx).as_deref());
        // per window: on this desk?
        let on_here: HashMap<u64, bool> =
            niri.windows.values().map(|w| (w.id, here.is_some() && model::window_desk(niri, w) == here)).collect();
        let focused_window = model::current_window(niri);

        let now = Instant::now();
        self.state.items.sync(now, items.iter().map(|i| (i.key.clone(), i.clone())));
        if self.state.items.is_animating(now) {
            window.request_animation_frame();
        }
        let shown: Vec<_> = self.state.items.entries(now).to_vec();

        let launcher_open = self.ctx.shell.modal(cx).is_some_and(|m| m.panel == LAUNCHER);
        let bounds = self.launcher_bounds.clone();
        let launcher = div()
            .id("dock-launcher")
            .relative()
            .flex_none()
            .size(px(metrics::DOCK_BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .border_color(t.line)
            .rounded(t.radius_control)
            .cursor_pointer()
            .when(launcher_open, |d| d.bg(s2).border_color(accent))
            .when(!launcher_open, |d| d.child(hover_wash(s2, None, t.radius_control)))
            .child(icon(Icon::Grid, geom::LAUNCHER_ICON).text_color(fg))
            .child(
                gpui::canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {}).absolute().top_0().left_0().size_full(),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                let anchor = this.launcher_anchor(cx);
                this.ctx.shell.request(Request::Launcher { op: PanelOp::Toggle, mode: None }, anchor, cx);
            }));

        let app_size = frame::dock_app_size(&t);
        // The apps' width as laid out now (slots grow in and shrink away with the presence).
        let apps_w = shown.iter().map(|e| (app_size + geom::APP_GAP) * e.presence.movement(now)).sum::<f32>() - geom::APP_GAP;
        let buttons = shown.into_iter().map(|entry| {
            let (fade, grow, alive) = (entry.presence.value(now), entry.presence.movement(now), entry.is_present());
            let item = entry.value;
            let running = item.running();
            let icon_el = app_mark(&item, running, if dock_glyph(item.app.as_ref(), &item.app_id, &item.key).is_some() { geom::GLYPH } else { metrics::icon_size::DOCK }, cx);
            // The indicator: a segment per window (at most four) and the +N of the rest.
            let wins: Vec<(u64, bool, bool)> = item
                .windows
                .iter()
                .map(|id| (*id, on_here.get(id).copied().unwrap_or(false), focused_window == Some(*id)))
                .collect();
            let ind = model::indicator(&wins);
            let n = wins.len();
            let indicator = (!ind.segments.is_empty()).then(|| {
                let segments = ind.segments.iter().map(|&(id, seg)| {
                    // fg here, dimmed elsewhere; the focused one eases from that to accent
                    let base = if on_here.get(&id).copied().unwrap_or(false) { fg } else { dim };
                    let wide = model::segment_width(Seg::Focused, n);
                    follow(
                        gpui::ElementId::NamedInteger("dock-seg".into(), id),
                        if seg == Seg::Focused { 1.0 } else { 0.0 },
                        Timing::new(timing::DOCK_INDICATOR, EASE_STANDARD),
                        move |p| {
                            div().flex_none().h(px(geom::IND_H)).w(px(geom::SEG_W + (wide - geom::SEG_W) * p)).bg(mix(base, accent, p))
                        },
                    )
                });
                div()
                    .absolute()
                    .bottom(px(geom::IND_BOTTOM))
                    .left_0()
                    .right_0()
                    .h(px(geom::IND_H))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(geom::SEG_GAP))
                    .children(segments)
                    .when(ind.extra > 0, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .ml(px(geom::COUNT_GAP))
                                .font_family(t.font_mono.clone())
                                .text_size(px(geom::COUNT_TEXT))
                                .line_height(px(geom::IND_H))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(muted)
                                .child(format!("+{}", ind.extra)),
                        )
                    })
            });
            let focused = item.focused;
            let (click, aux, wheel) = (item.clone(), item.clone(), item.clone());
            let bounds = self.button_bounds.clone();
            let bounds_key = item.key.clone();
            let radius = t.radius_control;
            let key = item.key.clone();
            let hover_key = item.key.clone();
            // The focused app's plate fades in / out with the indicator (160 ms standard).
            let plate = follow(
                gpui::SharedString::from(format!("dock-plate-{key}")),
                if focused { 1.0 } else { 0.0 },
                Timing::new(timing::DOCK_INDICATOR, EASE_STANDARD),
                move |p| div().absolute().top_0().left_0().size_full().rounded(radius).bg(mix(gpui::transparent_black(), s2, p)),
            )
            .fade();
            let button = div()
                .id(gpui::SharedString::from(format!("dock-app-{key}")))
                .relative()
                .flex_none()
                .size(px(app_size))
                .flex()
                .items_center()
                .justify_center()
                .rounded(t.radius_control)
                .when(alive, |d| d.cursor_pointer())
                .child(plate)
                .child(hover_wash(s2, None, radius))
                .child(div().flex_none().mb(px(2. * geom::GLYPH_LIFT)).child(icon_el))
                .children(indicator)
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
                        this.activate(&click, cx);
                    }
                }))
                .on_aux_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    if !alive {
                        return;
                    }
                    this.hide_tooltip(cx);
                    if ev.is_middle_click() {
                        this.launch(&aux, cx);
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
            // away); the slot's margin carries the gap so a vanished app leaves no hole.
            div()
                .flex_none()
                .h(px(app_size))
                .w(px(app_size * grow))
                .ml(px(geom::APP_GAP * grow))
                .overflow_hidden()
                .opacity(fade)
                .child(button)
        });

        let has_apps = !pins.is_empty() || self.ctx.niri.read(cx).windows.values().any(|w| w.app_id.is_some());
        let apps = div().flex().flex_none().items_center().ml(px(-geom::APP_GAP)).children(buttons);
        let sep = || div().flex_none().w(px(1.)).h(px(geom::SEP_H)).bg(t.line);
        match t.dock {
            DockVariant::Bar => {
                // The centre slot starts after the status block: centre the row on
                // DOCK_CENTER_X of the output, but never closer than BAR_MIN_LEFT to the
                // status block: a long row (many apps) grows to the right instead.
                let row_w = metrics::DOCK_BUTTON + if has_apps { 2. * geom::GAP + 1. + apps_w.max(0.) } else { 0. };
                let left = bar_row_left(row_w);
                div().size_full().relative().overflow_hidden().child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(left))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(geom::GAP))
                        .child(launcher)
                        .when(has_apps, |d| d.child(sep()))
                        .child(apps),
                )
            }
            // Ink / Moss (desk-06 l.1664): launcher pill (launcher + "02 code scroll") and
            // the apps pill, spread like CSS `space-between` together with the mode pill
            // that follows this view (the last spacer's −gap margin makes both spaces equal).
            DockVariant::Split => {
                let ws = self.workspace(cx);
                let (fg, muted) = (t.fg, t.fg_muted);
                let text = |s: String, size: f32, color: Hsla| {
                    div()
                        .flex_none()
                        .font_family(t.font_mono.clone())
                        .text_size(px(size))
                        .line_height(px((size * 1.3).round()))
                        .text_color(color)
                        .child(t.label_text(&s))
                };
                let label = div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(geom::LABEL_GAP))
                    .children(ws.as_ref().map(|(n, _, _)| text(format!("{n:02}"), geom::LABEL_INDEX_SIZE, fg)))
                    .children(
                        ws.as_ref()
                            .and_then(|(_, n, _)| n.clone())
                            .filter(|n| !n.is_empty())
                            .map(|n| text(n, metrics::type_scale::LABEL.0, muted)),
                    )
                    .child(text(ws.as_ref().map_or("scroll", |w| w.2).into(), metrics::type_scale::LABEL.0, muted));
                let pill = || {
                    frame::frame_box(&t).flex_none().h_full().px(px(frame::SPLIT_PILL_PAD_X)).flex().items_center().gap(px(frame::PILL_GAP))
                };
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .child(pill().child(launcher).child(label))
                    .child(div().flex_1())
                    .when(has_apps, |d| d.child(pill().child(apps)))
                    .child(div().flex_1().mr(-t.gap))
            }
            // Midnight / Dusk (desk-07 l.1631): launcher │ apps inside the dock pill that
            // shell-core draws around this view and the mode switch.
            DockVariant::Pill => div()
                .h_full()
                .flex()
                .items_center()
                .gap(px(frame::PILL_GAP))
                .child(launcher)
                .when(has_apps, |d| d.child(sep()).child(apps)),
        }
    }
}

/// Left edge of the Bar dock's row inside the centre slot (which starts at the status
/// block's right edge): centred on `DOCK_CENTER_X`, clamped to `geom::BAR_MIN_LEFT`.
fn bar_row_left(row_w: f32) -> f32 {
    (metrics::DOCK_CENTER_X - metrics::STATUS_W - row_w / 2.).max(geom::BAR_MIN_LEFT)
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
    fn bar_row_is_centred_until_it_would_reach_the_status_block() {
        let centre = metrics::DOCK_CENTER_X - metrics::STATUS_W;
        // a short row: centred on DOCK_CENTER_X, as before
        assert_eq!(bar_row_left(200.), centre - 100.);
        // 14 apps (launcher, separator, 14 × 38 − 4): it would start left of the slot
        let long = metrics::DOCK_BUTTON + 2. * geom::GAP + 1. + 14. * (geom::APP + geom::APP_GAP) - geom::APP_GAP;
        assert!(centre - long / 2. < geom::BAR_MIN_LEFT);
        assert_eq!(bar_row_left(long), geom::BAR_MIN_LEFT);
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
            // pin it (the menu's "Pin to dock") ...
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
}
