//! The Bluetooth page (SettingsPages "Bluetooth", "Pairing"): connected devices first, by type
//! (audio, input, controllers), then the paired ones that are off, then strangers a search found.
//! A row shows the device, what it does and its battery as a line of light. A click unfolds a
//! paired device: the levels of earbuds and their case, the battery of the last 24 hours, "Show in
//! the bar", and what one can do with it. A question about a pairing code (the service's agent asks
//! it) stands at the top of the page, above the list. "Pair a new device" searches for one; that is
//! the only way to a search.

use gpui::{
    AnyElement, ClickEvent, Context, Div, Focusable as _, IntoElement as _, ParentElement as _, SharedString, Styled as _, Window, div,
    prelude::*, px,
};
use ashd_svc_audio::AudioState;
use ashd_svc_bluetooth::{
    BatterySample, BluetoothState, Busy, Device, PairingKind, PairingReply, PairingRequest,
    battery::{self, HISTORY_SECS},
};
use ashd_svc_nightlight::local_now;
use ashd_shell_core::Panel as _;
use ashd_ui::{Design, Icon, kit, light_chart, light_line, theme};

use crate::{
    QuickSettingsPanel,
    rows::{self, INDENT, foot, row, sec, text_field},
    sound,
};

/// Points of the 24 h chart: one every 20 minutes.
const CHART: usize = 73;

/// The glyph of a device (earbuds, headphones, mouse, keyboard, controller, phone …).
pub(crate) fn device_icon(d: &Device) -> Icon {
    let name = d.glyph();
    Icon::ALL.iter().copied().find(|ic| ic.path().strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg")) == Some(name)).unwrap_or(Icon::Bluetooth)
}

/// The sentence of the row on the first page: "WH-1000XM5, 84%". Of several devices the one the
/// sound goes to, else the first of the list.
pub(crate) fn row_text(s: &BluetoothState, audio: &AudioState) -> String {
    if !s.powered() {
        return "Off".into();
    }
    let list = ordered(&s.devices);
    match list.iter().find(|d| plays(d, audio)).or(list.first()).filter(|d| d.connected) {
        Some(d) => d.level().map_or_else(|| d.label().to_string(), |l| format!("{}, {l}%", d.label())),
        None => "On".into(),
    }
}

/// The line under a device's name. `plays`: the sound goes to it.
pub(crate) fn state_text(d: &Device, plays: bool) -> &'static str {
    match (d.busy, d.connected, d.paired) {
        (Some(Busy::Connecting), ..) => "Connecting…",
        (Some(Busy::Disconnecting), ..) => "Disconnecting…",
        (Some(Busy::Pairing), ..) => "Pairing…",
        (None, true, _) if plays => "Sound goes here",
        (None, true, _) if d.buds.is_some_and(|b| b.case_charging) => "Case is charging",
        (None, true, _) if d.charging => "Charging",
        (None, true, _) => "Connected",
        // BlueZ does not say whether a device that is off is near.
        (None, false, true) => "Paired, not connected",
        (None, false, false) => "Not paired",
    }
}

/// Does the sound go to `d` right now?
fn plays(d: &Device, audio: &AudioState) -> bool {
    d.connected && audio.default_sink().is_some_and(|s| sound::is_of(s, d))
}

/// What a click on a row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowAction {
    /// A paired device: show / hide its details.
    Expand,
    Pair,
    Nothing,
}

pub(crate) fn row_action(d: &Device) -> RowAction {
    match (d.busy, d.paired) {
        (Some(_), _) => RowAction::Nothing,
        (None, true) => RowAction::Expand,
        (None, false) => RowAction::Pair,
    }
}

/// Row order: connected devices by type (audio, input, controllers, the rest) and name,
/// then paired devices that are off, then strangers (in the service's order: signal).
pub(crate) fn ordered(devices: &[Device]) -> Vec<&Device> {
    let mut connected: Vec<&Device> = devices.iter().filter(|d| d.connected).collect();
    connected.sort_by_key(|d| (d.type_rank(), d.label().to_lowercase()));
    connected
        .into_iter()
        .chain(devices.iter().filter(|d| !d.connected && d.paired))
        .chain(devices.iter().filter(|d| !d.connected && !d.paired))
        .collect()
}

/// `482913` → `482 913`.
pub(crate) fn format_passkey(p: u32) -> String {
    let s = format!("{p:06}");
    format!("{} {}", &s[..3], &s[3..])
}

/// Prompt wording: the question and, for codes, the code to show big.
pub(crate) fn prompt_text(r: &PairingRequest) -> (String, Option<String>) {
    let who = if r.name.is_empty() { r.address.clone() } else { r.name.clone() };
    match &r.kind {
        PairingKind::Confirm { passkey } => (format!("Does this code match the one on {who}?"), Some(format_passkey(*passkey))),
        PairingKind::DisplayPasskey { passkey, .. } => (format!("Type this code on {who}, then press Enter."), Some(format_passkey(*passkey))),
        PairingKind::DisplayPin { pin } => (format!("Type this PIN on {who}."), Some(pin.clone())),
        PairingKind::RequestPin => (format!("Enter the PIN for {who}."), None),
        PairingKind::RequestPasskey => (format!("Enter the 6-digit passkey for {who}."), None),
        PairingKind::Authorize => (format!("{who} wants to pair or connect."), None),
        PairingKind::AuthorizeService { .. } => (format!("{who} asks to use a service."), None),
    }
}

/// The levels of the last 24 hours, evenly spaced; `None` before the first one is known.
pub(crate) fn day(samples: &[BatterySample], level: u8, now: u64) -> Vec<Option<f32>> {
    let start = now.saturating_sub(HISTORY_SECS);
    (0..CHART as u64)
        .map(|i| {
            let at = start + HISTORY_SECS * i / (CHART as u64 - 1);
            if at >= now {
                return Some(f32::from(level));
            }
            samples.iter().rev().find(|s| s.at <= at).map(|s| f32::from(s.level))
        })
        .collect()
}

/// How long it lasts, in words: "About 24 h left.", "Full in 1 h." Empty while unknown.
pub(crate) fn eta_line(d: &Device, bt: &BluetoothState, now: u64) -> String {
    let Some(level) = d.level() else { return String::new() };
    let charging = d.charging && d.buds.is_none();
    let text = battery::eta_text(battery::estimate(bt.history_of(&d.address), level, charging, now), level);
    let text = text.trim_start_matches("charging · ").replace('≈', "about").replace(" — ", ", ").replace(" · ", ", ");
    let mut c = text.chars();
    match c.next() {
        Some(f) => format!("{}{}.", f.to_uppercase(), c.as_str()),
        None => String::new(),
    }
}

/// The service's `connect: Page Timeout` as a sentence.
pub(crate) fn error_text(e: &str) -> String {
    let what = match e.split_once(": ") {
        Some((what, why)) if !what.contains(' ') || what.len() < 20 => format!("Could not {what}: {why}"),
        _ => format!("That did not work: {e}"),
    };
    what.trim_end_matches('.').to_string() + "."
}

impl QuickSettingsPanel {
    pub(crate) fn pick_device(&mut self, d: &Device, cx: &mut Context<Self>) {
        match row_action(d) {
            RowAction::Expand => {
                let open = &mut self.state.conn.bt_open;
                *open = (open.as_deref() != Some(d.path.as_str())).then(|| d.path.clone());
            }
            RowAction::Pair => self.ctx.services.bluetooth.handle.pair(&d.path),
            RowAction::Nothing => {}
        }
        cx.notify();
    }

    pub(crate) fn bluetooth_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let bt = self.ctx.services.bluetooth.state.read(cx).clone();
        let audio = self.ctx.services.audio.state.read(cx).clone();
        let t = theme(cx).clone();
        let mut out: Vec<AnyElement> = Vec::new();
        if !bt.powered() {
            out.push(sec().pt(px(4.)).pb(px(20.)).child(kit::body("Turn it on to connect your devices.", cx).text_color(t.fg_muted)).into_any_element());
            return out;
        }
        if let Some(p) = &bt.pairing {
            out.push(self.pairing_prompt(p, window, cx).into_any_element());
        }
        if let Some(e) = &bt.error {
            out.push(sec().pt(px(4.)).pb(px(12.)).child(kit::small(error_text(e), cx).text_color(t.strong)).into_any_element());
        }
        if bt.devices.is_empty() && bt.pairing.is_none() {
            out.push(sec().pt(px(4.)).pb(px(16.)).child(kit::body("No devices yet.", cx).text_color(t.fg_muted)).into_any_element());
        }
        for (ix, d) in ordered(&bt.devices).into_iter().enumerate() {
            let open = d.paired && self.state.conn.bt_open.as_deref() == Some(d.path.as_str());
            let entry = div().flex().flex_col().child(self.device_row(d, ix, plays(d, &audio), cx));
            out.push(if open { entry.child(self.device_details(d, ix, &bt, cx)) } else { entry }.into_any_element());
        }
        let foot = foot(cx);
        out.push(
            if bt.scanning() {
                foot.child(rows::looking("Looking for devices…", cx))
                    .child(div().flex_1())
                    .child(kit::link("bt-stop", "Stop").on_click(cx.listener(|this, _: &ClickEvent, _, _| this.ctx.services.bluetooth.handle.stop_discovery())))
            } else {
                foot.child(kit::link("bt-pair-new", "Pair a new device").on_click(cx.listener(|this, _: &ClickEvent, _, _| this.ctx.services.bluetooth.handle.start_discovery())))
            }
            .into_any_element(),
        );
        out
    }

    fn device_row(&mut self, d: &Device, ix: usize, plays: bool, cx: &mut Context<Self>) -> rows::Row {
        let t = theme(cx);
        let mut r = row(("bt-dev", ix), device_icon(d), d.label().to_string(), state_text(d, plays)).height(56.);
        if row_action(d) != RowAction::Nothing {
            let dev = d.clone();
            r = r.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_device(&dev, cx)));
        }
        let path = d.path.clone();
        if d.busy.is_some() {
            r.control(ashd_ui::spinner(("bt-busy", ix), 16., t.fg_muted))
        } else if let Some(level) = d.level().filter(|_| d.connected) {
            r.control(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(14.))
                    .child(div().w(px(56.)).child(light_line(f32::from(level) / 100.).key(("bt-level", ix))))
                    .child(kit::num(format!("{level}%"), cx).w(px(32.)).flex().justify_end()),
            )
        } else if d.connected {
            r
        } else if d.paired {
            r.control(kit::button(("bt-connect", ix), "Connect").small().on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.ctx.services.bluetooth.handle.connect(&path))))
        } else {
            r.control(kit::button(("bt-pair", ix), "Pair").small().on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.ctx.services.bluetooth.handle.pair(&path))))
        }
    }

    /// The unfolded part under a paired device's row (2 20 18 54).
    fn device_details(&mut self, d: &Device, ix: usize, bt: &BluetoothState, cx: &mut Context<Self>) -> Div {
        let mut col = div().flex().flex_col().flex_none().pt(px(2.)).pr(px(20.)).pb(px(18.)).pl(px(INDENT));
        if d.connected {
            for (name, level) in d.buds.map(|b| [("Left", b.left), ("Right", b.right), ("Case", b.case)]).into_iter().flatten() {
                let Some(level) = level else { continue };
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .h(px(32.))
                        .child(kit::small(name, cx).w(px(48.)).flex_none())
                        .child(div().flex_1().min_w(px(0.)).child(light_line(f32::from(level) / 100.).key(name)))
                        .child(kit::num(format!("{level}%"), cx).w(px(40.)).flex().justify_end()),
                );
            }
            let now = battery::unix_now();
            if let Some(level) = d.level() {
                let points = day(bt.history_of(&d.address), level, now);
                col = if !rows::has_line(&points) {
                    col.child(rows::no_line_yet("Its battery is watched from now on. The last day will stand here.", 48., cx))
                } else {
                    col.child(
                    light_chart(("bt-day", ix), points).unit("%").format(|v| format!("{v:.0}%").into()).top(100.).height(48.).ends(format!("yesterday {}", local_now()), "now"),
                )
                };
            }
            let eta = eta_line(d, bt, now);
            if !eta.is_empty() {
                col = col.child(kit::meta(eta, cx).mt(px(6.)));
            }
        }
        // Not on the board: what the link carries, and the address.
        let facts: Vec<(&'static str, String)> =
            [("Profile", d.profile.clone().map(|p| p.replace(" · ", ", "))), ("Address", Some(d.address.clone()))].into_iter().filter_map(|(k, v)| Some((k, v.filter(|v| !v.is_empty())?))).collect();
        col = col.child(kit::facts(facts, cx).mt(px(6.)));

        let shown = bt.shows_in_bar(d);
        let address = d.address.clone();
        col = col.child(
            div()
                .flex()
                .items_center()
                .mt(px(12.))
                .child(kit::small("Show in the bar", cx).flex_1())
                .child(kit::toggle(("bt-bar", ix), shown).on_change(cx.listener(move |this, on: &bool, _, _| this.ctx.services.bluetooth.handle.set_pinned(&address, *on)))),
        );
        let (p1, p2) = (d.path.clone(), d.path.clone());
        let mut links = div().flex().gap(px(18.)).mt(px(12.));
        if d.connected && d.is_audio() {
            links = links.child(kit::link(("bt-audio", ix), "Audio settings").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.run(["pavucontrol"], cx))));
        }
        if d.connected {
            links = links.child(kit::link(("bt-disconnect", ix), "Disconnect").on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.ctx.services.bluetooth.handle.disconnect(&p1))));
        }
        col.child(links.child(kit::link(("bt-forget", ix), "Forget").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.ctx.services.bluetooth.handle.remove(&p2);
            this.state.conn.bt_open = None;
            this.state.focus.focus(window, cx);
            cx.notify();
        }))))
    }

    /// The field for a PIN or a passkey, with the keyboard in it, once the question needs one.
    pub(crate) fn pairing_field(&mut self, req: &PairingRequest, window: &mut Window, cx: &mut Context<Self>) {
        let hint = match (&req.kind, self.ctx.shell.face(Self::ID, cx)) {
            (PairingKind::RequestPasskey, _) => "000000",
            (PairingKind::RequestPin, Design::Classic) => "PIN",
            (PairingKind::RequestPin, Design::Lumen) => "",
            _ => return,
        };
        if self.state.conn.bt_input.is_none() {
            let input = self.text_input(hint, false, |this, _, cx| this.answer_typed(cx), |this, _, cx| this.reject_pairing(cx), window, cx);
            input.focus_handle(cx).focus(window, cx);
            self.state.conn.bt_input = Some(input);
        }
    }

    /// The agent's question, at the top of the page (SettingsPages, "Pairing").
    fn pairing_prompt(&mut self, req: &PairingRequest, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let (text, code) = prompt_text(req);
        let seq = req.seq;
        let passkey = matches!(req.kind, PairingKind::RequestPasskey);
        let needs_input = passkey || matches!(req.kind, PairingKind::RequestPin);
        self.pairing_field(req, window, cx);
        let mut col = sec().pb(px(20.)).child(kit::body(text, cx).text_color(t.fg_muted));
        if let Some(code) = code {
            let typed = match &req.kind {
                PairingKind::DisplayPasskey { entered, .. } => usize::from(*entered),
                _ => 0,
            };
            // Digits that were typed on the other side go out (the space is no digit).
            let mut n = 0;
            let digits = code.chars().map(|c| {
                let out = c != ' ' && n < typed;
                n += usize::from(c != ' ');
                div().when(out, |d| d.text_color(t.line_3)).child(SharedString::from(c.to_string()))
            });
            col = col.child(kit::display("", cx).flex().mt(px(14.)).font_family(t.font_mono.clone()).children(digits.collect::<Vec<_>>()));
        }
        if let Some(input) = self.state.conn.bt_input.clone().filter(|_| needs_input) {
            col = col.child(div().flex().mt(px(12.)).child(text_field(if passkey { "Passkey" } else { "PIN" }, &input, window, cx)));
        }
        let (yes, no) = match &req.kind {
            PairingKind::Confirm { .. } => ("Pair", "Reject"),
            PairingKind::Authorize | PairingKind::AuthorizeService { .. } => ("Allow", "Deny"),
            PairingKind::RequestPin | PairingKind::RequestPasskey => ("Pair", "Cancel"),
            // Only shows a code: the other device answers.
            PairingKind::DisplayPasskey { .. } | PairingKind::DisplayPin { .. } => return col,
        };
        col.child(
            div()
                .flex()
                .gap(px(8.))
                .mt(px(18.))
                .child(kit::button("bt-prompt-yes", yes).primary().on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if needs_input { this.answer_typed(cx) } else { this.ctx.services.bluetooth.handle.reply_pairing(seq, PairingReply::Accept) }
                })))
                .child(kit::button("bt-prompt-no", no).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.reject_pairing(cx)))),
        )
    }

    pub(crate) fn reject_pairing(&mut self, cx: &mut Context<Self>) {
        let bt = &self.ctx.services.bluetooth;
        if let Some(p) = &bt.state.read(cx).pairing {
            bt.handle.reply_pairing(p.seq, PairingReply::Reject);
        }
        self.state.conn.bt_input = None;
        cx.notify();
    }

    /// The PIN or passkey that was typed; an impossible passkey stays in the field.
    pub(crate) fn answer_typed(&mut self, cx: &mut Context<Self>) {
        let bt = &self.ctx.services.bluetooth;
        let (Some(p), Some(input)) = (&bt.state.read(cx).pairing, &self.state.conn.bt_input) else { return };
        let text = input.read(cx).text().trim().to_string();
        let reply = if matches!(p.kind, PairingKind::RequestPasskey) {
            match text.parse::<u32>() {
                Ok(k) if k <= 999_999 => PairingReply::Passkey(k),
                _ => return,
            }
        } else {
            PairingReply::Pin(text)
        };
        bt.handle.reply_pairing(p.seq, reply);
        self.state.conn.bt_input = None;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_bluetooth::mock::scenario;

    use super::*;

    #[test]
    fn the_row_on_the_first_page() {
        let none = AudioState::default();
        let row = |n: &str| row_text(&scenario(n).unwrap(), &none);
        assert_eq!(row("devices"), "WH-1000XM5, 82%", "QuickSettings");
        assert_eq!((row("on"), row("off")), ("On".into(), "Off".into()));
        let mut s = scenario("devices").unwrap();
        s.devices.iter_mut().for_each(|d| d.battery = None);
        assert_eq!(row_text(&s, &none), "WH-1000XM5");
        // two pairs of headphones: the one that plays
        let s = scenario("batteries").unwrap();
        assert_eq!(row_text(&s, &none), "Galaxy Buds2, 61%");
        let hp = s.devices.iter().find(|d| d.label() == "WH-1000XM5").unwrap();
        assert_eq!(row_text(&s, &sink(format!("bluez_output.{}.1", hp.address.replace(':', "_")))), "WH-1000XM5, 82%");
    }

    fn sink(name: String) -> AudioState {
        AudioState { available: true, sinks: vec![ashd_svc_audio::Device { name, is_default: true, ..Default::default() }], sources: vec![] }
    }

    #[test]
    fn rows_and_actions() {
        let s = scenario("batteries").unwrap();
        let by = |n: &str| s.devices.iter().find(|d| d.label() == n).unwrap().clone();
        let hp = by("WH-1000XM5");
        assert_eq!((state_text(&hp, true), state_text(&hp, false)), ("Sound goes here", "Connected"));
        assert_eq!(state_text(&by("Galaxy Buds2"), false), "Case is charging");
        assert_eq!(state_text(&by("DualSense"), false), "Charging");
        assert_eq!(row_action(&hp), RowAction::Expand);
        assert_eq!(state_text(&by("Pixel 8"), false), "Paired, not connected");
        let s = scenario("devices").unwrap();
        let mut mouse = s.devices.iter().find(|d| d.label() == "MX Anywhere 3").unwrap().clone();
        assert_eq!((row_action(&mouse), state_text(&mouse, false)), (RowAction::Pair, "Not paired"));
        mouse.busy = Some(Busy::Pairing);
        assert_eq!((row_action(&mouse), state_text(&mouse, false)), (RowAction::Nothing, "Pairing…"));
    }

    #[test]
    fn the_sound_goes_to_the_device_whose_address_the_sink_carries() {
        let s = scenario("batteries").unwrap();
        let d = s.devices.iter().find(|d| d.label() == "WH-1000XM5").unwrap();
        assert!(plays(d, &sink(format!("bluez_output.{}.1", d.address.replace(':', "_")))));
        assert!(!plays(d, &sink("alsa_output.pci".into())));
    }

    #[test]
    fn connected_first_by_type_then_paired_then_strangers() {
        let s = scenario("batteries").unwrap();
        let names: Vec<&str> = ordered(&s.devices).iter().map(|d| d.label()).collect();
        assert_eq!(names, ["Galaxy Buds2", "WH-1000XM5", "Keychron K3", "MX Master 3S", "DualSense", "Pixel 8"]);
        let mixed = scenario("devices").unwrap();
        let names: Vec<&str> = ordered(&mixed.devices).iter().map(|d| d.label()).collect();
        assert_eq!(names, ["WH-1000XM5", "Keychron K3", "Pixel 8", "MX Anywhere 3"]);
    }

    #[test]
    fn errors_are_sentences() {
        assert_eq!(error_text(scenario("error").unwrap().error.as_deref().unwrap()), "Could not connect: Page Timeout.");
        assert_eq!(error_text("Not Ready."), "That did not work: Not Ready.");
    }

    #[test]
    fn icons_by_kind() {
        let s = scenario("batteries").unwrap();
        let icons: Vec<Icon> = ordered(&s.devices).iter().map(|d| device_icon(d)).collect();
        assert_eq!(icons, [Icon::Earbuds, Icon::Headphones, Icon::Keyboard, Icon::Mouse, Icon::Gamepad, Icon::Phone]);
    }

    #[test]
    fn how_long_it_lasts_in_words() {
        let s = scenario("batteries").unwrap();
        let now = battery::unix_now();
        let line = |n: &str| eta_line(s.devices.iter().find(|d| d.label() == n).unwrap(), &s, now);
        let hp = line("WH-1000XM5");
        assert!(hp.starts_with("About ") && hp.ends_with(" left."), "{hp}");
        let mouse = line("MX Master 3S");
        assert!(mouse.ends_with("charge soon.") && !mouse.contains('—'), "{mouse}");
        let pad = line("DualSense");
        assert!(pad.starts_with("Full in"), "{pad}");
        assert_eq!(line("Pixel 8"), "");
    }

    #[test]
    fn the_day_begins_where_it_is_known() {
        let now = 1_000_000;
        let at = |h: u64, level| BatterySample { at: now - h * 3600, level, charging: false };
        let v = day(&[at(12, 90), at(6, 70)], 60, now);
        assert_eq!(v.len(), CHART);
        assert_eq!((v[0], v[35]), (None, None));
        assert_eq!((v[36], v[53], v[54]), (Some(90.), Some(90.), Some(70.)));
        assert_eq!(v[72], Some(60.), "the last point is the level in the row");
    }

    #[test]
    fn passkey_formatting_and_prompt_wording() {
        assert_eq!(format_passkey(482_913), "482 913");
        assert_eq!(format_passkey(42), "000 042");
        let s = scenario("pairing").unwrap();
        let (q, code) = prompt_text(s.pairing.as_ref().unwrap());
        assert_eq!(q, "Does this code match the one on MX Anywhere 3?", "SettingsPages");
        assert_eq!(code.as_deref(), Some("482 913"));
        let d = scenario("pairing-display").unwrap();
        assert_eq!(prompt_text(d.pairing.as_ref().unwrap()).1.as_deref(), Some("118 204"));
    }
}
