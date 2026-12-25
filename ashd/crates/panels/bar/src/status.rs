//! The status block (kit/mock Bar.png, left): clock and date | cpu, mem | the settings button
//! (network, volume, battery, devices) | "stay awake" while it is on | keyboard layout | now playing | bell.
//!
//! There is no colour for a state: words say what is wrong ("no internet", "38 min"), white says
//! what matters now.

use std::time::Duration;

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::*, px,
};
use ashd_ipc::{CaffeineOp, PanelOp, Request};
use ashd_niri::niri_ipc::{Action, LayoutSwitchTarget};
use ashd_shell_core::{Panel, PanelContext, PanelId, Placement, Slot, frame};
use ashd_svc_network::{
    IfKind, LinkStatus,
    barview::{Glyph, bar_net},
};
use ashd_svc_sysinfo::{BatteryInfo, BatteryStatus, LinkKind, NetState, PowerSample, RaplPower, SysinfoState, power};
use ashd_tokens::metrics::text;
use ashd_ui::{Icon, Theme, icon, icons::level_glyph, kit, light_line, open_line, theme};

use crate::{BoundsStore, btface, control, eased, fixture, geom, ids, is_open, lights, line_up, num, num_width, text_width, tip};

/// Two-letter text for a niri/xkb layout name: `English (US)` → `EN`.
pub fn layout_code(name: &str) -> String {
    const KNOWN: &[(&str, &str)] = &[
        ("english", "EN"),
        ("russian", "RU"),
        ("ukrainian", "UA"),
        ("german", "DE"),
        ("french", "FR"),
        ("spanish", "ES"),
        ("italian", "IT"),
        ("portuguese", "PT"),
        ("polish", "PL"),
        ("czech", "CZ"),
        ("swedish", "SE"),
        ("norwegian", "NO"),
        ("danish", "DK"),
        ("finnish", "FI"),
        ("dutch", "NL"),
        ("greek", "GR"),
        ("turkish", "TR"),
        ("hebrew", "HE"),
        ("arabic", "AR"),
        ("japanese", "JA"),
        ("korean", "KO"),
        ("chinese", "ZH"),
        ("belarusian", "BY"),
        ("georgian", "KA"),
        ("armenian", "HY"),
    ];
    let lower = name.trim().to_ascii_lowercase();
    if let Some((_, code)) = KNOWN.iter().find(|(lang, _)| lower.starts_with(lang)) {
        return code.to_string();
    }
    lower.chars().filter(|c| c.is_alphabetic()).take(2).collect::<String>().to_uppercase()
}

/// CPU readout: whole percent, `7%`, `100%` (at most [`geom::METER_CHARS`] characters).
pub fn cpu_label(fraction: f32) -> String {
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 };
    format!("{:.0}%", (f * 100.0).round())
}

/// Volume readout next to the glyph: `0`..`150`, or `mute`.
pub fn volume_label(percent: u32, muted: bool) -> String {
    if muted { "mute".to_string() } else { percent.min(150).to_string() }
}

/// The draw shown next to the battery: the battery's own watts while discharging, the
/// platform counter (RAPL `psys`, from the root helper) on the charger, else nothing.
pub fn battery_watts(b: &BatteryInfo, rapl: Option<&RaplPower>) -> Option<f32> {
    b.draw_w().or_else(|| rapl.and_then(|r| r.psys_w)).filter(|w| w.is_finite() && *w > 0.0)
}

/// `6.2W`, `14W`.
pub fn watts_label(w: f32) -> String {
    format!("{}W", ashd_svc_sysinfo::power::format_watts(w))
}

/// The percent next to the battery glyph: `9%`, `91%`, `100%`.
pub fn percent_label(b: &BatteryInfo) -> String {
    format!("{}%", b.percent.min(100))
}

/// The bar's battery glyph (the icon set's, LT-Desktop): the level in quarters, or on the
/// charger (charging, held at the charge limit, full) the bolt in place of the fill
/// (LT-States "Charging", "Held at 80%"). The power profile is not drawn on it: quick
/// settings shows it.
pub fn battery_icon(b: &BatteryInfo) -> Icon {
    if b.plugged() { Icon::BatteryCharging } else { Icon::battery(f32::from(b.percent.min(100)) / 100.0, false) }
}

/// From here down a battery in use shows the time it has left instead of the watts.
pub const BATTERY_LOW: u8 = 10;
/// The time left is reckoned with the mean draw of this long, so that it does not jump about.
const STEADY_MS: u64 = 120_000;

/// `38 min`, `1 h 05 min`.
pub fn time_left_label(d: Duration) -> String {
    let mins = (d.as_secs() + 30) / 60;
    if mins >= 60 { format!("{} h {:02} min", mins / 60, mins % 60) } else { format!("{mins} min") }
}

/// A battery that is low and in use.
pub fn battery_is_low(b: &BatteryInfo) -> bool {
    b.percent <= BATTERY_LOW && b.status == BatteryStatus::Discharging
}

/// What stands beside the percent: the draw, or on a low battery the time it has left.
pub fn battery_sub(b: &BatteryInfo, rapl: Option<&RaplPower>, history: &[PowerSample], now_ms: u64) -> Option<String> {
    if battery_is_low(b) {
        let mean = power::avg_peak(history, now_ms.saturating_sub(STEADY_MS)).map(|(avg, _)| avg);
        if let Some(left) = mean.or(b.draw_w()).and_then(|w| b.time_left(w)) {
            return Some(time_left_label(left));
        }
    }
    battery_watts(b, rapl).map(watts_label)
}

/// The number at the bell: nothing without a new notification, `99+` from a hundred.
pub fn unread_label(n: usize) -> String {
    match n {
        0 => String::new(),
        1..=99 => n.to_string(),
        _ => "99+".into(),
    }
}

/// The network as the settings button shows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Net {
    icon: NetIcon,
    text: String,
    /// `text` is a Wi-Fi's name: it may be cut, and goes when room is short.
    name: bool,
    /// Connecting: the glyph breathes.
    pulse: bool,
    shield: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum NetIcon {
    Plain(Icon),
    /// Connected through Wi-Fi: the arcs that are lit, 0 to 2.
    Wifi(u8),
}

/// Lit arcs at a signal strength of 0..=100, the steps of the list in quick settings.
fn wifi_arcs(strength: u8) -> u8 {
    match strength {
        0..=19 => 0,
        20..=44 => 1,
        _ => 2,
    }
}

const NO_INTERNET: &str = "no internet";

/// With the network service up it decides; the sysinfo summary is the fallback while it has not
/// sampled.
fn net_of(svc: &ashd_svc_network::NetworkState, sum: &ashd_svc_sysinfo::NetworkSummary) -> Net {
    if !svc.available {
        let (icon, text) = match (sum.state, sum.kind) {
            (NetState::Connected, LinkKind::Wired) => (Icon::Ethernet, sum.speed_label()),
            (NetState::Connected, LinkKind::Wifi) => (Icon::Wifi, None),
            (NetState::NoInternet, LinkKind::Wifi) => (Icon::WifiOff, Some(NO_INTERNET.into())),
            (NetState::NoInternet, LinkKind::Wired) => (Icon::EthernetOff, Some(NO_INTERNET.into())),
            (NetState::NoCarrier, LinkKind::Wifi) => (Icon::WifiOff, Some("off".into())),
            (NetState::NoCarrier, LinkKind::Wired) => (Icon::EthernetOff, Some("off".into())),
            (NetState::Unknown, _) => (Icon::GlobeOff, None),
        };
        return Net { icon: if icon == Icon::Wifi { NetIcon::Wifi(2) } else { NetIcon::Plain(icon) }, text: text.unwrap_or_default(), name: false, pulse: false, shield: false };
    }
    if let Some(net) = other_link(svc) {
        return net;
    }
    let b = bar_net(svc);
    // (`warn_dot` is how the service says "connected, but no internet")
    let icon = match b.glyph {
        Glyph::Wifi(s) if !b.warn_dot => NetIcon::Wifi(wifi_arcs((s * 100.0).round() as u8)),
        Glyph::Wifi(_) | Glyph::WifiOff => NetIcon::Plain(Icon::WifiOff),
        Glyph::Ethernet if !b.warn_dot => NetIcon::Plain(Icon::Ethernet),
        Glyph::Ethernet | Glyph::EthernetOff => NetIcon::Plain(Icon::EthernetOff),
        Glyph::GlobeOff => NetIcon::Plain(Icon::GlobeOff),
    };
    let ssid = matches!(b.glyph, Glyph::Wifi(_)).then(|| svc.wifi.as_ref()?.active().map(|a| a.ssid.clone())).flatten();
    let (text, name) = match (b.warn_dot, b.text, ssid) {
        (true, ..) => (NO_INTERNET.into(), false),
        (_, Some(text), _) => (text, false),
        (_, None, Some(ssid)) => (ssid, true),
        _ => (String::new(), false),
    };
    Net { icon, text, name, pulse: b.pulse, shield: b.vpn.is_some() }
}

/// The link in use when it is not the service's primary one: that one is down (its cable is out, it
/// was switched off) and the machine is connected through another.
fn other_link(svc: &ashd_svc_network::NetworkState) -> Option<Net> {
    let down = |p: &ashd_svc_network::Primary| matches!(p.status, LinkStatus::Unplugged | LinkStatus::Disconnected | LinkStatus::Unknown);
    if !svc.primary.as_ref().is_none_or(down) {
        return None;
    }
    let shield = svc.vpns.iter().any(|v| v.connected);
    if let Some(ap) = svc.wifi.as_ref().and_then(|w| w.active()) {
        return Some(Net { icon: NetIcon::Wifi(wifi_arcs(ap.strength)), text: ap.ssid.clone(), name: true, pulse: false, shield });
    }
    let primary = svc.primary.as_ref().map(|p| p.ifname.as_str());
    let cable = svc.interfaces.iter().find(|i| i.kind == IfKind::Wired && Some(i.name.as_str()) != primary && i.has_carrier() && !i.ipv4.is_empty())?;
    Some(Net { icon: NetIcon::Plain(Icon::Ethernet), text: cable.speed_short().unwrap_or_default(), name: false, pulse: false, shield })
}

/// Beside the cup when the lid does not put the machine to sleep either.
const AWAKE_LID: &str = "lid";

fn awake_tip(lid: bool) -> &'static str {
    if lid { "Stays awake, also with the lid closed" } else { "Stays awake" }
}

#[derive(Default)]
pub struct BarState {
    /// Highest notification `seq` seen while the notification centre was open.
    pub seen_seq: u64,
    /// Wheel travel on the now-playing control not yet turned into a track change.
    pub media_scroll: f32,
}

/// Everything the status block shows of the services, as it is shown: figures rounded to their
/// text, a meter's line to the percent. The services tell of every sample; the block redraws only
/// when this differs from the last one ([`BarPanel::refresh`]).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Look {
    cpu: String,
    mem: String,
    /// The lines under the two, percent.
    cpu_line: u8,
    mem_line: u8,
    /// Characters the widest memory figure of this machine has.
    mem_chars: usize,
    net: Net,
    /// Percent, muted.
    volume: Option<(u32, bool)>,
    battery: Option<Battery>,
    devices: Vec<btface::Item>,
    /// "Stay awake": also with the lid closed?
    awake: Option<bool>,
    layout: Option<String>,
    /// There is another layout to go to.
    layouts: bool,
    pub(crate) media: Option<(String, bool)>,
    unread: usize,
    dnd: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Battery {
    icon: Icon,
    percent: String,
    sub: Option<String>,
    low: bool,
}

fn percent(fraction: f32) -> u8 {
    if fraction.is_finite() { (fraction.clamp(0.0, 1.0) * 100.0).round() as u8 } else { 0 }
}

/// Characters to keep for the memory figure, so that `9.9G` turning `10.1G` moves nothing: five
/// where it can get there, else the meter's four.
pub fn mem_chars(total: u64) -> usize {
    if total >= 10 << 30 { geom::METER_CHARS + 1 } else { geom::METER_CHARS }
}

impl Look {
    fn battery(sys: &SysinfoState, now_ms: u64) -> Option<Battery> {
        let b = sys.battery.as_ref()?;
        Some(Battery {
            icon: battery_icon(b),
            percent: percent_label(b),
            sub: battery_sub(b, sys.rapl.as_ref(), &sys.power_history, now_ms),
            low: battery_is_low(b),
        })
    }
}

pub struct BarPanel {
    pub ctx: PanelContext,
    pub state: BarState,
    pub(crate) bounds: BoundsStore,
    pub(crate) np: crate::nowplaying::NowPlayingBar,
    pub(crate) look: Look,
}

/// What the services say now.
fn look(ctx: &PanelContext, seen_seq: u64, cx: &gpui::App) -> Look {
    let mut sys = ctx.services.sysinfo.state.read(cx).clone();
    let audio = ctx.services.audio.state.read(cx);
    let mut volume = audio.available.then(|| audio.default_sink()).flatten().map(|d| ((d.volume * 100.0).round() as u32, d.muted));
    let notifications = ctx.services.notifications.state.read(cx);
    let mut unread = notifications.notifications.iter().filter(|n| n.seq > seen_seq).count();
    // nested session only: canned figures
    if let Some(fx) = fixture::from_env() {
        let forced = fx.apply(&mut sys);
        volume = Some(forced.volume);
        unread = unread.max(forced.unread);
    }
    let niri = ctx.niri.read(cx);
    Look {
        cpu: cpu_label(sys.cpu),
        mem: sys.mem_used_label(),
        cpu_line: percent(sys.cpu),
        mem_line: percent(sys.mem_fraction()),
        mem_chars: mem_chars(sys.mem_total),
        net: {
            let net = net_of(ctx.services.network.state.read(cx), &sys.network);
            match (net.icon, fixture::wifi_strength()) {
                (NetIcon::Wifi(_), Some(s)) => Net { icon: NetIcon::Wifi(wifi_arcs(s)), ..net },
                _ => net,
            }
        },
        volume,
        battery: Look::battery(&sys, power::unix_ms()),
        devices: btface::items(ctx.services.bluetooth.state.read(cx)),
        awake: {
            let mode = ctx.services.logind.state.read(cx).awake.mode;
            mode.on().then(|| mode.lid())
        },
        layout: niri.current_layout().map(layout_code).filter(|c| !c.is_empty()),
        layouts: niri.keyboard_layouts.as_ref().is_some_and(|k| k.names.len() > 1),
        media: crate::nowplaying::now_playing_label(ctx.services.mpris.state.read(cx)),
        unread,
        dnd: notifications.dnd,
    }
}

impl BarPanel {
    /// A service has news: redraw if the block shows any of it.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let now = look(&self.ctx, self.state.seen_seq, cx);
        if now != self.look {
            // the mark under the pointer goes or means something else
            if now.awake != self.look.awake {
                tip::hide(&self.ctx.shell, cx);
            }
            self.look = now;
            cx.notify();
        }
    }

    /// Re-render on the minute boundary (the clock), nothing in between.
    fn schedule_clock(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let now = chrono::Local::now();
                let into_minute = now.timestamp_subsec_millis() as u64 + (now.timestamp() % 60) as u64 * 1000;
                let wait = Duration::from_millis(60_000 - into_minute.min(59_999) + 20);
                cx.background_executor().timer(wait).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn mark_seen(&mut self, cx: &gpui::App) {
        if is_open(ids::NOTIFICATION_CENTER, &self.ctx, cx) {
            self.state.seen_seq = self.ctx.services.notifications.state.read(cx).last_seq;
        }
    }

    /// Room for the block with the dock in the middle of the output (all of it before the bar
    /// has been laid out once).
    fn room(&self, cx: &gpui::App) -> f32 {
        self.ctx.display.as_ref().and_then(|d| frame::bar_fit(d.id, cx)).map_or(f32::MAX, |f| f.room())
    }
}

impl Panel for BarPanel {
    const ID: PanelId = PanelId("bar");
    const PLACEMENT: Placement = Placement::Frame(Slot::BarStart);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.services.sysinfo.state, |this: &mut Self, _, cx| this.refresh(cx)).detach();
        cx.observe(&ctx.services.mpris.state, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&ctx.services.audio.state, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&ctx.services.network.state, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&ctx.services.bluetooth.state, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&ctx.services.logind.state, |this, _, cx| this.refresh(cx)).detach();
        cx.observe(&ctx.services.notifications.state, |this, _, cx| {
            this.mark_seen(cx);
            this.refresh(cx);
        })
        .detach();
        // (the keyboard layouts live in niri's state)
        cx.observe(&ctx.niri, |this, _, cx| this.refresh(cx)).detach();
        // The open modal drives the controls' "open" look.
        if let Some(shell) = ctx.shell.entity() {
            cx.observe(&shell, |this, _, cx| {
                this.mark_seen(cx);
                this.refresh(cx);
                cx.notify();
            })
            .detach();
        }
        Self::schedule_clock(cx);
        let bounds = BoundsStore::new(&ctx);
        let look = look(&ctx, 0, cx);
        Self { ctx, state: BarState::default(), bounds, np: crate::nowplaying::NowPlayingBar::new(), look }
    }
}

/// cpu, mem: the caption, the value, the light line under both. It opens nothing.
/// `least`: the room its value always has.
fn meter(caption: &'static str, percent: u8, label: String, least: f32, captions: bool, t: &Theme) -> impl IntoElement {
    line_up(div())
        .id(caption)
        .relative()
        .gap(px(geom::METER_GAP))
        .when(captions, |d| d.child(num(caption, t.subtle, t)))
        .child(num(label, t.fg, t).min_w(px(least)).flex().justify_end())
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(geom::METER_LINE_BOTTOM))
                .child(light_line(f32::from(percent) / 100.0).height(geom::METER_LINE_H)),
        )
}

/// The network's glyph. The Wi-Fi mark fills less of its grid than its neighbours do (14 of 24 units
/// across, the shield 16, the speaker 20), so it is drawn at 20 px: then its ink is as wide as theirs.
fn net_glyph(ic: NetIcon, color: Hsla) -> gpui::Div {
    match ic {
        NetIcon::Wifi(arcs) => level_glyph((Icon::Wifi, lit_arcs(arcs)), geom::WIFI_ICON, geom::ICON, color),
        NetIcon::Plain(Icon::WifiOff) => level_glyph((Icon::WifiOff, Icon::WifiOff), geom::WIFI_ICON, geom::ICON, color),
        NetIcon::Plain(ic) => level_glyph((ic, ic), geom::ICON, geom::ICON, color),
    }
}

/// The dot with this many arcs over it.
fn lit_arcs(arcs: u8) -> Icon {
    match arcs {
        0 => Icon::Wifi0,
        1 => Icon::Wifi1,
        _ => Icon::Wifi,
    }
}

/// A glyph with its text.
fn stat(ic: impl IntoElement) -> gpui::Div {
    div().flex().flex_none().items_center().gap(px(geom::ICON_GAP)).child(ic)
}

impl Render for BarPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let now = chrono::Local::now();
        let Look { cpu, mem, cpu_line, mem_line, mem_chars, net, volume: sink, battery, devices, awake, layout, layouts, unread, dnd, .. } = self.look.clone();

        // ── the texts, and which of them fit ──
        let (time, date) = (now.format("%H:%M").to_string(), now.format("%a %-d %b").to_string());
        let volume = sink.map(|(pct, muted)| volume_label(pct, muted));
        let bell_text = unread_label(unread);
        let title = self.media_title();
        let nw = |s: &str| num_width(s, &t, window);
        let small = |s: &str| text_width(s, &t.font_sans, text::SMALL.0, FontWeight::NORMAL, window);
        // (all glyphs of the mono font are as wide as "0")
        let (cpu_least, mem_least) = (nw(&"0".repeat(geom::METER_CHARS)), nw(&"0".repeat(mem_chars)));
        let widths = geom::Widths {
            date: small(&date),
            caption: nw("cpu"),
            cpu: nw(&cpu).max(cpu_least),
            mem: nw(&mem).max(mem_least),
            net: if net.name { nw(&net.text).min(geom::NAME_MAX) } else { nw(&net.text) },
            net_is_name: net.name,
            shield: net.shield,
            volume: volume.as_deref().map(nw),
            battery: battery.as_ref().map(|b| (nw(&b.percent), b.sub.as_deref().map_or(0.0, nw))),
            battery_low: battery.as_ref().is_some_and(|b| b.low),
            devices: devices.iter().map(|d| d.level.map_or(0.0, |l| nw(&format!("{l}%")))).collect(),
            awake: awake.map(|lid| if lid { nw(AWAKE_LID) } else { 0.0 }),
            layout: layout.as_deref().map_or(0.0, nw),
            title: title.as_deref().map(small),
            unread: nw(&bell_text),
        };
        let form = geom::fit(&widths, self.room(cx));

        // ── clock and date: one button ──
        let calendar_open = is_open(ids::CALENDAR, &self.ctx, cx);
        let clock = control("bar-clock")
            .child({
                let tt = t.clone();
                eased(calendar_open, t.fg_muted, &t, move |c| {
                    let strong = tt.strong;
                    let sans = tt.font_sans.clone();
                    div()
                        .h_full()
                        .flex()
                        .items_center()
                        .gap(px(geom::DATE_GAP))
                        .font_family(tt.font_sans.clone())
                        .child(
                            div()
                                .w(px(geom::TIME_W))
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .border_r_1()
                                .border_color(tt.line)
                                // the minute changes: the digits dip and come back
                                .child(ashd_ui::swap("clock-text", time.clone(), move |p| {
                                    div()
                                        .font_family(sans)
                                        .text_size(px(geom::TIME_SIZE))
                                        .line_height(px(text::LEAD.1))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(strong)
                                        .opacity(p)
                                        .child(time)
                                })),
                        )
                        .when(form.date, |d| {
                            d.child(div().text_size(px(text::SMALL.0)).line_height(px(text::SMALL.1)).whitespace_nowrap().text_color(c).child(date))
                        })
                })
            })
            .child(open_line(calendar_open, cx))
            .child(self.bounds.track("clock"))
            .on_click(cx.listener(|this, _, _, cx| {
                let anchor = this.bounds.anchor("clock", &this.ctx, cx);
                this.ctx.shell.request(Request::Calendar { op: PanelOp::Toggle }, anchor, cx);
            }));

        // ── cpu, mem ──
        let meters = div()
            .h_full()
            .flex()
            .flex_none()
            .gap(px(geom::METERS_GAP))
            .child(meter("cpu", cpu_line, cpu, cpu_least, form.captions, &t))
            .child(meter("mem", mem_line, mem, mem_least, form.captions, &t));

        // ── the settings button ──
        let settings_open = is_open(ids::QUICK_SETTINGS, &self.ctx, cx);
        let settings = {
            let tt = t.clone();
            let devices: Vec<_> = devices.into_iter().take(if form.all_devices { usize::MAX } else { 1 }).collect();
            let on_device = cx.listener(|this, ev: &ClickEvent, _, cx| {
                if ev.is_right_click() {
                    let anchor = this.bounds.anchor("netvol", &this.ctx, cx);
                    this.ctx.shell.request(Request::Bluetooth { op: PanelOp::Open }, anchor, cx);
                }
            });
            lights(settings_open, t.fg_muted, &t, move |c| {
                let t = tt;
                let glyph = |ic: Icon, size: f32| icon(ic, size).text_color(c);
                let mark: AnyElement = if net.pulse {
                    use gpui::AnimationExt as _;
                    net_glyph(net.icon, c)
                        .with_animation("net-pulse", gpui::Animation::new(Duration::from_millis(1200)).repeat(), |g, p| {
                            g.opacity(1.0 - 0.65 * (p * std::f32::consts::PI).sin())
                        })
                        .into_any_element()
                } else {
                    net_glyph(net.icon, c).into_any_element()
                };
                let net_text = Some(SharedString::from(net.text)).filter(|s| !s.is_empty() && (form.net_name || !net.name));
                let net_stat = stat(mark)
                    .children(net_text.map(|s| {
                        let (color, tt) = (t.fg, t.clone());
                        ashd_ui::swap("net-text", s.clone(), move |p| {
                            kit::clip(num(s, color, &tt)).when(net.name, |d| d.max_w(px(geom::NAME_MAX))).opacity(p)
                        })
                    }))
                    .when(net.shield, |d| d.child(glyph(Icon::Shield, geom::SHIELD_ICON)));
                let volume_stat =
                    sink.zip(volume).map(|((pct, muted), text)| {
                        let speaker = Icon::volume_level(pct as f32 / 100.0, muted);
                        stat(level_glyph(speaker, geom::ICON, geom::ICON, c)).child(num(text, t.fg, &t))
                    });
                let battery_stat = battery.map(|b| {
                    stat(glyph(b.icon, geom::BATTERY_ICON))
                        .child(num(b.percent, if b.low { t.strong } else { t.fg }, &t))
                        .children(b.sub.filter(|_| form.battery_sub).map(|s| num(s, t.subtle, &t)))
                });
                let device_stats = (!devices.is_empty()).then(|| {
                    div().id("bar-devices").h_full().flex().items_center().gap(px(geom::SETTINGS_GAP)).on_aux_click(on_device).children(
                        devices.into_iter().map(|d| {
                            stat(glyph(d.glyph, geom::ICON))
                                .children(d.level.map(|l| num(format!("{l}%"), if d.low { t.strong } else { t.fg }, &t)))
                        }),
                    )
                });
                div()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(geom::SETTINGS_GAP))
                    .child(net_stat)
                    .children(volume_stat)
                    .children(battery_stat)
                    .children(device_stats)
            })
        };
        let settings = control("bar-netvol")
            .child(settings)
            .child(open_line(settings_open, cx))
            .child(self.bounds.track("netvol"))
            .on_click(cx.listener(|this, _, _, cx| {
                let anchor = this.bounds.anchor("netvol", &this.ctx, cx);
                this.ctx.shell.request(Request::QuickSettings { op: PanelOp::Toggle }, anchor, cx);
            }));

        // ── stay awake: a cup; with a lid on it, and the word, when the lid does not count either ──
        let awake = awake.map(|lid| {
            let tt = t.clone();
            control("bar-awake")
                .child(lights(false, t.fg_muted, &t, move |c| {
                    stat(icon(if lid { Icon::AwakeLid } else { Icon::Awake }, geom::ICON).text_color(c))
                        .when(lid, |d| d.child(num(AWAKE_LID, tt.fg, &tt)))
                }))
                .child(self.bounds.track("awake"))
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    let at = this.bounds.anchor("awake", &this.ctx, cx).filter(|_| *over);
                    match at.zip(this.ctx.display.as_ref().map(|d| d.id)) {
                        Some((at, display)) => tip::show(display, awake_tip(lid), at, &this.ctx.shell, cx),
                        None => tip::hide(&this.ctx.shell, cx),
                    }
                }))
                .on_click(cx.listener(|this, _, _, cx| {
                    tip::hide(&this.ctx.shell, cx);
                    let anchor = this.bounds.anchor("netvol", &this.ctx, cx);
                    this.ctx.shell.request(Request::Caffeine(CaffeineOp::Show), anchor, cx);
                }))
        });

        // ── keyboard layout (click: the next one) ──
        let layout = layout.map(|code| {
            let tt = t.clone();
            control("bar-layout")
                .when(!layouts, |d| d.cursor_default())
                .child(lights(false, t.fg_muted, &t, move |c| num(code, c, &tt)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ctx.shell.niri_action(Action::SwitchLayout { layout: LayoutSwitchTarget::Next }, cx);
                }))
        });

        // ── now playing ──
        let media = self.media_section(&t, form.title, window, cx);

        // ── bell ──
        let bell_open = is_open(ids::NOTIFICATION_CENTER, &self.ctx, cx);
        let bell = control("bar-bell")
            .child({
                let tt = t.clone();
                lights(bell_open, t.fg_muted, &t, move |c| {
                    let count = !bell_text.is_empty();
                    let color = tt.strong;
                    let bell = icon(if dnd { Icon::BellOff } else { Icon::Bell }, geom::ICON).text_color(c);
                    // Always there, also without a count: the first one then comes in like the next.
                    div().flex().flex_none().items_center().child(bell).child(ashd_ui::swap("bell-count", bell_text.clone(), move |p| {
                        num(bell_text, color, &tt).opacity(p).when(count, |d| d.ml(px(geom::ICON_GAP)))
                    }))
                })
            })
            .child(open_line(bell_open, cx))
            .child(self.bounds.track("bell"))
            .on_click(cx.listener(|this, _, _, cx| {
                let anchor = this.bounds.anchor("bell", &this.ctx, cx);
                this.ctx.shell.request(Request::Notifications { op: PanelOp::Toggle }, anchor, cx);
            }));

        div()
            .id("bar-status")
            .h_full()
            .flex()
            .items_center()
            .gap(px(form.gap))
            .child(clock)
            .child(meters)
            .child(settings)
            .children(awake)
            .children(layout)
            .children(media)
            .child(bell)
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_network::mock::scenario;
    use ashd_svc_sysinfo::NetworkSummary;

    use super::*;

    #[test]
    fn readout_labels_stay_inside_their_slots() {
        assert_eq!(cpu_label(0.0), "0%");
        assert_eq!(cpu_label(0.074), "7%");
        assert_eq!(cpu_label(1.0), "100%");
        assert_eq!(cpu_label(1.7), "100%", "never wider than the slot");
        assert_eq!(cpu_label(f32::NAN), "0%");
        assert_eq!(volume_label(62, false), "62");
        assert_eq!(volume_label(150, false), "150");
        assert_eq!(volume_label(400, false), "150");
        assert_eq!(volume_label(62, true), "mute");
        assert!(cpu_label(1.0).chars().count() <= geom::METER_CHARS);
        assert_eq!([0, 3, 99, 100, 4000].map(unread_label), ["", "3", "99", "99+", "99+"]);
    }

    #[test]
    fn battery_draw_and_glyph() {
        let on_battery = BatteryInfo { percent: 47, status: BatteryStatus::Discharging, power_w: Some(6.162), ..Default::default() };
        assert_eq!(battery_watts(&on_battery, None).map(watts_label).as_deref(), Some("6.2W"));
        let charging = BatteryInfo { status: BatteryStatus::Charging, power_w: Some(25.0), ..on_battery.clone() };
        assert_eq!(battery_watts(&charging, None), None, "charge power is not the draw");
        let psys = RaplPower { psys_w: Some(11.4), ..Default::default() };
        assert_eq!(battery_watts(&charging, Some(&psys)).map(watts_label).as_deref(), Some("11W"));
        // the level in quarters on the battery; the bolt in place of the fill on the charger,
        // also when it holds the charge or is full
        assert_eq!(battery_icon(&on_battery), Icon::Battery50);
        assert_eq!(battery_icon(&BatteryInfo { percent: 4, ..on_battery.clone() }), Icon::Battery0);
        assert_eq!(battery_icon(&BatteryInfo { percent: 18, ..on_battery.clone() }), Icon::Battery25);
        assert_eq!(battery_icon(&BatteryInfo { percent: 100, ..on_battery.clone() }), Icon::Battery100);
        assert_eq!(battery_icon(&charging), Icon::BatteryCharging);
        let held = BatteryInfo { percent: 80, status: BatteryStatus::Unknown, ac_online: Some(true), ..Default::default() };
        assert_eq!(battery_icon(&held), Icon::BatteryCharging);
        let full = BatteryInfo { percent: 100, status: BatteryStatus::Full, ..Default::default() };
        assert_eq!(battery_icon(&full), Icon::BatteryCharging);
        let unplugged = BatteryInfo { ac_online: Some(false), ..on_battery };
        assert_eq!(battery_icon(&unplugged), Icon::Battery50);
        // the percent is as long as it says (the row counts its characters)
        for (p, text) in [(9, "9%"), (91, "91%"), (100, "100%"), (255, "100%")] {
            assert_eq!(percent_label(&BatteryInfo { percent: p, ..Default::default() }), text);
        }
    }

    #[test]
    fn a_low_battery_says_how_long_it_lasts() {
        // BarStates.png "Laptop, 38 minutes left"
        let low = BatteryInfo { percent: 9, status: BatteryStatus::Discharging, power_w: Some(6.2), energy_wh: Some(3.93), ..Default::default() };
        assert_eq!(battery_sub(&low, None, &[], 0).as_deref(), Some("38 min"));
        // the mean of the last minutes, not the moment's draw
        let history = [PowerSample { t_ms: 1000, w: 3.0 }, PowerSample { t_ms: 2000, w: 5.0 }];
        assert_eq!(battery_sub(&low, None, &history, 3000).as_deref(), Some("59 min"));
        // above the mark, or without energy figures: the watts
        assert_eq!(battery_sub(&BatteryInfo { percent: 11, ..low.clone() }, None, &[], 0).as_deref(), Some("6.2W"));
        assert_eq!(battery_sub(&BatteryInfo { energy_wh: None, ..low.clone() }, None, &[], 0).as_deref(), Some("6.2W"));
        let charging = BatteryInfo { status: BatteryStatus::Charging, ..low };
        assert!(!battery_is_low(&charging));
        assert_eq!(battery_sub(&charging, None, &[], 0), None);
        assert_eq!(time_left_label(Duration::from_secs(65 * 60)), "1 h 05 min");
        assert_eq!(time_left_label(Duration::from_secs(20)), "0 min");
    }

    #[test]
    fn the_network_says_it_in_words() {
        let net = |name: &str| net_of(&scenario(name).unwrap(), &NetworkSummary::default());
        // BarStates.png: "1G", "VPN is on", "No internet", "Laptop"
        let n = net("connected");
        assert_eq!((n.icon, n.text.as_str(), n.name, n.shield), (NetIcon::Plain(Icon::Ethernet), "1G", false, false));
        assert!(net("vpn").shield);
        let n = net("limited");
        assert_eq!((n.icon, n.text.as_str(), n.name), (NetIcon::Plain(Icon::EthernetOff), "no internet", false));
        let s = scenario("wifi").unwrap();
        let n = net("wifi");
        assert!(n.name);
        assert_eq!(Some(n.text), s.wifi.as_ref().and_then(|w| w.active()).map(|a| a.ssid.clone()));
        assert!(net("connecting").pulse);
        assert_eq!(net("unplugged").text, "off");
        assert_eq!(net("offline").icon, NetIcon::Plain(Icon::GlobeOff));
    }

    #[test]
    fn a_sample_that_shows_nothing_new_is_no_news() {
        // the figures of two samples of an idle machine
        let shown = |cpu: f32, used: u64| {
            let sys = SysinfoState { cpu, mem_used: used, mem_total: 16 << 30, ..Default::default() };
            (cpu_label(sys.cpu), percent(sys.cpu), sys.mem_used_label(), percent(sys.mem_fraction()))
        };
        assert_eq!(shown(0.0312, 7_190_000_000), shown(0.0349, 7_197_000_000));
        assert_ne!(shown(0.0312, 7_190_000_000), shown(0.0412, 7_190_000_000));
        // battery: 0.02 W more or less is the same text
        let sys = |w: f32| SysinfoState {
            battery: Some(BatteryInfo { percent: 60, status: BatteryStatus::Discharging, power_w: Some(w), ..Default::default() }),
            ..Default::default()
        };
        assert_eq!(Look::battery(&sys(6.21), 0), Look::battery(&sys(6.23), 0));
        assert_ne!(Look::battery(&sys(6.2), 0), Look::battery(&sys(7.2), 0));
    }

    #[test]
    fn the_memory_figure_keeps_its_slot() {
        let gib = |g: f64| (g * (1u64 << 30) as f64) as u64;
        for total in [gib(7.6), gib(15.5), gib(31.2), gib(125.0)] {
            for used in [0.02, 0.3, 0.64, 0.66, 0.79, 1.0] {
                let sys = SysinfoState { mem_total: total, mem_used: (total as f64 * used) as u64, ..Default::default() };
                assert!(sys.mem_used_label().chars().count() <= mem_chars(total), "{}", sys.mem_used_label());
            }
        }
        assert_eq!((mem_chars(gib(7.6)), mem_chars(gib(15.5))), (4, 5));
    }

    #[test]
    fn the_network_is_the_link_in_use() {
        let sum = NetworkSummary::default();
        // Ethernet switched off, Wi-Fi connected
        let mut s = scenario("nm").unwrap();
        s.wifi = scenario("wifi").unwrap().wifi;
        assert_eq!(net_of(&s, &sum).text, "1G", "both up: the primary one");
        s.primary.as_mut().unwrap().status = LinkStatus::Disconnected;
        let n = net_of(&s, &sum);
        assert_eq!((n.text.as_str(), n.name), (s.wifi.as_ref().unwrap().active().unwrap().ssid.as_str(), true));
        assert!(matches!(n.icon, NetIcon::Wifi(_)));
        // Wi-Fi off too: off
        s.wifi = None;
        assert_eq!((net_of(&s, &sum).icon, net_of(&s, &sum).text.as_str()), (NetIcon::Plain(Icon::EthernetOff), "off"));
        // the other way round: Wi-Fi without a network, the cable in
        let mut s = scenario("wifi-disconnected").unwrap();
        s.interfaces.retain(|i| i.kind != IfKind::Wired);
        s.interfaces.extend(scenario("connected").unwrap().interfaces);
        assert_eq!((net_of(&s, &sum).icon, net_of(&s, &sum).text.as_str()), (NetIcon::Plain(Icon::Ethernet), "1G"));
    }

    #[test]
    fn wifi_levels() {
        assert_eq!([0, 19, 20, 44, 45, 100].map(wifi_arcs), [0, 0, 1, 1, 2, 2]);
        // the same steps as the list in quick settings (`AccessPoint::bars`: up to 1, 2, more)
        for strength in 0..=100 {
            let ap = ashd_svc_network::AccessPoint { strength, ..scenario("wifi").unwrap().wifi.unwrap().aps[0].clone() };
            assert_eq!(wifi_arcs(strength), ap.bars().saturating_sub(1).min(2), "{strength}");
        }
        assert_eq!([0, 1, 2].map(lit_arcs), [Icon::Wifi0, Icon::Wifi1, Icon::Wifi]);
        // as wide as the shield beside it, and no more than its own box with the stroke
        let ink = 14.0 / 24.0 * geom::WIFI_ICON;
        assert!(ink >= 16.0 / 24.0 * geom::ICON && ink + 1.6 <= geom::ICON, "{ink}");
    }

    #[test]
    fn layout_codes() {
        assert_eq!(layout_code("English (US)"), "EN");
        assert_eq!(layout_code("Russian"), "RU");
        assert_eq!(layout_code("German (Neo 2)"), "DE");
        assert_eq!(layout_code("Esperanto"), "ES");
        assert_eq!(layout_code(""), "");
    }
}
