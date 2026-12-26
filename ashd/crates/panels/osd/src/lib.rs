//! OSD. In the Classic design: `classic`. In Lumen (board `Osd`): volume / microphone / brightness, 300×56 in the middle of the output,
//! 12 px above the bar (over a fullscreen window above the edge of the screen, until the bar comes
//! in); in 180 ms and 8 px up, `OSD_HOLD` 1200, out by fading, 200 ms. Claims
//! `Request::Osd`: performs the change through the audio service handle and then shows the
//! service's new state. (There is no keyboard-layout popup: the bar's layout chip is the
//! indicator.)
//!
//! Owner: notifications. Not interactive, so nothing here needs `hit_area`: the passive
//! overlay is click-through.
//!
//! Bluetooth: an audio device that connects shows its name and level for the same hold
//! (`Kind::Bluetooth`), on the focused output only.
//!
//! Brightness: `Osd(Brightness(delta))` steps all displays through the brightness service and
//! shows the first display's level (sun, line, value); with no controllable display it answers
//! `Response::Error("brightness unavailable")` and shows nothing.

mod classic;
mod model;

use std::time::Duration;

use gpui::{Context, Div, FontWeight, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Task, Window, div, px};
use ashd_ipc::{OsdRequest, Request, Response, VolumeChange};
use ashd_shell_core::{Panel, PanelContext, PanelId, Placement, Spot};
use ashd_svc_audio::{Device, Target};
use ashd_tokens::{
    metrics::{light, popup},
    motion::{EASE_MOVE, EASE_STANDARD, lumen, timing},
};
use ashd_ui::{
    Design, Icon, anim::duration_ms, fx::fade_slide, icon, kit, light_line,
    presence::{Presence, Timing},
    swap, theme,
};

use model::{Bar, Kind, battery_text, brightness_bar, volume_bar};

/// If the service has not reported the change this soon, show the OSD anyway (the step may
/// have been a no-op at a limit, or the service may not be running).
const REVEAL_FALLBACK: Duration = Duration::from_millis(150);

fn osd_in(design: Design) -> Timing {
    match design {
        Design::Classic => Timing::new(timing::OSD_IN, EASE_STANDARD),
        Design::Lumen => Timing::new(lumen::POPUP_IN, EASE_MOVE),
    }
}

fn osd_out() -> Timing {
    Timing::new(timing::OSD_OUT, EASE_STANDARD)
}

/// A request that is waiting for the audio service to report its effect.
struct Pending {
    kind: Kind,
    /// (volume, muted) of the device before the change.
    baseline: Option<(f32, bool)>,
    _fallback: Task<()>,
}

#[derive(Default)]
pub struct OsdState {
    /// What is shown, `None` when hidden.
    pub showing: Option<Kind>,
    /// Fading out (the hold is over).
    leaving: bool,
    /// How far it has faded in. A reveal while it leaves turns the fade around from where it is.
    presence: Option<Presence>,
    /// It is on its first way in, which goes up by 8 px; every other fade stays in place.
    rising: bool,
    hide: Option<Task<()>>,
    pending: Option<Pending>,
    /// The Bluetooth devices of the last snapshot (`None` before the first one: devices
    /// already connected at start show nothing).
    bt_prev: Option<Vec<ashd_svc_bluetooth::Device>>,
}

pub struct OsdPanel {
    pub ctx: PanelContext,
    pub state: OsdState,
}

fn snapshot(d: Option<&Device>) -> Option<(f32, bool)> {
    d.map(|d| (d.volume, d.muted))
}

impl OsdPanel {
    fn device_snapshot(&self, kind: &Kind, cx: &gpui::App) -> Option<(f32, bool)> {
        let audio = self.ctx.services.audio.state.read(cx);
        match kind {
            Kind::Volume => snapshot(audio.default_sink()),
            Kind::Mic => snapshot(audio.default_source()),
            Kind::Brightness => self.ctx.services.brightness.state.read(cx).primary().map(|d| (d.value, false)),
            Kind::Bluetooth(_) => None,
        }
    }

    /// A Bluetooth audio device connected: show its level, on the output the user is on.
    fn on_bluetooth(&mut self, cx: &mut Context<Self>) {
        let bt = self.ctx.services.bluetooth.state.read(cx);
        let devices = bt.available.then(|| bt.devices.clone());
        let prev = std::mem::replace(&mut self.state.bt_prev, devices.clone());
        let (Some(prev), Some(cur)) = (prev, devices) else { return };
        let connected = ashd_svc_bluetooth::battery::audio_transitions(&prev, &cur).into_iter().find_map(|t| match t {
            ashd_svc_bluetooth::battery::Transition::Connected(d) => Some(d.address),
            _ => None,
        });
        let focused = self.ctx.niri.read(cx).focused_output().map(str::to_string);
        let here = self.ctx.display.as_ref().and_then(|d| d.output.clone());
        let on_this_output = match (focused, here) {
            (Some(f), Some(h)) => f == h,
            _ => true,
        };
        match connected {
            Some(address) if on_this_output => self.reveal(Kind::Bluetooth(address), cx),
            _ if matches!(self.state.showing, Some(Kind::Bluetooth(_))) => cx.notify(),
            _ => {}
        }
    }

    /// Ask the service for the change, then show its result once it arrives.
    fn request_change(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let baseline = self.device_snapshot(&kind, cx);
        let fallback_kind = kind.clone();
        let fallback = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REVEAL_FALLBACK).await;
            this.update(cx, |this, cx| {
                if this.state.pending.is_some() {
                    this.state.pending = None;
                    this.reveal(fallback_kind, cx);
                }
            })
            .ok();
        });
        self.state.pending = Some(Pending { kind, baseline, _fallback: fallback });
    }

    fn on_audio(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = &self.state.pending {
            let now = self.device_snapshot(&p.kind, cx);
            if now != p.baseline {
                let kind = p.kind.clone();
                self.state.pending = None;
                self.reveal(kind, cx);
                return;
            }
        }
        if self.state.showing.is_some() {
            cx.notify();
        }
    }

    /// Show (or keep showing) the OSD: the first call fades it in, later calls only push the
    /// end of the hold back.
    fn reveal(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let was_visible = self.state.showing.is_some();
        let now = std::time::Instant::now();
        let enter = osd_in(theme(cx).design);
        match self.state.presence.as_mut() {
            Some(p) if was_visible => {
                // A held key repeats while it is still rising: let it rise.
                self.state.rising &= !self.state.leaving;
                p.set_present(true, now);
            }
            _ => {
                self.state.presence = Some(Presence::entering(enter, osd_out(), now));
                self.state.rising = true;
            }
        }
        self.state.leaving = false;
        self.state.showing = Some(kind);
        // Replacing the task cancels the previous hold.
        self.state.hide = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(duration_ms(enter.ms) + timing::OSD_HOLD)).await;
            if this.update(cx, |this, cx| {
                this.state.leaving = true;
                this.state.rising = false;
                if let Some(p) = this.state.presence.as_mut() {
                    p.set_present(false, std::time::Instant::now());
                }
                cx.notify();
            })
            .is_err()
            {
                return;
            }
            cx.background_executor().timer(Duration::from_millis(duration_ms(timing::OSD_OUT))).await;
            this.update(cx, |this, cx| {
                this.state.showing = None;
                this.state.leaving = false;
                this.ctx.shell.refresh_overlays(cx);
                cx.notify();
            })
            .ok();
        }));
        if !was_visible {
            self.ctx.shell.refresh_overlays(cx);
        }
        cx.notify();
    }
}

impl Panel for OsdPanel {
    const ID: PanelId = PanelId("osd");
    const PLACEMENT: Placement = Placement::Passive;

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.services.audio.state, |this, _, cx| this.on_audio(cx)).detach();
        // Same "did the value move" logic as audio: a brightness change reveals the OSD.
        cx.observe(&ctx.services.brightness.state, |this, _, cx| this.on_audio(cx)).detach();
        cx.observe(&ctx.services.bluetooth.state, |this, _, cx| this.on_bluetooth(cx)).detach();
        let mut state = OsdState::default();
        let bt = ctx.services.bluetooth.state.read(cx);
        state.bt_prev = bt.available.then(|| bt.devices.clone());
        Self { ctx, state }
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        let Request::Osd(osd) = request else { return None };
        let audio = self.ctx.services.audio.handle.clone();
        match osd {
            OsdRequest::Volume(VolumeChange::Step(d)) => {
                self.request_change(Kind::Volume, cx);
                audio.step_volume(Target::DefaultSink, *d);
            }
            OsdRequest::Volume(VolumeChange::Mute) => {
                self.request_change(Kind::Volume, cx);
                audio.toggle_mute(Target::DefaultSink);
            }
            OsdRequest::MicMute => {
                self.request_change(Kind::Mic, cx);
                audio.toggle_mute(Target::DefaultSource);
            }
            OsdRequest::Brightness(d) => {
                if !self.ctx.services.brightness.state.read(cx).available {
                    return Some(Response::Error("brightness unavailable".into()));
                }
                self.request_change(Kind::Brightness, cx);
                self.ctx.services.brightness.handle.step(ashd_svc_brightness::Target::All, *d);
            }
        }
        Some(Response::Ok)
    }

    fn is_live(&self, _cx: &gpui::App) -> bool {
        self.state.showing.is_some()
    }
}

/// The value at the right end: mono 13, at least 30 wide, so that the line keeps its length.
fn value(text: impl Into<SharedString>, cx: &gpui::App) -> Div {
    kit::mono(text, cx).text_color(theme(cx).strong).flex().flex_none().justify_end().min_w(px(30.)).whitespace_nowrap()
}

/// The name of a device in place of the line.
fn name(text: impl Into<SharedString>, cx: &gpui::App) -> Div {
    kit::clip(kit::body(text, cx)).flex_1().font_weight(FontWeight::MEDIUM).text_color(theme(cx).strong)
}

impl OsdPanel {
    /// The card of one variant.
    fn card(&self, kind: &Kind, cx: &mut Context<Self>) -> Div {
        let audio = self.ctx.services.audio.state.read(cx);
        match kind {
            Kind::Volume => {
                let sink = audio.default_sink();
                let muted = sink.is_some_and(|d| d.muted);
                let bar = volume_bar(sink.map_or(0.0, |d| d.volume), muted, sink.is_some());
                self.line_card(if muted { Icon::VolumeMute } else { Icon::Volume }, bar, cx)
            }
            Kind::Brightness => {
                let b = self.ctx.services.brightness.state.read(cx);
                let bar = brightness_bar(b.primary().map_or(0.0, |d| d.value), b.primary().is_some());
                self.line_card(Icon::Sun, bar, cx)
            }
            Kind::Mic => {
                let source = audio.default_source().map(|d| d.muted);
                let (ic, text) = match source {
                    Some(true) => (Icon::MicOff, "off"),
                    Some(false) => (Icon::Mic, "on"),
                    None => (Icon::MicOff, "--"),
                };
                kit::osd(cx).child(self.glyph(ic, cx)).child(name("Microphone", cx)).child(value(text, cx))
            }
            Kind::Bluetooth(address) => {
                let bt = self.ctx.services.bluetooth.state.read(cx);
                let Some(d) = bt.devices.iter().find(|d| d.address == *address) else { return kit::osd(cx) };
                let glyph = Icon::ALL.iter().copied().find(|ic| ic.path() == format!("icons/{}.svg", d.glyph())).unwrap_or(Icon::Bluetooth);
                let level = battery_text(d.battery, d.buds.and_then(|b| b.left), d.buds.and_then(|b| b.right));
                kit::osd(cx).child(self.glyph(glyph, cx)).child(name(d.label().to_string(), cx)).children(level.map(|l| value(l, cx)))
            }
        }
    }

    /// The glyph, 20 px; it cross-fades when the variant or the muted state changes.
    fn glyph(&self, ic: Icon, cx: &gpui::App) -> impl IntoElement + use<> {
        let ink = theme(cx).strong;
        swap("osd-glyph", ic as u32, move |p| div().flex().flex_none().opacity(p).child(icon(ic, 20.).text_color(ink)))
    }

    /// Glyph, line of light with its node, value. The line follows a held key.
    fn line_card(&self, ic: Icon, bar: Bar, cx: &gpui::App) -> Div {
        let line = light_line(bar.fill.unwrap_or(0.0));
        let line = if bar.fill.is_some() { line.node(light::NODE) } else { line };
        let line = bar.tick.into_iter().fold(line, |line, at| line.mark(at));
        kit::osd(cx).child(self.glyph(ic, cx)).child(div().flex_1().child(line)).child(value(bar.text, cx))
    }
}

impl Render for OsdPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl OsdPanel {
    fn render_lumen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (Some(kind), Some(display)) = (self.state.showing.clone(), self.ctx.display.as_ref().map(|d| d.id)) else {
            return div();
        };
        let now = std::time::Instant::now();
        let (fade, risen) = self.state.presence.map_or((1.0, 1.0), |p| (p.value(now), p.movement(now)));
        if self.state.presence.is_some_and(|p| p.is_animating(now)) {
            window.request_animation_frame();
        }
        let rise = if self.state.rising { risen } else { 1.0 };
        // switching variant (volume -> mic -> brightness) while it is up: the card dips and returns
        let card = self.card(&kind, cx);
        let shown = swap("osd-card", std::mem::discriminant(&kind), move |p| fade_slide(card, fade * p, rise, lumen::POPUP_RISE));
        let place = self.ctx.shell.passive_place(display, Spot::Middle, popup::OSD_W, cx);
        div().size_full().relative().child(place.put(div()).child(shown))
    }
}
