//! Quick settings (Lumen boards `QuickSettings`, `SettingsPages`, `DeskSettings`).
//!
//! Owner: quick settings. Contract: ARCHITECTURE.md "Panels" — `QuickSettingsPanel` is
//! registered by `ashd-shell` with `reg.register::<QuickSettingsPanel>()`.
//!
//! A 400 px popup at the left, over the bar. Its first page is a list: Battery (laptops),
//! Ethernet, Wi-Fi, Bluetooth, Night light, Stay awake, Do not disturb, Theme, then the volume, the
//! microphone and the brightness as lines of light and "Sound goes to …". A row opens its
//! [`Page`]; a page has a header with "‹" and its switch, which stays, and a body, which scrolls
//! when the screen is too low for it. Escape and Backspace go one page back, Escape on the first
//! page closes. Lock, log out, reboot and shut down are in the session menu only.
//!
//! Files: `main_page` the list, `network` Ethernet and the "Keep these network settings?" card,
//! `wifi`, `bluetooth`, `display` night light and brightness, `sound`, `battery`, `rows` the
//! shared pieces.
//!
//! [`classic`] is the face of the theme `ash`: the one page of tiles from before Lumen, over the same
//! state (a [`Page`] is the section unfolded there) and the same actions.
//!
//! This crate also hosts what the session panel shares with it: [`power`] (countdown and
//! hold) and [`identity`].
//!
//! Nested sessions only (screenshots): `ASHD_QS_VIEW` opens the panel at a page: `ethernet`,
//! `ethernet-new` (the static profile editor), `wifi`, `wifi-end` (scrolled down),
//! `wifi-password`, `wifi-hidden`, `bluetooth`, `bluetooth-open` (first device unfolded),
//! `night`, `sound`, `battery`.

pub mod classic;
mod awake;
mod battery;
mod bluetooth;
mod display;
mod main_page;
mod network;
mod rows;
mod sound;
mod wifi;
pub mod identity;
pub mod power;
pub mod themes;

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render,
    ScrollHandle, StatefulInteractiveElement as _, Styled as _, Window, div, point, px,
};
use ashd_ipc::{PanelOp, Request, Response};
use ashd_shell_core::{ModalStyle, Panel, PanelContext, PanelId, Placement, Spot};
use ashd_tokens::metrics::popup;
use ashd_ui::{Design, TextInput, TextInputEvent, kit};

/// A slider value the user just set stays on screen for this long, so the node does not
/// jump back to a stale snapshot while the server catches up.
const PENDING_MS: u64 = 400;

/// What the popup shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Main,
    Ethernet,
    Wifi,
    Bluetooth,
    Night,
    Sound,
    Battery,
}

impl Page {
    pub const ALL: [Page; 7] = [Page::Main, Page::Ethernet, Page::Wifi, Page::Bluetooth, Page::Night, Page::Sound, Page::Battery];

    /// The name in the page's header.
    pub fn title(self) -> &'static str {
        match self {
            Page::Main => "",
            Page::Ethernet => "Ethernet",
            Page::Wifi => "Wi-Fi",
            Page::Bluetooth => "Bluetooth",
            Page::Night => "Night light",
            Page::Sound => "Sound",
            Page::Battery => "Battery",
        }
    }
}

/// `ASHD_QS_VIEW`: the page and what is open on it.
fn view_of(name: &str) -> Option<(Page, &str)> {
    let (page, extra) = name.split_once('-').unwrap_or((name, ""));
    Page::ALL.into_iter().find(|p| p.title().to_lowercase().replace('-', "").split(' ').next() == Some(page) && *p != Page::Main).map(|p| (p, extra))
}

/// Panel state (fm rule: everything this region needs lives here).
pub struct QuickSettingsPanelState {
    focus: gpui::FocusHandle,
    page: Page,
    /// What else changes with the theme, read when the panel opens.
    follows: String,
    /// The body of the page (the header stays).
    scroll: ScrollHandle,
    pending_sink: Option<(f32, Instant)>,
    pending_source: Option<(f32, Instant)>,
    /// Warmth the user just set (0..=1 of the slider).
    pending_temp: Option<(f32, Instant)>,
    /// Brightness the user just set, by display id.
    pending_brightness: HashMap<String, (f32, Instant)>,
    /// What is open on the network and Bluetooth pages.
    conn: network::ConnState,
}

pub struct QuickSettingsPanel {
    pub ctx: PanelContext,
    pub state: QuickSettingsPanelState,
    classic: classic::ClassicState,
}

impl Panel for QuickSettingsPanel {
    const ID: PanelId = PanelId("quick-settings");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle::PLAIN);
    /// The theme is picked in a row of this panel: it stays under the pointer and the keys, so that
    /// one can pick the other one again.
    const KEEPS_DESIGN: bool = true;
    const ANCHORS: &'static [&'static str] = &[ashd_shell_core::anchors::names::NETWORK, ashd_shell_core::anchors::names::VOLUME];

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.services.audio.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.notifications.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.sysinfo.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.logind.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.nightlight.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.brightness.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.network.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.bluetooth.state, |this, bt, cx| {
            // A question about a code stands at the top of the page: show the top.
            let asked = bt.read(cx).pairing.as_ref().map(|p| p.seq);
            if asked != this.state.conn.asked {
                this.state.conn.asked = asked;
                this.state.conn.bt_input = None;
                if asked.is_some() {
                    this.state.scroll.set_offset(point(px(0.), px(0.)));
                }
            }
            cx.notify();
        })
        .detach();
        cx.observe(&ctx.services.power_profiles.state, |_, _, cx| cx.notify()).detach();
        let state = QuickSettingsPanelState {
            focus: cx.focus_handle(),
            page: Page::Main,
            follows: String::new(),
            scroll: ScrollHandle::new(),
            pending_sink: None,
            pending_source: None,
            pending_temp: None,
            pending_brightness: HashMap::new(),
            conn: network::ConnState::default(),
        };
        let classic = classic::ClassicState::new(&ctx, cx);
        Self { ctx, state, classic }
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        let open = self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID);
        if let Request::Bluetooth { op } = request {
            // straight to the Bluetooth page (the bar's headphones, right click)
            let here = self.state.page == Page::Bluetooth;
            match (op, open && here) {
                (PanelOp::Close, _) | (PanelOp::Toggle, true) => {
                    if open {
                        self.ctx.shell.close_modal(cx);
                    }
                }
                _ => {
                    self.enter(Page::Bluetooth, cx);
                    if !open {
                        self.ctx.shell.open_modal(Self::ID, None, cx);
                    }
                }
            }
            return Some(Response::Ok);
        }
        let Request::QuickSettings { op } = request else { return None };
        match (op, open) {
            (PanelOp::Open, _) | (PanelOp::Toggle, false) => self.ctx.shell.open_modal(Self::ID, None, cx),
            (PanelOp::Close, _) | (PanelOp::Toggle, true) => self.ctx.shell.close_modal(cx),
        }
        Some(Response::Ok)
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.focus.focus(window, cx);
        if std::env::var_os("ASHD_NESTED").is_some_and(|v| v == "1")
            && let Ok(v) = std::env::var("ASHD_QS_VIEW")
            && let Some((page, extra)) = view_of(&v)
        {
            match (page, self.ctx.shell.face(Self::ID, cx)) {
                (Page::Battery, Design::Classic) => self.classic.battery = true,
                (Page::Night, Design::Classic) => self.classic.night_open = true,
                _ => self.enter(page, cx),
            }
            self.open_extra(page, extra, window, cx);
        }
        if self.ctx.shell.face(Self::ID, cx) == Design::Classic {
            self.classic_open(cx);
        }
        let task = cx.background_executor().spawn(async { themes::follows(&ashd_theme::ApplyTo::load_saved()) });
        cx.spawn(async move |this, cx| {
            let follows = task.await;
            this.update(cx, |this, cx| {
                this.state.follows = follows;
                cx.notify();
            })
            .ok();
        })
        .detach();
        // Re-read the displays (rate-limited in the service) in case a monitor's own buttons were used.
        self.ctx.services.brightness.handle.refresh();
    }

    fn on_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.ctx.shell.face(Self::ID, cx) == Design::Classic {
            // One page: only the Battery view has a way back.
            return std::mem::take(&mut self.classic.battery) && {
                cx.notify();
                true
            };
        }
        if self.shown(cx) == Page::Main {
            return false;
        }
        self.go(Page::Main, window, cx);
        true
    }

    fn on_close(&mut self, cx: &mut Context<Self>) {
        self.state.pending_sink = None;
        self.state.pending_source = None;
        self.state.pending_temp = None;
        self.state.pending_brightness.clear();
        self.enter(Page::Main, cx);
        self.classic_close(cx);
    }
}

// ── small helpers ─────────────────────────────────────────────────────────────

/// Percent for the readout of a value.
fn percent(v: f32) -> String {
    format!("{}", (v * 100.0).round() as i32)
}

/// The value to show: the one the user just dragged to, while it is fresh.
fn effective(device: f32, pending: Option<(f32, Instant)>) -> f32 {
    match pending {
        Some((v, at)) if at.elapsed() < Duration::from_millis(PENDING_MS) => v,
        _ => device,
    }
}

/// Called with the panel by a text field: Enter, Escape.
type Then = fn(&mut QuickSettingsPanel, &mut Window, &mut Context<QuickSettingsPanel>);

impl QuickSettingsPanel {
    fn pending_clear(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(PENDING_MS + 20)).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    /// Start a program through the compositor and make room for it.
    pub(crate) fn run<const N: usize>(&mut self, argv: [&str; N], cx: &mut Context<Self>) {
        self.ctx.shell.spawn(argv.map(str::to_string), cx);
        self.ctx.shell.close_modal(cx);
    }

    /// A text field whose keys work inside a page: Tab and the arrows leave it, Enter and Escape
    /// do what the page says.
    pub(crate) fn text_input(&mut self, hint: &'static str, masked: bool, submit: Then, cancel: Then, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextInput> {
        let input = cx.new(|cx| {
            let mut i = TextInput::new(hint, cx);
            i.set_masked(masked, cx);
            i.set_tab_stop();
            i
        });
        cx.subscribe_in(&input, window, move |this, _, ev: &TextInputEvent, window, cx| match ev {
            TextInputEvent::Tab | TextInputEvent::Down => window.focus_next(cx),
            TextInputEvent::Up => window.focus_prev(cx),
            TextInputEvent::Submit => submit(this, window, cx),
            TextInputEvent::Cancel => {
                cancel(this, window, cx);
                this.state.focus.focus(window, cx);
                cx.notify();
            }
            _ => {}
        })
        .detach();
        input
    }

    /// The page on screen: the first one when what the chosen page is about is not there (any
    /// more): the adapter was pulled, the daemon left.
    pub(crate) fn shown(&self, cx: &App) -> Page {
        let s = &self.ctx.services;
        let there = match self.state.page {
            Page::Main | Page::Sound => true,
            Page::Ethernet => s.network.state.read(cx).available,
            Page::Wifi => {
                let n = s.network.state.read(cx);
                n.wifi.is_some() || network::wifi_link(n).is_some()
            }
            Page::Bluetooth => s.bluetooth.state.read(cx).available,
            Page::Night => display::night_light_visible(s.nightlight.state.read(cx)),
            Page::Battery => s.sysinfo.state.read(cx).battery.is_some(),
        };
        if there { self.state.page } else { Page::Main }
    }

    /// Show `page`; the keyboard starts at its top.
    pub(crate) fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.enter(page, cx);
        self.state.focus.focus(window, cx);
    }

    /// [`Self::go`] before there is a window. Leaving a page ends what only it needs: the fast
    /// throughput samples, the search for devices, whatever was unfolded.
    fn enter(&mut self, page: Page, cx: &mut Context<Self>) {
        let previous = std::mem::replace(&mut self.state.page, page);
        self.classic.page_changed(previous, page);
        let asked = self.state.conn.asked;
        self.state.conn = network::ConnState { asked, ..Default::default() };
        self.state.scroll = ScrollHandle::new();
        let net = &self.ctx.services.network;
        let no_list = net.state.read(cx).wifi.is_none();
        net.handle.set_sampling(page == Page::Ethernet || (page == Page::Wifi && no_list));
        // Opening the list asks for a fresh scan (the service sends at most one every 10 s and
        // re-reads the list either way).
        if page == Page::Wifi && previous != Page::Wifi && !no_list {
            net.handle.wifi_scan();
        }
        if previous == Page::Bluetooth && page != Page::Bluetooth {
            self.ctx.services.bluetooth.handle.stop_discovery();
        }
        cx.notify();
    }

    /// The second half of `ASHD_QS_VIEW`.
    fn open_extra(&mut self, page: Page, extra: &str, window: &mut Window, cx: &mut Context<Self>) {
        match (page, extra) {
            (Page::Ethernet, "new") => self.open_editor(window, cx),
            (Page::Wifi, "end") => {
                // clamped to the end at the next layout
                self.state.conn.wifi_scroll.set_offset(point(px(0.), px(-100_000.)));
            }
            (Page::Wifi, "password") => {
                let net = self.ctx.services.network.state.read(cx);
                let ap = net.wifi.as_ref().and_then(|w| w.aps.iter().find(|a| wifi::row_action(a, w.failure_of(&a.ssid).is_some()) == wifi::RowAction::AskPassword)).cloned();
                if let Some(ap) = ap {
                    self.pick_network(&ap, window, cx);
                }
            }
            (Page::Wifi, "hidden") => self.open_hidden(window, cx),
            (Page::Bluetooth, "open") => {
                let bt = self.ctx.services.bluetooth.state.read(cx);
                self.state.conn.bt_open = bluetooth::ordered(&bt.devices).first().map(|d| d.path.clone());
            }
            _ => {}
        }
    }

    /// One of the page's text fields has the keyboard: Backspace belongs to it.
    fn typing(&self, window: &Window, cx: &App) -> bool {
        self.state.conn.inputs().any(|i| i.focus_handle(cx).is_focused(window))
    }
}

impl Render for QuickSettingsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            Design::Classic => self.render_classic(window, cx).into_any_element(),
            Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl QuickSettingsPanel {
    pub(crate) fn render_lumen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let page = self.shown(cx);
        let card = self.check_card(page, window, cx);
        let blocks: Vec<AnyElement> = match page {
            Page::Main => self.main_page(window, cx),
            Page::Ethernet => self.ethernet_page(window, cx),
            Page::Wifi => self.wifi_page(window, cx),
            Page::Bluetooth => self.bluetooth_page(window, cx),
            Page::Night => self.night_page(window, cx),
            Page::Sound => self.sound_page(window, cx),
            Page::Battery => self.battery_page(window, cx),
        };
        let header = (page != Page::Main).then(|| {
            kit::head_back(page.title(), cx.listener(|this, _, window, cx| this.go(Page::Main, window, cx)), cx).children(self.page_switch(page, cx))
        });
        let scroll = self.state.scroll.clone();
        let blocks: Vec<_> = blocks.into_iter().enumerate().map(|(i, el)| rows::in_view(("qs-block", i), el, &scroll, window, cx)).collect();
        // Never taller than the screen: the header and the white card stay, the body scrolls. It
        // is laid out at its natural height: a column squeezed into less room would shrink its
        // rows and draw them over each other.
        let room = px(rows::OUTLINE);
        let body = div()
            .id("qs-body")
            .min_h(px(0.))
            .my(-room)
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(div().flex().flex_col().flex_none().py(room).children(blocks));
        let place = self.ctx.shell.popup_place(Spot::Left, popup::SETTINGS_W, cx);
        let panel = kit::focus_scope(kit::popup(cx))
            .track_focus(&self.state.focus)
            .key_context("QuickSettings")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "backspace" && this.shown(cx) != Page::Main && !this.typing(window, cx) {
                    cx.stop_propagation();
                    this.go(Page::Main, window, cx);
                }
            }))
            .pt(px(6.))
            .pb(px(12.))
            .children(header)
            .children(card)
            .child(body);
        div().size_full().relative().child(place.put(panel))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_value_wins_only_while_fresh() {
        assert_eq!(effective(0.2, None), 0.2);
        assert_eq!(effective(0.2, Some((0.7, Instant::now()))), 0.7);
        let old = Instant::now().checked_sub(Duration::from_secs(5)).unwrap();
        assert_eq!(effective(0.2, Some((0.7, old))), 0.2);
    }

    #[test]
    fn percent_rounds() {
        assert_eq!(percent(0.62), "62");
        assert_eq!(percent(1.5), "150");
        assert_eq!(percent(0.0), "0");
    }

    #[test]
    fn views_of_the_test_session() {
        assert_eq!(view_of("ethernet"), Some((Page::Ethernet, "")));
        assert_eq!(view_of("wifi-password"), Some((Page::Wifi, "password")));
        assert_eq!(view_of("wifi-end"), Some((Page::Wifi, "end")));
        assert_eq!(view_of("bluetooth-open"), Some((Page::Bluetooth, "open")));
        assert_eq!(view_of("night"), Some((Page::Night, "")));
        assert_eq!(view_of("sound"), Some((Page::Sound, "")));
        assert_eq!(view_of("battery"), Some((Page::Battery, "")));
        assert_eq!((view_of("stay"), view_of("theme")), (None, None), "they have no page");
        assert_eq!((view_of(""), view_of("main"), view_of("nope")), (None, None, None));
    }
}
