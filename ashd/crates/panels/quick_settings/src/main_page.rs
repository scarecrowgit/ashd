//! The first page: what is on and off, one row each, then the values one drags.

use std::time::Instant;

use gpui::{AnyElement, App, ClickEvent, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div, px};
use ashd_svc_audio::Target;
use ashd_svc_logind::Awake;
use ashd_tokens::metrics::popup;
use ashd_ui::{Icon, hovered, icon, kit, mix, theme};

use crate::{QuickSettingsPanel, Page, awake, battery, bluetooth, display, effective, network, percent, rows::{self, row, value_row}, themes, wifi};

fn volume_icon(volume: f32, muted: bool) -> Icon {
    if muted {
        Icon::VolumeMute
    } else if volume <= 0.001 {
        Icon::Volume0
    } else if volume < 0.5 {
        Icon::Volume1
    } else {
        Icon::Volume
    }
}

/// What a value line shows: a muted one lies at 0 and says "off", whatever its level.
fn shown_value(level: f32, muted: bool) -> (f32, String) {
    if muted { (0., "off".into()) } else { (level.min(1.), percent(level)) }
}

impl QuickSettingsPanel {
    fn set_volume(&mut self, input: bool, v: f32, cx: &mut Context<Self>) {
        let audio = &self.ctx.services.audio;
        let state = audio.state.read(cx);
        let (target, dev) = if input { (Target::DefaultSource, state.default_source()) } else { (Target::DefaultSink, state.default_sink()) };
        // Dragging a muted line lights it again.
        if dev.is_some_and(|d| d.muted) {
            audio.handle.set_mute(target.clone(), false);
        }
        audio.handle.set_volume(target, v);
        let pending = Some((v, Instant::now()));
        if input { self.state.pending_source = pending } else { self.state.pending_sink = pending }
        self.pending_clear(cx);
        cx.notify();
    }

    /// The switch in a page's header; the same one stands in the row of the first page.
    pub(crate) fn page_switch(&mut self, page: Page, cx: &mut Context<Self>) -> Option<kit::Toggle> {
        let s = &self.ctx.services;
        match page {
            Page::Main | Page::Sound | Page::Battery => None,
            Page::Ethernet => {
                let net = s.network.state.read(cx);
                let link = network::wired(net)?;
                let (on, can) = link.switch(net)?;
                let name = link.iface.name.clone();
                Some(kit::toggle("ethernet-on", on).disabled(!can).on_change(cx.listener(move |this, on: &bool, _, _| {
                    let net = &this.ctx.services.network.handle;
                    if *on { net.connect_device(&name) } else { net.disconnect_device(&name) }
                })))
            }
            Page::Wifi => {
                let on = s.network.state.read(cx).wifi.as_ref()?.enabled;
                Some(kit::toggle("wifi-on", on).on_change(cx.listener(|this, on: &bool, _, _| this.ctx.services.network.handle.wifi_set_enabled(*on))))
            }
            Page::Bluetooth => {
                let on = s.bluetooth.state.read(cx).powered();
                Some(kit::toggle("bluetooth-on", on).on_change(cx.listener(|this, on: &bool, _, _| this.ctx.services.bluetooth.handle.set_powered(*on))))
            }
            Page::Awake => {
                let on = s.logind.state.read(cx).awake.mode.on();
                Some(kit::toggle("awake-on", on).on_change(cx.listener(|this, on: &bool, _, _| {
                    this.ctx.services.logind.handle.set_awake(if *on { Awake::Idle } else { Awake::Off });
                })))
            }
            Page::Night => {
                let n = s.nightlight.state.read(cx);
                Some(
                    kit::toggle("night-on", n.enabled && n.available)
                        .disabled(!n.available)
                        .on_change(cx.listener(|this, on: &bool, _, _| this.ctx.services.nightlight.handle.set_enabled(*on))),
                )
            }
        }
    }

    /// The rows in order: page (or none), glyph, name, sentence.
    fn list(&self, cx: &App) -> Vec<(Page, Icon, &'static str, String)> {
        let s = &self.ctx.services;
        let net = s.network.state.read(cx);
        let mut out = Vec::new();
        let sys = s.sysinfo.state.read(cx);
        let laptop = sys.battery.is_some();
        if let Some(b) = &sys.battery {
            out.push((Page::Battery, Icon::battery(f32::from(b.percent) / 100., b.charging()), "Battery", battery::row_text(b, battery::steady_w(b, sys))));
        }
        if let Some((ic, text)) = network::ethernet_row(net, laptop) {
            out.push((Page::Ethernet, ic, "Ethernet", text));
        }
        if let Some((ic, text)) = wifi::wifi_row(net) {
            out.push((Page::Wifi, ic, "Wi-Fi", text));
        }
        let bt = s.bluetooth.state.read(cx);
        if bt.available {
            out.push((Page::Bluetooth, Icon::Bluetooth, "Bluetooth", bluetooth::row_text(bt, s.audio.state.read(cx))));
        }
        let night = s.nightlight.state.read(cx);
        if display::night_light_visible(night) {
            out.push((Page::Night, Icon::Moon, "Night light", display::row_text(night)));
        }
        let stay = &s.logind.state.read(cx).awake;
        out.push((Page::Awake, awake::icon(stay.mode), "Stay awake", awake::row_text(stay)));
        out
    }

    pub(crate) fn main_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out: Vec<AnyElement> = Vec::new();
        for (page, ic, name, sub) in self.list(cx) {
            let mut r = kit::setting(name, name).icon(ic).sub(sub).line(!out.is_empty()).on_open(cx.listener(move |this, _: &ClickEvent, window, cx| this.go(page, window, cx)));
            if let Some(switch) = self.page_switch(page, cx) {
                r = r.control(switch);
            }
            out.push(r.into_any_element());
        }

        let (on, text) = {
            let n = self.ctx.services.notifications.state.read(cx);
            (n.dnd, n.dnd_line())
        };
        let flip = move |this: &mut Self| this.ctx.services.notifications.handle.set_dnd(!on);
        out.push(
            row("dnd", if on { Icon::BellOff } else { Icon::Bell }, "Do not disturb", text)
                .line(!out.is_empty())
                .control(kit::toggle("dnd-on", on).on_change(cx.listener(move |this, _: &bool, _, _| flip(this))))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, _| flip(this)))
                .into_any_element(),
        );
        out.push(
            kit::setting("theme", "Theme")
                .icon(Icon::Swatch)
                .sub(ashd_ui::current_theme_name(cx).title())
                .on_open(cx.listener(|this, _: &ClickEvent, _, cx| themes::open_switcher(&this.ctx.shell, cx)))
                .into_any_element(),
        );

        let values = self.values(window, cx);
        if !values.is_empty() {
            let line = theme(cx).line;
            out.push(div().h(px(1.)).mx(px(popup::PAD)).mt(px(8.)).mb(px(8.)).bg(line).into_any_element());
            out.extend(values.into_iter().map(|v| div().px(px(popup::PAD)).child(v).into_any_element()));
        }
        out
    }

    /// Volume, microphone, brightness, and where the sound goes.
    fn values(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let audio = self.ctx.services.audio.state.read(cx).clone();
        let mut out = Vec::new();
        for input in [false, true] {
            let (dev, pending) =
                if input { (audio.default_source(), self.state.pending_source) } else { (audio.default_sink(), self.state.pending_sink) };
            let Some(dev) = dev.filter(|_| audio.available) else { continue };
            let level = effective(dev.volume, pending);
            let (at, text) = shown_value(level, dev.muted);
            let ic = match (input, dev.muted) {
                (true, true) => Icon::MicOff,
                (true, false) => Icon::Mic,
                (false, muted) => volume_icon(level, muted),
            };
            let (id, mute, target) = if input { ("microphone", "microphone-mute", Target::DefaultSource) } else { ("volume", "volume-mute", Target::DefaultSink) };
            let slider = kit::slider(id, at).on_change(cx.listener(move |this, v: &f32, _, cx| this.set_volume(input, *v, cx)));
            let on_icon = cx.listener(move |this, _: &ClickEvent, _, _| this.ctx.services.audio.handle.toggle_mute(target.clone()));
            out.push(value_row(mute, ic, Some(Box::new(on_icon)), slider, text, cx).into_any_element());
        }
        out.extend(self.brightness_rows(cx).into_iter().map(|r| r.into_any_element()));
        if !audio.available {
            out.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .h(px(44.))
                    .child(icon(Icon::VolumeMute, 20.).flex_none().text_color(theme(cx).fg_muted))
                    .child(kit::meta("No sound server", cx))
                    .into_any_element(),
            );
        } else if let Some(sink) = audio.default_sink() {
            out.push(self.goes_to(sink.description.clone(), window, cx));
        }
        out
    }

    /// "Sound goes to WH-1000XM5 ›", under the lines (x 54).
    fn goes_to(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let focus = rows::stop("sound-goes-to", window, cx);
        let t = theme(cx).clone();
        let words = kit::small("Sound goes to", cx).flex_none();
        let name = kit::clip(kit::small(name, cx).text_color(t.strong));
        let (chev, strong) = (t.line_3, t.strong);
        div()
            .id("sound-goes-to")
            .relative()
            .flex()
            .items_center()
            .gap(px(6.))
            .pt(px(6.))
            .pb(px(4.))
            .ml(px(rows::INDENT - popup::PAD))
            .cursor_pointer()
            .track_focus(&focus)
            .child(kit::focus_mark(&focus, 2.))
            .child(words)
            .child(name)
            .child(hovered("chev", move |p| div().flex_none().relative().ml(px(-2.)).left(px(2. * p)).child(icon(Icon::ChevronRight, 14.).text_color(mix(chev, strong, p)))))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.go(Page::Sound, window, cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_icons_follow_level_and_mute() {
        assert_eq!(volume_icon(0.9, true), Icon::VolumeMute);
        assert_eq!(volume_icon(0.0, false), Icon::Volume0);
        assert_eq!(volume_icon(0.3, false), Icon::Volume1);
        assert_eq!(volume_icon(0.62, false), Icon::Volume);
    }

    #[test]
    fn a_muted_line_lies_at_zero_and_a_loud_one_ends_at_the_edge() {
        assert_eq!(shown_value(0.62, false), (0.62, "62".into()));
        assert_eq!(shown_value(0.62, true), (0.0, "off".into()));
        assert_eq!(shown_value(1.3, false), (1.0, "130".into()));
    }
}
