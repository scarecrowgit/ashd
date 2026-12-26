//! Status block (desk-05 l.1590–1658, det-12 network states): clock + date │ cpu, mem │
//! network + volume + battery (one control) │ layout chip, bell. The cpu / mem pair is the flip slot (board
//! "Status bar — flip slot"): with a Bluetooth audio device connected (or a device pinned)
//! it rolls to the device batteries every 10 s, on a click or a wheel notch; a right click
//! opens quick settings at the Bluetooth section.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, ScrollDelta,
    ScrollEvent, StatefulInteractiveElement as _, Styled as _, Task, Window, div, prelude::*, px, relative,
};
use ashd_ipc::{PanelOp, Request};
use ashd_niri::niri_ipc::{Action, LayoutSwitchTarget};
use ashd_shell_core::PanelContext;
use ashd_svc_network::{
    NetworkState,
    barview::{Glyph, Tone, bar_net},
};
use ashd_svc_sysinfo::{BatteryInfo, LinkKind, NetState};
use ashd_ui::{Icon, icon, theme};

use super::{
    btface, caps,
    flip::{Face, Flip, roll_frame},
    geom, hover_layer, nowplaying, open_layer, sep, slot,
};
use crate::{
    BarPanel, ids, is_open,
    nowplaying::now_playing_label,
    status::{Link, Readings, battery_icon, battery_watts, cpu_label, layout_code, other_link, percent_label, readings, volume_label, watts_label},
};

/// What the classic block shows of the services, as it is shown: it redraws only when this changes.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    cpu: String,
    mem: String,
    /// The memory meter, percent (the cpu's is its text).
    mem_fill: u8,
    /// Glyph, tone and text of the network, its dot and pulse, the VPN's name.
    net: (Icon, Tone, Option<String>, bool, bool, Option<String>),
    volume: Option<(u32, bool)>,
    /// Glyph, percent, draw, charging.
    battery: Option<(Icon, u8, Option<String>, bool)>,
    unread: bool,
    layout: Option<String>,
    layouts: usize,
    media: Option<(String, bool)>,
}

/// The services' data behind a [`Look`]. The block is drawn from this copy: what a view reads in
/// `render` redraws its window whenever it is told of, changed or not.
struct Data {
    readings: Readings,
    network: NetworkState,
    look: Look,
}

fn data(ctx: &PanelContext, seen_seq: u64, cx: &gpui::App) -> Data {
    let readings = readings(ctx, seen_seq, cx);
    let network = ctx.services.network.state.read(cx).clone();
    let look = look(ctx, &readings, &network, cx);
    Data { readings, network, look }
}

fn look(ctx: &PanelContext, r: &Readings, svc: &NetworkState, cx: &gpui::App) -> Look {
    let Readings { sys, volume, unread } = r;
    let niri = ctx.niri.read(cx);
    let net = if svc.available {
        let b = bar_net(svc);
        let glyph = match other_link(svc) {
            Some(Link::Wifi(strength)) => Icon::wifi(Some(f32::from(strength) / 100.0)),
            Some(Link::Cable(_)) => Icon::Ethernet,
            None => glyph_icon(b.glyph),
        };
        (glyph, b.tone, b.text, b.warn_dot, b.pulse, b.vpn)
    } else {
        // (every change of the summary; it is the fallback for a moment at the start)
        (Icon::GlobeOff, Tone::Normal, Some(format!("{:?}", sys.network)), false, false, None)
    };
    Look {
        cpu: cpu_label(sys.cpu),
        mem: sys.mem_used_label(),
        mem_fill: (sys.mem_fraction() * 100.0).round() as u8,
        net,
        volume: *volume,
        battery: sys.battery.as_ref().map(|b| (battery_icon(b), b.percent, battery_watts(b, sys.rapl.as_ref()).map(watts_label), b.charging())),
        unread: *unread > 0,
        layout: niri.current_layout().map(layout_code),
        layouts: niri.keyboard_layouts.as_ref().map(|k| k.names.len()).unwrap_or(0),
        media: now_playing_label(ctx.services.mpris.state.read(cx)),
    }
}

fn glyph_icon(g: Glyph) -> Icon {
    match g {
        Glyph::Ethernet => Icon::Ethernet,
        Glyph::EthernetOff => Icon::EthernetOff,
        Glyph::Wifi(s) => Icon::wifi(Some(s)),
        Glyph::WifiOff => Icon::WifiOff,
        Glyph::GlobeOff => Icon::GlobeOff,
    }
}

/// `ASHD_BAR_FLIP=bluetooth|system` (nested session only): the flip slot shows that face and
/// stays there (screenshots of the Bluetooth face; with `ASHD_BT_MOCK=batteries`).
fn forced_face() -> Option<Face> {
    let nested = std::env::var_os("ASHD_NESTED").is_some_and(|v| v == "1");
    parse_face(nested, std::env::var("ASHD_BAR_FLIP").ok().as_deref())
}

fn parse_face(nested: bool, value: Option<&str>) -> Option<Face> {
    match (nested, value) {
        (true, Some("bluetooth")) => Some(Face::Bluetooth),
        (true, Some("system")) => Some(Face::System),
        _ => None,
    }
}

/// The classic status block's own state. Its timers run only in this design: the other one gets a new
/// value of this, which has none.
pub(crate) struct ClassicStatus {
    data: Option<Data>,
    pub(super) np: nowplaying::NowPlayingBar,
    /// The flip slot: which face, when it flips ([`Flip`]); the Bluetooth face's content;
    /// the wake-up for the next flip; wheel travel not yet turned into a flip.
    flip: Flip,
    bt_face: btface::Model,
    flip_task: Option<Task<()>>,
    /// The redraw for the progress line's next pixel.
    flip_line_task: Option<Task<()>>,
    flip_scroll: f32,
}

impl Default for ClassicStatus {
    fn default() -> Self {
        Self {
            data: None,
            np: nowplaying::NowPlayingBar::new(),
            flip: Flip::new(Instant::now()),
            bt_face: btface::Model::default(),
            flip_task: None,
            flip_line_task: None,
            flip_scroll: 0.0,
        }
    }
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

impl BarPanel {
    /// The player as the block shows it: title (empty while stopped), playing.
    pub(super) fn classic_media(&self) -> Option<(String, bool)> {
        self.classic.data.as_ref()?.look.media.clone()
    }

    /// A service has news: redraw if the classic block shows any of it.
    pub(crate) fn classic_refresh(&mut self, cx: &mut Context<Self>) {
        self.classic_sync_flip(cx);
        let now = data(&self.ctx, self.state.seen_seq, cx);
        if self.classic.data.as_ref().map(|d| &d.look) != Some(&now.look) {
            self.classic.data = Some(now);
            cx.notify();
        }
    }

    /// Bluetooth changed: the face's content, and whether there is a second face at all.
    /// Redraws only when what the face shows changed (RSSI updates while scanning do not).
    fn classic_sync_flip(&mut self, cx: &mut Context<Self>) {
        let m = btface::model(self.ctx.services.bluetooth.state.read(cx));
        if m == self.classic.bt_face {
            return;
        }
        let now = Instant::now();
        self.classic.flip.set_available(m.available, now);
        if m.available
            && let Some(face) = forced_face()
        {
            self.classic.flip.force(face, now);
        }
        self.classic.bt_face = m;
        self.schedule_flip(cx);
        cx.notify();
    }

    /// Wake up for the next flip (or the end of a hold); nothing while there is no second
    /// face or the pointer rests on the slot.
    fn schedule_flip(&mut self, cx: &mut Context<Self>) {
        let Some(wait) = self.classic.flip.next_wake(Instant::now()) else {
            self.classic.flip_task = None;
            return;
        };
        self.classic.flip_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait + Duration::from_millis(5)).await;
            this.update(cx, |this, cx| {
                this.classic.flip.tick(Instant::now());
                this.schedule_flip(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    fn flip_now(&mut self, cx: &mut Context<Self>) {
        self.classic.flip.click(Instant::now());
        self.schedule_flip(cx);
        cx.notify();
    }

    /// One wheel notch (or `NOW_PLAYING_SCROLL_PIXELS` of touchpad travel) flips.
    fn flip_scroll(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let notches = match ev.delta {
            ScrollDelta::Lines(l) => l.y,
            ScrollDelta::Pixels(p) => f32::from(p.y) / geom::NOW_PLAYING_SCROLL_PIXELS,
        };
        self.classic.flip_scroll += notches;
        if self.classic.flip_scroll.trunc() != 0.0 {
            self.classic.flip_scroll = 0.0;
            self.flip_now(cx);
        }
    }

    /// The cpu / mem pair, or the flip slot around it (the pair's exact width, so the row
    /// never changes).
    fn classic_flip_slot(&mut self, system: Div, gap: f32, t: &ashd_ui::Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let now = Instant::now();
        if self.classic.flip.tick(now) {
            self.schedule_flip(cx);
        }
        if !self.classic.flip.available() && self.classic.flip.roll(now).is_none() {
            self.bounds.forget("flip", cx);
            return system.into_any_element();
        }
        let slot_w = geom::flip_slot_w(gap);
        let items = btface::fit(self.classic.bt_face.items.clone(), slot_w);
        let bt = btface::face(&items, t);
        let reduced = ashd_ui::anim::reduced_motion();
        let (sys_at, bt_at) = match self.classic.flip.roll(now) {
            Some((from, p)) => {
                window.request_animation_frame();
                let (old, new) = roll_frame(p, reduced);
                if from == Face::System { (Some(old), Some(new)) } else { (Some(new), Some(old)) }
            }
            None if self.classic.flip.face() == Face::System => (Some((0.0, 1.0)), None),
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
        let available = self.classic.flip.available();
        let up = self.classic.flip.face();
        // the pager: accent = the face that is up; a device at ≤ 10 % lights the other dot in
        // err while the system face shows
        let dot = |c| div().size(px(geom::PAGER_DOT)).flex_none().bg(c);
        let bt_dot = if up == Face::Bluetooth {
            t.accent
        } else if self.classic.bt_face.low {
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
        let progress = self.classic.flip.progress(now);
        self.classic.flip_line_task = self.classic.flip.line_wake(now, slot_w).map(|wait| {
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
                        this.classic.flip.set_hovered(*hovered, Instant::now());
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

    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let now = chrono::Local::now();
        let Some(Data { readings: Readings { sys, volume: sink, .. }, network: netsvc, look }) = &self.classic.data else {
            // (told of a switch, but not refreshed yet: not seen on screen)
            return div().into_any_element();
        };
        let (sys, sink, netsvc) = (sys.clone(), *sink, netsvc.clone());
        let Look { unread, layout, layouts, .. } = look.clone();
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
        let (mut pulse, mut vpn) = (false, None);
        let (net_icon, net_color, net_text, net_text_color, warn_dot) = if netsvc.available {
            let b = bar_net(&netsvc);
            let tone = |tn: Tone| match tn {
                Tone::Normal => fg,
                Tone::Muted => muted,
                Tone::Accent => t.accent,
                Tone::Warn => t.warn,
            };
            let ic = glyph_icon(b.glyph);
            (pulse, vpn) = (b.pulse, b.vpn);
            match other_link(&netsvc) {
                // the primary link is down and the machine is connected through this one
                Some(Link::Wifi(strength)) => (Icon::wifi(Some(f32::from(strength) / 100.0)), fg, None, fg, false),
                Some(Link::Cable(speed)) => (Icon::Ethernet, fg, speed, fg, false),
                None => (ic, tone(b.tone), b.text, tone(b.text_tone), b.warn_dot),
            }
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
        let media_present = self.classic_media_present();
        if !media_present {
            self.classic.np.animating = false;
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
        let label_room = (media_room - self.classic_media_width(media_room)).max(0.0);
        let vpn_label_w = geom::vpn_label_width(label_room);
        let media = if media_present { self.classic_media_section(&t, media_room, cx) } else { None };
        // (and once more when the control has just gone: this frame was laid out with it)
        if self.classic.np.animating || (media_present && !self.classic_media_present()) {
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
        let flip_slot = self.classic_flip_slot(system, row_gap, &t, window, cx);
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
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flip_face_is_forced_only_in_the_nested_session() {
        assert_eq!(parse_face(true, Some("bluetooth")), Some(Face::Bluetooth));
        assert_eq!(parse_face(true, Some("system")), Some(Face::System));
        assert_eq!(parse_face(false, Some("bluetooth")), None);
        assert_eq!(parse_face(true, Some("x")), None);
    }

    #[test]
    fn readouts_stay_inside_their_slots() {
        for text in [cpu_label(1.0), volume_label(150, false), volume_label(0, true)] {
            assert!(text.chars().count() <= geom::VOLUME_CHARS.max(geom::CPU_CHARS));
        }
        for w in [0.0, 6.16, 9.96, 99.9, 1000.0] {
            assert!(watts_label(w).chars().count() <= geom::WATTS_CHARS, "{w}");
        }
    }
}
