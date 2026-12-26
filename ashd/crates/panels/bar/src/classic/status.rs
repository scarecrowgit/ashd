//! Status block (desk-05 l.1590–1658, det-12 network states): clock + date │ cpu, mem │
//! network + volume + battery (one control) │ layout chip, bell. The cpu / mem pair is the flip slot (board
//! "Status bar — flip slot"): with a Bluetooth audio device connected (or a device pinned)
//! it rolls to the device batteries every 10 s, on a click or a wheel notch; a right click
//! opens quick settings at the Bluetooth section.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render, ScrollDelta,
    ScrollEvent, StatefulInteractiveElement as _, Styled as _, Task, Window, div, prelude::*, px, relative,
};
use ashd_ipc::{PanelOp, Request};
use ashd_niri::niri_ipc::{Action, LayoutSwitchTarget};
use ashd_shell_core::{Panel, PanelContext, PanelId, Placement, Slot};
use ashd_svc_sysinfo::{BatteryInfo, LinkKind, NetState, RaplPower};
use ashd_svc_network::barview::{Glyph, Tone, bar_net};
use ashd_ui::{Icon, icon, theme};

use crate::{
    BoundsStore, btface, caps, fixture,
    flip::{Face, Flip, roll_frame},
    geom, hover_layer, ids, is_open, open_layer, sep, slot,
};

/// Two-letter chip text for a niri/xkb layout name: `English (US)` → `EN`.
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

/// CPU readout: whole percent, `7%`, `100%` (never wider than [`geom::CPU_CHARS`]).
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

/// `6.2W`, `14W` (never wider than [`geom::WATTS_CHARS`]).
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

/// The third group of the network + volume control: glyph, percent, the draw, at the
/// volume group's rhythm (see [`geom::battery_width`]). Colour only when it needs you: `warn`
/// at ≤ 20 %, `err` at ≤ 10 %, never while charging; the glyph is `accent` on the charger.
fn battery_indicator(b: &BatteryInfo, percent: bool, watts: Option<f32>, t: &ashd_ui::Theme) -> Div {
    let tone = ashd_ui::BatteryTone::of(b.percent, b.charging());
    let color = tone.text(t);
    let glyph_color = match tone {
        ashd_ui::BatteryTone::Low | ashd_ui::BatteryTone::Critical => color,
        _ if b.plugged() => t.accent,
        _ => color,
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(geom::ICON_GAP))
        .child(icon(battery_icon(b), geom::STATUS_ICON).text_color(glyph_color))
        .when(percent, |d| d.child(caps(percent_label(b), geom::VALUE_SIZE, color, t)))
        // the draw changes every few seconds: a box of its common width, the text centred
        .children(watts.map(|w| caps(watts_label(w), geom::VALUE_SIZE, t.fg_muted, t).min_w(px(geom::text_w(geom::WATTS_CHARS))).flex().justify_center()))
}

#[derive(Default)]
pub struct BarState {
    /// Highest notification `seq` seen while the notification centre was open.
    pub seen_seq: u64,
    /// Wheel travel on the now-playing control not yet turned into a track change.
    pub media_scroll: f32,
}

pub struct BarPanel {
    pub ctx: PanelContext,
    pub state: BarState,
    pub(crate) bounds: BoundsStore,
    pub(crate) np: crate::nowplaying::NowPlayingBar,
    /// The flip slot: which face, when it flips ([`Flip`]); the Bluetooth face's content;
    /// the wake-up for the next flip; wheel travel not yet turned into a flip.
    flip: Flip,
    bt_face: btface::Model,
    flip_task: Option<Task<()>>,
    /// The redraw for the progress line's next pixel.
    flip_line_task: Option<Task<()>>,
    flip_scroll: f32,
}

impl BarPanel {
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

    /// Bluetooth changed: the face's content, and whether there is a second face at all.
    /// Redraws only when what the face shows changed (RSSI updates while scanning do not).
    fn sync_flip(&mut self, cx: &mut Context<Self>) {
        let m = btface::model(self.ctx.services.bluetooth.state.read(cx));
        if m == self.bt_face {
            return;
        }
        let now = Instant::now();
        self.flip.set_available(m.available, now);
        if m.available
            && let Some(face) = fixture::forced_face()
        {
            self.flip.force(face, now);
        }
        self.bt_face = m;
        self.schedule_flip(cx);
        cx.notify();
    }

    /// Wake up for the next flip (or the end of a hold); nothing while there is no second
    /// face or the pointer rests on the slot.
    fn schedule_flip(&mut self, cx: &mut Context<Self>) {
        let Some(wait) = self.flip.next_wake(Instant::now()) else {
            self.flip_task = None;
            return;
        };
        self.flip_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait + Duration::from_millis(5)).await;
            this.update(cx, |this, cx| {
                this.flip.tick(Instant::now());
                this.schedule_flip(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    fn flip_now(&mut self, cx: &mut Context<Self>) {
        self.flip.click(Instant::now());
        self.schedule_flip(cx);
        cx.notify();
    }

    /// One wheel notch (or `NOW_PLAYING_SCROLL_PIXELS` of touchpad travel) flips.
    fn flip_scroll(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let notches = match ev.delta {
            ScrollDelta::Lines(l) => l.y,
            ScrollDelta::Pixels(p) => f32::from(p.y) / geom::NOW_PLAYING_SCROLL_PIXELS,
        };
        self.flip_scroll += notches;
        if self.flip_scroll.trunc() != 0.0 {
            self.flip_scroll = 0.0;
            self.flip_now(cx);
        }
    }

    /// The cpu / mem pair, or the flip slot around it (the pair's exact width, so the row
    /// never changes).
    fn flip_slot(&mut self, system: Div, gap: f32, t: &ashd_ui::Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let now = Instant::now();
        if self.flip.tick(now) {
            self.schedule_flip(cx);
        }
        if !self.flip.available() && self.flip.roll(now).is_none() {
            self.bounds.forget("flip", cx);
            return system.into_any_element();
        }
        let slot_w = geom::flip_slot_w(gap);
        let items = btface::fit(self.bt_face.items.clone(), slot_w);
        let bt = btface::face(&items, t);
        let reduced = ashd_ui::anim::reduced_motion();
        let (sys_at, bt_at) = match self.flip.roll(now) {
            Some((from, p)) => {
                window.request_animation_frame();
                let (old, new) = roll_frame(p, reduced);
                if from == Face::System { (Some(old), Some(new)) } else { (Some(new), Some(old)) }
            }
            None if self.flip.face() == Face::System => (Some((0.0, 1.0)), None),
            None => (None, Some((0.0, 1.0))),
        };
        let place = |el: Div, (y, o): (f32, f32)| div().absolute().left_0().top(relative(y)).w(px(slot_w)).h_full().flex().items_center().opacity(o).child(el);
        let faces = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .children(sys_at.map(|at| place(system, at)))
            .children(bt_at.map(|at| place(bt, at)));
        let available = self.flip.available();
        let up = self.flip.face();
        // the pager: accent = the face that is up; a device at ≤ 10 % lights the other dot in
        // err while the system face shows
        let dot = |c| div().size(px(geom::PAGER_DOT)).flex_none().bg(c);
        let bt_dot = if up == Face::Bluetooth {
            t.accent
        } else if self.bt_face.low {
            t.err
        } else {
            t.line
        };
        let pager = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(-(geom::pager_offset(gap) + geom::PAGER_DOT)))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(geom::PAGER_GAP))
            .child(dot(if up == Face::System { t.accent } else { t.line }))
            .child(dot(bt_dot));
        let progress = self.flip.progress(now);
        self.flip_line_task = self.flip.line_wake(now, slot_w).map(|wait| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
        });
        let line = div().absolute().left_0().bottom(px(geom::FLIP_LINE_BOTTOM)).h(px(1.)).w(px((slot_w * progress).round())).bg(t.line);
        div()
            .id("bar-flip")
            .relative()
            .flex_none()
            .h_full()
            .w(px(slot_w))
            .child(faces)
            .when(available, |d| {
                d.cursor_pointer()
                    .child(pager)
                    .when(progress > 0.0, |d| d.child(line))
                    .child(self.bounds.track("flip"))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.flip.set_hovered(*hovered, Instant::now());
                        this.schedule_flip(cx);
                        cx.notify();
                    }))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.flip_now(cx)))
                    .on_aux_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                        if ev.is_right_click() {
                            let anchor = this.bounds.anchor("flip", &this.ctx, cx);
                            this.ctx.shell.request(Request::Bluetooth { op: PanelOp::Open }, anchor, cx);
                        }
                    }))
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| this.flip_scroll(ev, cx)))
            })
            .into_any_element()
    }

    fn mark_seen(&mut self, cx: &gpui::App) {
        if is_open(ids::NOTIFICATION_CENTER, &self.ctx, cx) {
            self.state.seen_seq = self.ctx.services.notifications.state.read(cx).last_seq;
        }
    }
}

impl Panel for BarPanel {
    const ID: PanelId = PanelId("bar");
    const PLACEMENT: Placement = Placement::Frame(Slot::BarStart);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.services.sysinfo.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.mpris.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.audio.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.network.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.bluetooth.state, |this, _, cx| this.sync_flip(cx)).detach();
        cx.observe(&ctx.services.notifications.state, |this, _, cx| {
            this.mark_seen(cx);
            cx.notify();
        })
        .detach();
        // Keyboard layouts live in niri state; re-render only when they change.
        cx.observe(&ctx.niri, {
            let mut last = None;
            move |_, niri, cx| {
                let kb = niri.read(cx).keyboard_layouts.clone();
                if kb != last {
                    last = kb;
                    cx.notify();
                }
            }
        })
        .detach();
        // The open modal drives the controls' "open" look.
        if let Some(shell) = ctx.shell.entity() {
            cx.observe(&shell, |this, _, cx| {
                this.mark_seen(cx);
                cx.notify();
            })
            .detach();
        }
        Self::schedule_clock(cx);
        let bounds = BoundsStore::new(&ctx);
        let mut this = Self {
            ctx,
            state: BarState::default(),
            bounds,
            np: crate::nowplaying::NowPlayingBar::new(),
            flip: Flip::new(Instant::now()),
            bt_face: btface::Model::default(),
            flip_task: None,
            flip_line_task: None,
            flip_scroll: 0.0,
        };
        this.sync_flip(cx);
        this
    }
}

impl Render for BarPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let now = chrono::Local::now();
        let mut sys = self.ctx.services.sysinfo.state.read(cx).clone();
        let audio = self.ctx.services.audio.state.read(cx);
        let mut sink = audio.available.then(|| audio.default_sink().cloned()).flatten().map(|d| ((d.volume * 100.0).round() as u32, d.muted));
        let notifications = self.ctx.services.notifications.state.read(cx);
        let mut unread = notifications.notifications.iter().any(|n| n.seq > self.state.seen_seq);
        // nested session only: force every readout to its widest value
        if let Some(fx) = fixture::from_env() {
            let forced = fx.apply(&mut sys);
            sink = Some(forced.volume);
            unread |= forced.unread;
        }
        let niri = self.ctx.niri.read(cx);
        let layout = niri.current_layout().map(layout_code);
        let layouts = niri.keyboard_layouts.as_ref().map(|k| k.names.len()).unwrap_or(0);
        let (fg, muted) = (t.fg, t.fg_muted);

        // ── clock ──
        let clock_open = is_open(ids::CALENDAR, &self.ctx, cx);
        let clock = div()
                .id("bar-clock")
                .relative()
                .flex_none()
                .h(px(geom::CONTROL_H))
                .px(px(4.))
                .flex()
                .flex_col()
                .justify_center()
                .cursor_pointer()
                .child(open_layer(clock_open, &t))
                .child({
                    // the minute changes: the digits dip and come back (120 ms)
                    let (mono, text) = (t.font_mono.clone(), now.format("%H:%M").to_string());
                    ashd_ui::swap("clock-text", text.clone(), move |p| {
                        div()
                            .font_family(mono)
                            .text_size(px(geom::CLOCK_SIZE))
                            .line_height(px(geom::CLOCK_SIZE * geom::CLOCK_LINE))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(fg)
                            .opacity(p)
                            .child(text)
                    })
                })
                .child(
                    caps(now.format("%a %-d %b").to_string(), geom::DATE_SIZE, muted, &t)
                        .line_height(px(geom::DATE_SIZE * geom::CLOCK_LINE + 1.)),
                )
                .child(self.bounds.track("clock"))
                .on_click(cx.listener(|this, _, _, cx| {
                    let anchor = this.bounds.anchor("clock", &this.ctx, cx);
                    this.ctx.shell.request(Request::Calendar { op: PanelOp::Toggle }, anchor, cx);
                }));

        // ── cpu / mem ──
        let meter_group = |caption: &str, value: f32, text: String, chars: usize| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(geom::METER_GAP))
                .child(caps(caption.to_string(), geom::CAPTION_SIZE, muted, &t))
                .child(ashd_ui::meter(value, geom::METER_W, cx))
                .child(slot(text, chars, geom::VALUE_SIZE, fg, &t))
        };
        let cpu = meter_group("cpu", sys.cpu, cpu_label(sys.cpu), geom::CPU_CHARS);
        let mem = meter_group("mem", sys.mem_fraction(), sys.mem_used_label(), geom::MEM_CHARS);

        // ── network + volume (one control: opens quick settings) ──
        let net = &sys.network;
        let (net_icon, net_color, net_text, net_text_color, warn_dot) = match (net.state, net.kind) {
            (NetState::Connected, LinkKind::Wired) => (Icon::Ethernet, fg, net.speed_label(), fg, false),
            (NetState::Connected, LinkKind::Wifi) => (Icon::Wifi, fg, None, fg, false),
            (NetState::NoInternet, kind) => {
                let ic = if kind == LinkKind::Wifi { Icon::Wifi } else { Icon::Ethernet };
                (ic, fg, Some("no net".to_string()), t.warn, true)
            }
            (NetState::NoCarrier, LinkKind::Wifi) => (Icon::WifiOff, muted, Some("off".to_string()), muted, false),
            (NetState::NoCarrier, LinkKind::Wired) => (Icon::EthernetOff, muted, Some("off".to_string()), muted, false),
            (NetState::Unknown, _) => (Icon::GlobeOff, muted, None, muted, false),
        };
        // With the network service up it decides (det-12 states, pulse, VPN shield); the
        // sysinfo summary above is the fallback while it has not sampled.
        let netsvc = self.ctx.services.network.state.read(cx).clone();
        let (mut pulse, mut vpn) = (false, None);
        let (net_icon, net_color, net_text, net_text_color, warn_dot) = if netsvc.available {
            let b = bar_net(&netsvc);
            let tone = |tn: Tone| match tn {
                Tone::Normal => fg,
                Tone::Muted => muted,
                Tone::Accent => t.accent,
                Tone::Warn => t.warn,
            };
            let ic = match b.glyph {
                Glyph::Ethernet => Icon::Ethernet,
                Glyph::EthernetOff => Icon::EthernetOff,
                Glyph::Wifi(s) => Icon::wifi(Some(s)),
                Glyph::WifiOff => Icon::WifiOff,
                Glyph::GlobeOff => Icon::GlobeOff,
            };
            (pulse, vpn) = (b.pulse, b.vpn);
            (ic, tone(b.tone), b.text, tone(b.text_tone), b.warn_dot)
        } else {
            (net_icon, net_color, net_text, net_text_color, warn_dot)
        };
        let net_glyph = icon(net_icon, geom::STATUS_ICON).text_color(net_color);
        let net_glyph: gpui::AnyElement = if pulse {
            use gpui::AnimationExt as _;
            net_glyph
                .with_animation("net-pulse", gpui::Animation::new(Duration::from_millis(1200)).repeat(), |g, p| {
                    g.opacity(1.0 - 0.65 * (p * std::f32::consts::PI).sin())
                })
                .into_any_element()
        } else {
            net_glyph.into_any_element()
        };
        // ── how the row is laid out ──
        // The block hugs its content (at most `STATUS_W`): the gap is the widest of the
        // ladder at which the fixed parts fit, a VPN shield that cannot fit even at the
        // tightest gap is left out, and the now-playing control gets what the other items
        // leave.
        let net_chars = net_text.as_ref().map(|s| s.chars().count());
        let watts = sys.battery.as_ref().and_then(|b| battery_watts(b, sys.rapl.as_ref()));
        let media_present = self.media_present(cx);
        if !media_present {
            self.np.animating = false;
        }
        let base = geom::Parts {
            battery: sys.battery.as_ref().map(|b| percent_label(b).chars().count()),
            volume: sink.map(|(pct, m)| volume_label(pct, m).chars().count()),
            watts: watts.is_some(),
            net_text: net_chars,
            vpn_label: None,
            media: media_present.then_some(geom::NOW_PLAYING_BOX),
        };
        let vpn = vpn.filter(|_| geom::vpn_fits(base, geom::BLOCK_MAX_W));
        let has_vpn = vpn.is_some();
        let parts = geom::fit_row(geom::Parts { vpn_label: has_vpn.then_some(0.0), ..base }, geom::BLOCK_MAX_W);
        let watts = watts.filter(|_| parts.watts);
        // what the fit gave up: the network text, then the watts, then the percent
        let net_text = net_text.filter(|_| parts.net_text.is_some());
        let show_percent = parts.battery != Some(0);
        let row_gap = geom::row_gap(parts, geom::BLOCK_MAX_W);
        // ── now playing (nothing at all without a player) ──
        let media_room = geom::media_avail(parts, row_gap);
        // The VPN label takes what the control leaves; with less than ~3 characters of room
        // the shield stands alone instead of next to a lone ellipsis.
        let label_room = (media_room - self.media_width(media_room, cx)).max(0.0);
        let vpn_label_w = geom::vpn_label_width(label_room);
        let media = if media_present { self.media_section(&t, media_room, cx) } else { None };
        if self.np.animating {
            window.request_animation_frame();
        }
        let net_el = div()
            .flex()
            .flex_shrink(1.0)
            .min_w_0()
            .overflow_hidden()
            .items_center()
            .gap(px(geom::NET_GAP))
            .child(
                div().relative().flex().child(net_glyph).when(warn_dot, |d| {
                    d.child(
                        div()
                            .absolute()
                            .right(px(-3.))
                            .top(px(-2.))
                            .size(px(geom::NET_DOT))
                            .rounded(px(geom::NET_DOT / 2.))
                            .bg(t.warn),
                    )
                }),
            )
            .children(net_text.map(|s| {
                let (size, color, tt) = (geom::VALUE_SIZE, net_text_color, t.clone());
                ashd_ui::swap("net-text", s.clone(), move |p| caps(s, size, color, &tt).opacity(p))
            }))
            .children(vpn.map(|name| {
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(geom::VPN_GAP))
                    .child(icon(Icon::Shield, geom::VPN_ICON).text_color(t.accent).flex_none())
                    // A long VPN name is cut, and gives way first when the row is tight:
                    // it takes what is left after everything else, down to the shield.
                    .children(vpn_label_w.map(|w| {
                        caps(name, geom::CAPTION_SIZE, t.accent, &t)
                            .flex_shrink(1.0)
                            .min_w_0()
                            .max_w(px(w))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                    }))
            }));
        // the value hugs the speaker (no slot: what follows moves when it gains a digit)
        let vol_el = sink.map(|(pct, is_muted)| {
            let (ic, color) = if is_muted || pct == 0 {
                (Icon::VolumeMute, muted)
            } else if pct < 34 {
                (Icon::Volume0, fg)
            } else if pct < 67 {
                (Icon::Volume1, fg)
            } else {
                (Icon::Volume, fg)
            };
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(geom::ICON_GAP))
                .child(icon(ic, geom::STATUS_ICON).text_color(color))
                .child(caps(volume_label(pct, is_muted), geom::VALUE_SIZE, color, &t))
        });
        // ── battery (only if there is one): part of the same control ──
        let battery = sys.battery.as_ref().map(|b| battery_indicator(b, show_percent, watts, &t));
        let qs_open = is_open(ids::QUICK_SETTINGS, &self.ctx, cx);
        let netvol = div()
                .id("bar-netvol")
                .relative()
                // the one control that gives when the row is full (VPN label, then the
                // text): everything else keeps its width, so the bell is never pushed out
                .flex_shrink(1.0)
                .min_w_0()
                .overflow_hidden()
                .h(px(geom::CONTROL_H))
                .px(px(geom::CONTROL_PAD_X))
                .flex()
                .items_center()
                .gap(px(geom::control_gap(row_gap)))
                .cursor_pointer()
                .child(open_layer(qs_open, &t))
                .when(!qs_open, |d| d.child(hover_layer(&t)))
                .child(net_el)
                .children(vol_el)
                .children(battery)
                .child(self.bounds.track("netvol"))
                .on_click(cx.listener(|this, _, _, cx| {
                    let anchor = this.bounds.anchor("netvol", &this.ctx, cx);
                    this.ctx.shell.request(Request::QuickSettings { op: PanelOp::Toggle }, anchor, cx);
                }));

        // ── layout chip (click: next layout) ──
        let chip = layout.map(|code| {
            let accent = t.accent;
            div()
                .id("bar-layout")
                .flex_none()
                .h(px(geom::CHIP_H))
                .px(px(geom::CHIP_PAD_X))
                .flex()
                .items_center()
                .border_1()
                .border_color(accent)
                .rounded(t.radius_control)
                .font_family(t.font_mono.clone())
                .text_size(px(geom::VALUE_SIZE))
                .font_weight(FontWeight::MEDIUM)
                .text_color(accent)
                .when(layouts > 1, |d| d.cursor_pointer().child(hover_layer(&t)))
                .child(code)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ctx.shell.niri_action(Action::SwitchLayout { layout: LayoutSwitchTarget::Next }, cx);
                }))
        });

        // ── bell ──
        let bell_open = is_open(ids::NOTIFICATION_CENTER, &self.ctx, cx);
        let bell = div()
                .id("bar-bell")
                .relative()
                .flex_none()
                .size(px(geom::BELL))
                .flex()
                .items_center()
                .justify_center()
                .rounded(t.radius_control)
                .cursor_pointer()
                .child(open_layer(bell_open, &t))
                .when(!bell_open, |d| d.child(hover_layer(&t)))
                .child(icon(Icon::Bell, geom::BELL_ICON).text_color(fg))
                // the unread dot grows in and shrinks away (120 ms)
                .child(ashd_ui::follow(
                    "bell-dot",
                    if unread { 1.0 } else { 0.0 },
                    ashd_ui::presence::Timing::new(ashd_ui::anim::motion::timing::SWAP, ashd_ui::anim::EASE_STANDARD),
                    {
                        let accent = t.accent;
                        move |p| {
                            let d = geom::BELL_DOT * p;
                            div()
                                .absolute()
                                .top(px(geom::BELL_DOT_INSET + (geom::BELL_DOT - d) / 2.))
                                .right(px(geom::BELL_DOT_INSET + (geom::BELL_DOT - d) / 2.))
                                .size(px(d))
                                .rounded(px(d / 2.))
                                .bg(accent)
                        }
                    },
                ))
                .child(self.bounds.track("bell"))
                .on_click(cx.listener(|this, _, _, cx| {
                    let anchor = this.bounds.anchor("bell", &this.ctx, cx);
                    this.ctx.shell.request(Request::Notifications { op: PanelOp::Toggle }, anchor, cx);
                }));

        let has_chip = chip.is_some();
        // ── cpu / mem, or the flip slot around them ──
        let system = div().flex().flex_none().items_center().gap(px(row_gap)).child(cpu).child(mem);
        let flip_slot = self.flip_slot(system, row_gap, &t, window, cx);
        div()
            .id("bar-status")
            .h_full()
            .max_w(px(geom::BLOCK_MAX_W))
            .overflow_hidden()
            .pl(px(geom::PAD_LEFT))
            .pr(px(row_gap))
            .flex()
            .items_center()
            .gap(px(row_gap))
            .child(clock)
            .child(sep(&t))
            .child(flip_slot)
            .child(sep(&t))
            .child(netvol)
            .when(has_chip, |d| d.child(sep(&t)))
            .children(chip)
            // the bell follows the chip at the row's gap, or the now-playing control at the
            // tighter gap that spaces the two glyphs like the chip and the note; the block
            // ends one gap after it
            .child(div().flex().flex_none().items_center().gap(px(geom::media_bell_gap(row_gap))).children(media).child(bell))
    }
}

#[cfg(test)]
mod tests {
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
        for text in [cpu_label(1.0), volume_label(150, false), volume_label(0, true)] {
            assert!(text.chars().count() <= geom::VOLUME_CHARS.max(geom::CPU_CHARS));
        }
    }

    #[test]
    fn battery_draw_and_glyph() {
        use ashd_svc_sysinfo::BatteryStatus;
        let on_battery = BatteryInfo { percent: 47, status: BatteryStatus::Discharging, power_w: Some(6.162), ..Default::default() };
        assert_eq!(battery_watts(&on_battery, None).map(watts_label).as_deref(), Some("6.2W"));
        let charging = BatteryInfo { status: BatteryStatus::Charging, power_w: Some(25.0), ..on_battery.clone() };
        assert_eq!(battery_watts(&charging, None), None, "charge power is not the draw");
        let psys = RaplPower { psys_w: Some(11.4), ..Default::default() };
        assert_eq!(battery_watts(&charging, Some(&psys)).map(watts_label).as_deref(), Some("11W"));
        for w in [0.0, 6.16, 9.96, 99.9, 1000.0] {
            assert!(watts_label(w).chars().count() <= geom::WATTS_CHARS, "{w}");
        }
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
    fn layout_codes() {
        assert_eq!(layout_code("English (US)"), "EN");
        assert_eq!(layout_code("Russian"), "RU");
        assert_eq!(layout_code("German (Neo 2)"), "DE");
        assert_eq!(layout_code("Esperanto"), "ES");
        assert_eq!(layout_code(""), "");
    }
}
