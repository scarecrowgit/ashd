//! Bluetooth tile and section of the quick-settings panel (det-06 / det-12 tiles, board
//! "Bluetooth and device batteries"): rows connected first, by type (audio, input,
//! controllers), then paired-but-off in `fg-muted`, then strangers in range. A row shows the
//! device glyph, name, state and its battery (22 × 10 glyph + percent; earbuds L / R / case
//! separately). A click expands a paired device: the 24 h battery chart with "≈ N h left",
//! the profile / codec, the address, "Show in status bar" and Disconnect / Forget / Audio
//! settings (Connect / Forget when it is off). A stranger is paired by a click. A Scan
//! control with a spinner, the footer "Pair a new device…" and the inline pairing prompt
//! fed by the service's pairing agent. Hidden entirely while BlueZ is unavailable.

use gpui::{
    Focusable as _,
    ClickEvent, Context, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, Window, div, prelude::*, px,
};
use ashd_svc_bluetooth::{
    BluetoothState, Busy, Device, PairingKind, PairingReply, PairingRequest,
    battery::{self, Eta},
};
use ashd_ui::{BatteryTone, CheckState, Icon, TextInput, TextInputEvent, battery_level, checkbox_box, hover_wash, icon, label, theme};

use crate::{
    QuickSettingsPanel, fold, sparkline, tile,
    network::{ConnSection, Tone, caps, card_with, field, small_button, tone_color},
};

/// The glyph of a device (earbuds, headphones, mouse, keyboard, controller, phone …).
pub(crate) fn device_icon(d: &Device) -> Icon {
    let name = d.glyph();
    Icon::ALL.iter().copied().find(|ic| ic.path().strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg")) == Some(name)).unwrap_or(Icon::Bluetooth)
}

/// The caps state under the name (`None` for a stranger in range).
pub(crate) fn state_text(d: &Device) -> Option<(&'static str, Tone)> {
    match (d.busy, d.connected, d.paired) {
        (Some(Busy::Connecting), _, _) => Some(("connecting", Tone::Accent)),
        (Some(Busy::Disconnecting), _, _) => Some(("disconnecting", Tone::Muted)),
        (Some(Busy::Pairing), _, _) => Some(("pairing", Tone::Accent)),
        // earbuds keep it short: their row carries L / R / case
        (None, true, _) if d.is_audio() && d.buds.is_none() => Some(("connected · audio output", Tone::Ok)),
        (None, true, _) => Some(("connected", Tone::Ok)),
        (None, false, true) => Some(("paired · off", Tone::Muted)),
        _ => None,
    }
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

/// The line over the chart: `≈ 24 h left`; for earbuds `buds ≈ 4 h left · case charging`.
pub(crate) fn eta_line(d: &Device, bt: &BluetoothState, now: u64) -> (String, Tone) {
    let Some(level) = d.level() else { return (String::new(), Tone::Muted) };
    let charging = d.charging && d.buds.is_none();
    let eta = battery::estimate(bt.history_of(&d.address), level, charging, now);
    let mut text = battery::eta_text(eta, level);
    if let Some(b) = d.buds {
        text = if text.is_empty() { "buds".into() } else { format!("buds {text}") };
        if b.case_charging {
            text.push_str(" · case charging");
        }
    }
    let low = level <= battery::LOW && !charging && matches!(eta, Eta::Left(_) | Eta::Unknown);
    (text, if low { Tone::Warn } else { Tone::Muted })
}

fn title(s: &BluetoothState) -> String {
    match (s.connected_count(), s.devices.len()) {
        (0, 0) => "bluetooth".into(),
        (0, 1) => "bluetooth · 1 device".into(),
        (0, n) => format!("bluetooth · {n} devices"),
        (c, _) => format!("bluetooth · {c} connected"),
    }
}

/// Text sizes of the board: name sans 12.5, state mono caps 9.5, percent mono 11.5 / 500.
const NAME_SIZE: f32 = 12.5;
const STATE_SIZE: f32 = 9.5;
const PCT_SIZE: f32 = 11.5;
const PCT_W: f32 = 30.0;
/// Row: at least 44 high, padding 6 10, 2 px accent rule on the left when expanded.
const ROW_MIN_H: f32 = 44.0;
const RULE_W: f32 = 2.0;

impl QuickSettingsPanel {
    /// The Bluetooth tile; `None` while BlueZ is unavailable.
    pub(crate) fn bluetooth_tile(&mut self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let bt = self.ctx.services.bluetooth.state.read(cx).clone();
        if !bt.available {
            return None;
        }
        let t = theme(cx).clone();
        let on = bt.powered();
        let open = self.state.conn.section == Some(ConnSection::Bluetooth);
        let fg = if on { t.on_accent } else { t.fg_muted };
        Some(
            tile("tile-bluetooth", if on { Icon::Bluetooth } else { Icon::BluetoothOff }, "Bluetooth", &bt.tile_subtitle(), on, cx)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    let next = if this.state.conn.section == Some(ConnSection::Bluetooth) { None } else { Some(ConnSection::Bluetooth) };
                    this.set_section(next, cx);
                }))
                .child(icon(if open { Icon::ChevronDown } else { Icon::ChevronRight }, 12.).text_color(fg)),
        )
    }

    fn pick_device(&mut self, d: &Device, cx: &mut Context<Self>) {
        match row_action(d) {
            RowAction::Expand => {
                let cs = &mut self.state.conn;
                let open = cs.bt_open.as_deref() != Some(d.path.as_str());
                cs.bt_open = open.then(|| d.path.clone());
                cs.bt_view = None;
                if open {
                    fold::set(&mut cs.bt_view, true, std::time::Instant::now());
                }
            }
            RowAction::Pair => self.ctx.services.bluetooth.handle.pair(&d.path),
            RowAction::Nothing => {}
        }
        cx.notify();
    }

    /// The battery readout on the right of a row: one glyph, or L / R / case for earbuds.
    fn row_levels(d: &Device, cx: &gpui::App) -> Option<Div> {
        let t = theme(cx).clone();
        if let Some(b) = d.buds.filter(|b| b.left.is_some() || b.right.is_some() || b.case.is_some()) {
            let part = |name: &'static str, id: &'static str, level: Option<u8>, charging: bool| {
                level.map(|l| {
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(4.))
                        .child(caps(name, t.fg_muted, cx).text_size(px(STATE_SIZE)))
                        .child(battery_level(id, l, charging, 16.0, 8.0, true, PCT_SIZE, PCT_W, 6.0, &t))
                })
            };
            return Some(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .children(part("L", "bt-pulse-l", b.left, false))
                    .children(part("R", "bt-pulse-r", b.right, false))
                    .children(part("case", "bt-pulse-case", b.case, b.case_charging)),
            );
        }
        d.battery.map(|l| battery_level("bt-pulse", l, d.charging, 22.0, 10.0, true, PCT_SIZE, PCT_W, 6.0, &t))
    }

    /// The expanded part under a paired device's row.
    fn device_details(&mut self, d: &Device, ix: usize, bt: &BluetoothState, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let mono = |text: SharedString, color| div().font_family(t.font_mono.clone()).text_size(px(PCT_SIZE)).text_color(color).child(text);
        let base = div().flex().flex_col().gap(px(10.)).pl(px(12. - RULE_W)).pr(px(12.)).pt(px(10.)).pb(px(12.)).bg(t.surface_2).border_l(px(RULE_W)).border_color(t.accent);
        let path = d.path.clone();
        if !d.connected {
            let (p1, p2) = (path.clone(), path);
            return base.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex_1().font_family(t.font_sans.clone()).text_size(px(12.)).text_color(t.fg_muted).child("Not in range or switched off."))
                    .child(small_button(ElementId::from(("bt-connect", ix as u32)), "Connect", false, false, cx).on_click(cx.listener(move |this, _: &ClickEvent, _, _| {
                        this.ctx.services.bluetooth.handle.connect(&p1);
                    })))
                    .child(small_button(ElementId::from(("bt-forget", ix as u32)), "Forget", false, true, cx).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.ctx.services.bluetooth.handle.remove(&p2);
                        this.state.conn.bt_open = None;
                        cx.notify();
                    }))),
            );
        }
        let now = battery::unix_now();
        let mut col = base;
        if let Some(level) = d.level() {
            let (eta, tone) = eta_line(d, bt, now);
            col = col.child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .gap(px(10.))
                    .child(caps("battery · last 24 h", t.fg_muted, cx))
                    .child(div().min_w_0().truncate().font_family(t.font_mono.clone()).text_size(px(11.)).text_color(tone_color(&t, tone)).child(eta)),
            );
            let points = battery::chart_points(bt.history_of(&d.address), now);
            let stroke = match BatteryTone::of(level, d.charging && d.buds.is_none()) {
                BatteryTone::Low | BatteryTone::Critical => t.warn,
                _ => t.accent,
            };
            col = col.child(sparkline::battery_chart(points, stroke, t.line));
        }
        let mut facts = div().flex().flex_col().gap(px(4.));
        for (k, v) in [("profile", d.profile.clone()), ("address", Some(d.address.clone()))] {
            if let Some(v) = v.filter(|v| !v.is_empty()) {
                facts = facts.child(div().flex().gap(px(10.)).child(mono(k.into(), t.fg_muted).w(px(84.)).flex_none()).child(mono(v.into(), t.fg).min_w_0().truncate()));
            }
        }
        let pinned = bt.is_pinned(&d.address);
        let address = d.address.clone();
        let show = div()
            .id(ElementId::from(("bt-pin", ix as u32)))
            .flex()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .child(checkbox_box(CheckState::from(pinned), cx))
            .child(div().font_family(t.font_sans.clone()).text_size(px(NAME_SIZE)).text_color(t.fg).child("Show in status bar"))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.ctx.services.bluetooth.handle.set_pinned(&address, !pinned)));
        let (p1, p2) = (path.clone(), path);
        let mut buttons = div()
            .flex()
            .gap(px(6.))
            .child(small_button(ElementId::from(("bt-disconnect", ix as u32)), "Disconnect", false, false, cx).on_click(cx.listener(move |this, _: &ClickEvent, _, _| {
                this.ctx.services.bluetooth.handle.disconnect(&p1);
            })))
            .child(small_button(ElementId::from(("bt-forget", ix as u32)), "Forget", false, true, cx).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.ctx.services.bluetooth.handle.remove(&p2);
                this.state.conn.bt_open = None;
                cx.notify();
            })));
        if d.is_audio() {
            buttons = buttons.child(small_button(ElementId::from(("bt-audio", ix as u32)), "Audio settings", false, true, cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                // the sound server's own mixer (launched through niri)
                this.ctx.shell.spawn(["pavucontrol"], cx);
                this.ctx.shell.close_modal(cx);
            })));
        }
        col.child(facts).child(show).child(buttons)
    }

    pub(crate) fn bluetooth_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let bt = self.ctx.services.bluetooth.state.read(cx).clone();
        if !bt.available {
            return None;
        }
        let t = theme(cx).clone();
        let s2 = t.surface_2;
        let handle = self.ctx.services.bluetooth.handle.clone();

        // Header: scan control + power toggle.
        let scan: gpui::AnyElement = if !bt.powered() {
            div().into_any_element()
        } else if bt.scanning() {
            div()
                .id("bt-scan")
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .child(ashd_ui::spinner("bt-scan-spin", 12., t.accent))
                .child(caps("scanning", t.fg_muted, cx))
                .on_click(cx.listener(|this, _: &ClickEvent, _, _| this.ctx.services.bluetooth.handle.stop_discovery()))
                .into_any_element()
        } else {
            small_button("bt-scan", "Scan", false, true, cx)
                .on_click(cx.listener(|this, _: &ClickEvent, _, _| this.ctx.services.bluetooth.handle.start_discovery()))
                .into_any_element()
        };
        let power = ashd_ui::toggle("bt-power", bt.powered(), { let h = handle.clone(); move |on, _, _| h.set_powered(*on) }, cx);
        let header_right = div().flex().items_center().gap(px(10.)).child(scan).child(power);

        let mut body = div().flex().flex_col();
        if !bt.powered() {
            body = body.child(div().px(px(10.)).py(px(12.)).child(label("bluetooth is off", cx)));
        } else {
            let mut rows = div().flex().flex_col().py(px(4.));
            if bt.devices.is_empty() && bt.pairing.is_none() {
                rows = rows.child(div().px(px(10.)).py(px(8.)).child(label("no devices · scan to find some", cx)));
            }
            // A pairing prompt for a device that is not listed (yet) goes first.
            let listed = bt.pairing.as_ref().is_some_and(|p| bt.device(&p.path).is_some());
            if let (Some(p), false) = (bt.pairing.as_ref(), listed) {
                rows = rows.child(self.pairing_prompt(p, window, cx));
            }
            let now = std::time::Instant::now();
            let (reveal, fade) = fold::progress(&self.state.conn.bt_view, now);
            let devices: Vec<Device> = ordered(&bt.devices).into_iter().cloned().collect();
            for (ix, d) in devices.iter().enumerate() {
                let open = self.state.conn.bt_open.as_deref() == Some(d.path.as_str()) && d.paired;
                let dev = d.clone();
                let off = !d.connected;
                let ink = if off { t.fg_muted } else { t.fg };
                let state = state_text(d);
                let right: Option<gpui::AnyElement> = match (d.busy, state) {
                    (Some(_), Some((txt, tone))) => Some(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(ashd_ui::spinner(ElementId::from(("bt-busy", ix as u32)), 12., t.accent))
                            .child(caps(txt, tone_color(&t, tone), cx))
                            .into_any_element(),
                    ),
                    _ if d.connected => Self::row_levels(d, cx).map(IntoElement::into_any_element),
                    _ => None,
                };
                let row = div()
                    .id(ElementId::from(("bt-dev", ix as u32)))
                    .relative()
                    .min_h(px(ROW_MIN_H))
                    .pl(px(10. - RULE_W))
                    .pr(px(10.))
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .border_l(px(RULE_W))
                    .border_color(if open { t.accent } else { gpui::transparent_black() })
                    .when(row_action(d) != RowAction::Nothing, |r| r.cursor_pointer())
                    .when(open, |r| r.bg(t.surface_2))
                    .when(!open, |r| r.child(hover_wash(s2, None, t.radius_control)))
                    .child(icon(device_icon(d), 17.).text_color(ink))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(div().truncate().font_family(t.font_sans.clone()).text_size(px(NAME_SIZE)).text_color(ink).child(d.label().to_string()))
                            .children(state.filter(|_| d.busy.is_none()).map(|(txt, tone)| caps(txt, tone_color(&t, tone), cx).text_size(px(STATE_SIZE)).truncate())),
                    )
                    .children(right)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_device(&dev, cx)));
                rows = rows.child(row);
                if open {
                    let details = self.device_details(d, ix, &bt, cx);
                    rows = rows.child(ashd_ui::reveal(ElementId::from(("bt-details", ix as u32)), reveal, move |_| details.opacity(fade)));
                }
                if let Some(p) = bt.pairing.as_ref().filter(|p| p.path == d.path) {
                    rows = rows.child(self.pairing_prompt(p, window, cx));
                }
            }
            body = body.child(rows).child(
                div()
                    .id("bt-pair-new")
                    .relative()
                    .h(px(32.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .border_t_1()
                    .border_color(t.line)
                    .cursor_pointer()
                    .child(hover_wash(s2, None, t.radius_control))
                    .child(icon(Icon::Plus, 12.).text_color(t.fg_muted))
                    .child(div().font_family(t.font_sans.clone()).text_size(px(12.)).text_color(t.fg_muted).child(if bt.scanning() { "Looking for devices…" } else { "Pair a new device…" }))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, _| this.ctx.services.bluetooth.handle.start_discovery())),
            );
        }
        if let Some(e) = &bt.error {
            body = body.child(div().px(px(10.)).py(px(8.)).text_size(px(11.5)).font_family(t.font_sans.clone()).text_color(t.err).child(e.clone()));
        }
        Some(div().flex().flex_col().gap(px(6.)).child(card_with(title(&bt), header_right, body, cx)))
    }

    /// The inline prompt under the device being paired.
    fn pairing_prompt(&mut self, req: &PairingRequest, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let (text, code) = prompt_text(req);
        let seq = req.seq;
        let needs_input = matches!(req.kind, PairingKind::RequestPin | PairingKind::RequestPasskey);
        let passkey_entry = matches!(req.kind, PairingKind::RequestPasskey);
        if needs_input && self.state.conn.bt_input.is_none() {
            let input = cx.new(|cx| TextInput::new(if passkey_entry { "000000" } else { "PIN" }, cx));
            cx.subscribe_in(&input, window, move |this: &mut Self, input, ev: &TextInputEvent, _, cx| match ev {
                TextInputEvent::Submit => this.answer_entry(seq, passkey_entry, input.read(cx).text().to_string(), cx),
                TextInputEvent::Cancel => {
                    this.ctx.services.bluetooth.handle.reply_pairing(seq, PairingReply::Reject);
                    this.state.conn.bt_input = None;
                    cx.notify();
                }
                _ => {}
            })
            .detach();
            input.focus_handle(cx).focus(window, cx);
            self.state.conn.bt_input = Some(input);
        }
        let mut col = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(10.))
            .pt(px(6.))
            .pb(px(10.))
            .bg(t.surface_2)
            .child(div().font_family(t.font_sans.clone()).text_size(px(12.)).text_color(t.fg).child(text));
        if let Some(code) = code {
            let digits = match &req.kind {
                PairingKind::DisplayPasskey { entered, .. } => *entered as usize,
                _ => 0,
            };
            // Typed digits are dimmed (the space counts as no digit).
            let shown: Vec<gpui::AnyElement> = code
                .chars()
                .scan(0usize, |n, c| {
                    let dim = c != ' ' && *n < digits;
                    if c != ' ' {
                        *n += 1;
                    }
                    Some(div().text_color(if dim { t.fg_muted } else { t.accent }).child(c.to_string()).into_any_element())
                })
                .collect();
            col = col.child(div().flex().font_family(t.font_mono.clone()).text_size(px(20.)).font_weight(gpui::FontWeight::MEDIUM).children(shown));
        }
        if needs_input && let Some(input) = self.state.conn.bt_input.clone() {
            col = col.child(field(&input, cx));
        }
        let buttons = match &req.kind {
            PairingKind::Confirm { .. } => Some(("Reject", "Pair")),
            PairingKind::Authorize | PairingKind::AuthorizeService { .. } => Some(("Deny", "Allow")),
            PairingKind::RequestPin | PairingKind::RequestPasskey => Some(("Cancel", "OK")),
            _ => None,
        };
        if let Some((no, yes)) = buttons {
            col = col.child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(small_button("bt-prompt-yes", yes, true, false, cx).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if needs_input {
                            let text = this.state.conn.bt_input.as_ref().map(|i| i.read(cx).text().to_string()).unwrap_or_default();
                            this.answer_entry(seq, passkey_entry, text, cx);
                        } else {
                            this.ctx.services.bluetooth.handle.reply_pairing(seq, PairingReply::Accept);
                        }
                    })))
                    .child(small_button("bt-prompt-no", no, false, true, cx).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.ctx.services.bluetooth.handle.reply_pairing(seq, PairingReply::Reject);
                        this.state.conn.bt_input = None;
                        cx.notify();
                    }))),
            );
        }
        col
    }

    fn answer_entry(&mut self, seq: u64, passkey: bool, text: String, cx: &mut Context<Self>) {
        let h = &self.ctx.services.bluetooth.handle;
        let reply = if passkey {
            match text.trim().parse::<u32>() {
                Ok(p) if p <= 999_999 => PairingReply::Passkey(p),
                _ => return,
            }
        } else {
            PairingReply::Pin(text.trim().to_string())
        };
        h.reply_pairing(seq, reply);
        self.state.conn.bt_input = None;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_bluetooth::mock::scenario;

    use super::*;

    #[test]
    fn rows_and_actions() {
        let s = scenario("devices").unwrap();
        let by = |n: &str| s.devices.iter().find(|d| d.label() == n).unwrap().clone();
        let hp = by("WH-1000XM5");
        assert_eq!(state_text(&hp), Some(("connected · audio output", Tone::Ok)));
        assert_eq!(row_action(&hp), RowAction::Expand);
        assert_eq!(hp.level(), Some(82));
        assert_eq!(state_text(&by("Keychron K3")), Some(("connected", Tone::Ok)));
        let phone = by("Pixel 8");
        assert_eq!(state_text(&phone), Some(("paired · off", Tone::Muted)));
        assert_eq!(row_action(&phone), RowAction::Expand);
        let mouse = by("MX Anywhere 3");
        assert_eq!(state_text(&mouse), None);
        assert_eq!(row_action(&mouse), RowAction::Pair);
        let mut busy = mouse;
        busy.busy = Some(Busy::Pairing);
        assert_eq!((row_action(&busy), state_text(&busy)), (RowAction::Nothing, Some(("pairing", Tone::Accent))));
    }

    #[test]
    fn connected_first_by_type_then_paired_then_strangers() {
        let s = scenario("batteries").unwrap();
        let names: Vec<&str> = ordered(&s.devices).iter().map(|d| d.label()).collect();
        assert_eq!(names, ["Galaxy Buds2", "WH-1000XM5", "Keychron K3", "MX Master 3S", "DualSense", "Pixel 8"]);
        assert_eq!(state_text(ordered(&s.devices)[0]), Some(("connected", Tone::Ok)), "earbuds: short");
        let mixed = scenario("devices").unwrap();
        let names: Vec<&str> = ordered(&mixed.devices).iter().map(|d| d.label()).collect();
        assert_eq!(names, ["WH-1000XM5", "Keychron K3", "Pixel 8", "MX Anywhere 3"]);
    }

    #[test]
    fn icons_by_kind() {
        let s = scenario("batteries").unwrap();
        let icons: Vec<Icon> = ordered(&s.devices).iter().map(|d| device_icon(d)).collect();
        assert_eq!(icons, [Icon::Earbuds, Icon::Headphones, Icon::Keyboard, Icon::Mouse, Icon::Gamepad, Icon::Phone]);
    }

    #[test]
    fn eta_lines() {
        let s = scenario("batteries").unwrap();
        let now = battery::unix_now();
        let by = |n: &str| s.devices.iter().find(|d| d.label() == n).unwrap();
        let (hp, tone) = eta_line(by("WH-1000XM5"), &s, now);
        assert!(hp.starts_with("≈ ") && hp.ends_with(" left"), "{hp}");
        assert_eq!(tone, Tone::Muted);
        let (mouse, tone) = eta_line(by("MX Master 3S"), &s, now);
        assert!(mouse.ends_with("— charge soon"), "{mouse}");
        assert_eq!(tone, Tone::Warn);
        let (pad, _) = eta_line(by("DualSense"), &s, now);
        assert!(pad.starts_with("charging · full in"), "{pad}");
        let (buds, _) = eta_line(by("Galaxy Buds2"), &s, now);
        assert!(buds.starts_with("buds ≈") && buds.ends_with("· case charging"), "{buds}");
        assert_eq!(eta_line(by("Pixel 8"), &s, now).0, "");
    }

    #[test]
    fn passkey_formatting_and_prompt_wording() {
        assert_eq!(format_passkey(482_913), "482 913");
        assert_eq!(format_passkey(42), "000 042");
        let s = scenario("pairing").unwrap();
        let (q, code) = prompt_text(s.pairing.as_ref().unwrap());
        assert!(q.contains("match") && q.contains("MX Anywhere 3"));
        assert_eq!(code.as_deref(), Some("482 913"));
        let d = scenario("pairing-display").unwrap();
        assert_eq!(prompt_text(d.pairing.as_ref().unwrap()).1.as_deref(), Some("118 204"));
    }

    #[test]
    fn titles() {
        assert_eq!(title(&scenario("devices").unwrap()), "bluetooth · 2 connected");
        assert_eq!(title(&scenario("batteries").unwrap()), "bluetooth · 5 connected");
        assert_eq!(title(&scenario("on").unwrap()), "bluetooth");
        assert_eq!(title(&scenario("off").unwrap()), "bluetooth · 3 devices");
    }
}
