//! The OSD before Lumen (det-06): volume / microphone / brightness, 260 × 48, bottom-centre 24 px
//! above the bar, fading in 100 ms and out 200 ms without moving. State, requests and the hold
//! are the panel's own (`crate::OsdPanel`).
//!
//! Bluetooth: the 300 × 52 connect card of the board "Bluetooth and device batteries".

use gpui::{Context, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px, relative};
use ashd_shell_core::Spot;
use ashd_tokens::{metrics, motion::{EASE_STANDARD, timing}};
use ashd_ui::{Icon, follow, icon, presence::Timing, swap, theme};

use super::bar::{Bar, brightness_bar, volume_bar};
use crate::{OsdPanel, model::Kind};

/// The connect card of the board: 300 × 52.
const BT_W: f32 = 300.0;
const BT_H: f32 = 52.0;

/// How far the OSD stands above the bar.
const ABOVE_BAR: f32 = metrics::classic::OSD_BOTTOM - metrics::BAR_H;

impl OsdPanel {
    /// The card of one variant.
    fn classic_card(&mut self, kind: &Kind, cx: &mut Context<Self>) -> gpui::Div {
        let t = theme(cx).clone();
        let base = div()
            .w(px(metrics::OSD_W))
            .h(px(metrics::OSD_H))
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(14.))
            .bg(t.surface)
            .border_1()
            .border_color(t.line)
            .rounded(t.radius_panel)
            .shadow(t.shadow_overlay())
            .text_color(t.fg)
            .font_family(t.font_sans.clone());
        if let Kind::Bluetooth(address) = kind {
            return self.bluetooth_card(base, address, cx);
        }
        let audio = self.ctx.services.audio.state.read(cx);
        match kind {
            Kind::Bluetooth(_) => unreachable!("handled above"),
            Kind::Volume => {
                let sink = audio.default_sink();
                let bar = volume_bar(sink.map_or(0.0, |d| d.volume), sink.is_some_and(|d| d.muted), sink.is_some());
                self.volume_card(base, bar, Icon::Volume, cx)
            }
            Kind::Brightness => {
                let b = self.ctx.services.brightness.state.read(cx);
                let bar = brightness_bar(b.primary().map_or(0.0, |d| d.value), b.primary().is_some());
                self.volume_card(base, bar, Icon::Sliders, cx)
            }
            Kind::Mic => {
                let muted = audio.default_source().is_some_and(|d| d.muted);
                let text = if muted { "Microphone muted" } else { "Microphone on" };
                // on <-> muted: glyph and words dip and come back (120 ms)
                let glyph_color = if muted { t.fg } else { t.fg_muted };
                base.child(swap("osd-mic", muted, move |p| {
                    div().flex().flex_1().items_center().gap(px(14.)).opacity(p).child(icon(Icon::Activity, 17.).text_color(glyph_color)).child(
                        div().flex_1().text_size(px(13.)).child(text),
                    )
                }))
            }
        }
    }

    /// The connect card: glyph 18, name (sans 12.5 / 500) over `connected · audio output`
    /// (mono caps 9.5, ok), the battery glyph 22 × 10 and its percent (L / R for earbuds).
    fn bluetooth_card(&mut self, base: gpui::Div, address: &str, cx: &mut Context<Self>) -> gpui::Div {
        let t = theme(cx).clone();
        let bt = self.ctx.services.bluetooth.state.read(cx);
        let Some(d) = bt.devices.iter().find(|d| d.address == address).cloned() else { return base.w(px(BT_W)).h(px(BT_H)) };
        let glyph = Icon::ALL.iter().copied().find(|ic| ic.path() == format!("icons/{}.svg", d.glyph())).unwrap_or(Icon::Bluetooth);
        let level: Option<gpui::Div> = match (d.buds, d.battery) {
            (Some(b), _) if b.left.is_some() || b.right.is_some() => {
                let side = |name: &'static str, id: &'static str, l: Option<u8>| {
                    l.map(|l| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(ashd_ui::label(name, cx).text_size(px(9.5)))
                            .child(ashd_ui::battery_level(id, l, false, 16.0, 8.0, false, 11.5, 30.0, 6.0, &t))
                    })
                };
                Some(div().flex().items_center().gap(px(8.)).children(side("L", "osd-bt-l", b.left)).children(side("R", "osd-bt-r", b.right)))
            }
            (_, Some(l)) => Some(ashd_ui::battery_level("osd-bt", l, d.charging, 22.0, 10.0, false, 11.5, 30.0, 6.0, &t)),
            _ => None,
        };
        base.w(px(BT_W))
            .h(px(BT_H))
            .gap(px(12.))
            .child(icon(glyph, 18.).text_color(t.fg))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().truncate().text_size(px(12.5)).font_weight(gpui::FontWeight::MEDIUM).child(SharedString::from(d.label().to_string())))
                    .child(ashd_ui::label("connected · audio output", cx).text_size(px(9.5)).text_color(t.ok)),
            )
            .children(level)
    }

    fn volume_card(&mut self, base: gpui::Div, bar: Bar, ic: Icon, cx: &mut Context<Self>) -> gpui::Div {
        let t = theme(cx).clone();
        // The fill follows the value while the OSD is up (200 ms standard), from wherever it
        // is when the next step arrives (a held key keeps retargeting it).
        let fill_color = if bar.muted { t.fg_muted } else { t.accent };
        let fill = follow(
            "osd-fill",
            bar.fill,
            Timing::new(timing::OSD_IN * 2, EASE_STANDARD),
            move |v| div().absolute().left_0().top_0().bottom_0().w(relative(v)).bg(fill_color),
        );
        let track = div()
            .relative()
            .flex_1()
            .h(px(metrics::SLIDER_TRACK_H))
            .bg(t.line)
            .child(fill)
            .children(bar.tick.map(|x| {
                div().absolute().left(relative(x)).top(px(-3.)).bottom(px(-3.)).w(px(1.)).bg(t.fg)
            }));
        let value_color = if bar.boost { t.warn } else { t.fg };
        let tint = if bar.muted { t.fg_muted } else { t.fg };
        // The glyph cross-fades when the variant (volume / brightness) or the muted state changes.
        let glyph = swap("osd-glyph", (ic as u32, bar.muted), move |p| div().flex().flex_none().opacity(p).child(icon(ic, 17.).text_color(tint)));
        base.text_color(tint)
            .child(glyph)
            .child(track)
            .child(
                div()
                    .font_family(t.font_mono.clone())
                    .text_size(px(12.))
                    .text_color(if bar.muted { t.fg } else { value_color })
                    .child(SharedString::from(bar.text)),
            )
    }
}

impl OsdPanel {
    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (Some(kind), Some(display)) = (self.state.showing.clone(), self.ctx.display.as_ref().map(|d| d.id)) else {
            return div();
        };
        let now = std::time::Instant::now();
        let fade = self.state.presence.map_or(1.0, |p| p.value(now));
        if self.state.presence.is_some_and(|p| p.is_animating(now)) {
            window.request_animation_frame();
        }
        let width = if matches!(kind, Kind::Bluetooth(_)) { BT_W } else { metrics::OSD_W };
        // switching variant (volume -> mic -> brightness) while it is up: the card dips and returns
        let card = self.classic_card(&kind, cx);
        let shown = swap("osd-card", std::mem::discriminant(&kind), move |p| card.opacity(fade * p));
        // 24 px above the bar; over a fullscreen window, where there is none, above the edge of the
        // screen, as in the other design.
        let place = self.ctx.shell.passive_place(display, Spot::Middle, width, cx).raised(px(ABOVE_BAR - metrics::popup::GAP));
        div().size_full().relative().child(place.put(div()).child(shown))
    }
}
