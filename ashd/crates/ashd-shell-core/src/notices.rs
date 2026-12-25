//! Shell-originated notifications: service events that deserve a toast, posted through
//! the notifications service's local path (`Handle::post`: same toasts and history as
//! D-Bus notifications, no bus round trip).
//!
//! - network link events (`NetworkState::last_event`, already debounced by the service: a
//!   flap within 5 s is one "reconnected" event): the one-line toast (category `network.*`:
//!   what happened as the summary, one short value as the body, "Connected to Home" / "1 Gb/s",
//!   board Toasts "network"), one toast at a time (tag `network-link`). Connected but no
//!   internet is a sentence, for the ordinary card (`network.error`).
//! - Bluetooth device batteries (board "Bluetooth and device batteries"): one toast at 20 %
//!   (`device.battery.warning`, warn frame), one at 10 % with "Remind at 5%"
//!   (`device.battery.critical`, err frame, stays until read) and the reminder itself;
//!   never while charging, never twice for one discharge (`ashd_svc_bluetooth::battery::Warnings`).
//!   An audio device that disconnects says where the audio went, with "Reconnect". One
//!   toast per device and kind (tags `bt-battery:<addr>`, `bt-audio:<addr>`); the buttons
//!   come back through `NotificationsState::last_action`.

use std::{cell::RefCell, rc::Rc, time::Duration};

use gpui::App;
use ashd_svc_bluetooth::{
    BluetoothState, Device,
    battery::{self, Alert, Transition, Warning, Warnings},
};
use ashd_svc_network::{IfKind, LinkEvent, LinkEventKind, NetworkState};
use ashd_svc_notifications::{Action, LocalNotification, Urgency};

use crate::Services;

/// What a link notice says besides the event itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkFacts {
    pub wifi: bool,
    /// The connection's name: the Wi-Fi network, or the wired profile (NetworkManager only).
    pub name: Option<String>,
    /// One short value: "1 Gb/s", "5 GHz".
    pub value: Option<String>,
    /// A cable went and there is a Wi-Fi card that is switched on: it takes over by itself.
    pub wifi_next: bool,
    /// The cable is in all the same: the connection was ended, by hand or by the network.
    pub cable_in: bool,
}

impl LinkFacts {
    pub fn of(ev: &LinkEvent, s: &NetworkState) -> Self {
        let iface = s.interfaces.iter().find(|i| i.name == ev.ifname);
        let wifi = iface.is_some_and(|i| i.kind == IfKind::Wifi);
        let ap = s.wifi.as_ref().and_then(|w| w.active()).filter(|_| wifi);
        let profile = s.primary.as_ref().filter(|p| p.ifname == ev.ifname).and_then(|p| p.profile.clone());
        Self {
            wifi,
            name: ap.map(|a| a.ssid.clone()).or(profile).filter(|n| !n.is_empty()),
            value: match ap {
                Some(a) => Some(a.band().to_string()),
                None => iface.and_then(|i| i.speed_text()),
            },
            wifi_next: !wifi && s.wifi.as_ref().is_some_and(|w| w.enabled),
            cable_in: !wifi && iface.is_some_and(|i| i.carrier == Some(true)),
        }
    }
}

/// The toast for a link event (board Toasts, "network").
pub fn network_notice(ev: &LinkEvent, facts: &LinkFacts) -> LocalNotification {
    let (link, up, down) = if facts.wifi { ("Wi-Fi", "wifi", "wifi_off") } else { ("Ethernet", "ethernet", "ethernet_off") };
    let named = |verb: &str| match &facts.name {
        Some(n) => format!("{verb} to {n}"),
        None => format!("{link} {}", verb.to_lowercase()),
    };
    let value = facts.value.clone().unwrap_or_default();
    let (summary, body, icon, category) = match ev.kind {
        LinkEventKind::Connected => (named("Connected"), value, up, "network.connected"),
        LinkEventKind::Reconnected => (named("Reconnected"), value, up, "network.connected"),
        LinkEventKind::Limited => ("Connected, no internet".to_string(), ev.detail.clone(), up, "network.error"),
        LinkEventKind::Unplugged if facts.wifi => ("Wi-Fi disconnected".to_string(), String::new(), down, "network.disconnected"),
        LinkEventKind::Unplugged => {
            let next = if facts.wifi_next { "Trying Wi-Fi" } else { "" };
            let what = if facts.cable_in { "Ethernet disconnected" } else { "The cable is out" };
            (what.to_string(), next.to_string(), down, "network.disconnected")
        }
    };
    LocalNotification {
        app_name: NETWORK_APP.into(),
        summary,
        body,
        icon: Some(format!("{}{icon}", ashd_svc_notifications::ASHD_ICON_PREFIX)),
        urgency: Urgency::Normal,
        // "No internet" stays until it is read; the rest go after the default time.
        timeout: (ev.kind == LinkEventKind::Limited).then_some(Duration::ZERO),
        actions: Vec::new(),
        category: Some(category.into()),
        tag: Some("network-link".into()),
    }
}

/// `app_name` of the link notices.
pub const NETWORK_APP: &str = "Network";
/// `app_name` of the Bluetooth notices (the toast header).
pub const BLUETOOTH_APP: &str = "Bluetooth";
/// Toast buttons of the Bluetooth notices.
pub const REMIND_KEY: &str = "remind-5";
pub const RECONNECT_KEY: &str = "reconnect";
pub const DISMISS_KEY: &str = "dismiss";
/// How long after an audio device went the toast reads the new default output (the sound
/// server moves the streams first).
pub const AUDIO_SETTLE: Duration = Duration::from_millis(1500);

fn glyph_icon(d: &Device) -> Option<String> {
    Some(format!("{}{}", ashd_svc_notifications::ASHD_ICON_PREFIX, d.glyph()))
}

fn action(key: &str, label: &str) -> Action {
    Action { key: key.into(), label: label.into() }
}

/// The low-battery toast for `alert` about `d`; `left` is the estimate's "4 h" (if any).
pub fn battery_notice(alert: &Alert, d: &Device, left: Option<&str>) -> LocalNotification {
    let about = left.map(|l| format!("About {l} left. ")).unwrap_or_default();
    let (body, category, actions, timeout) = match alert.warning {
        Warning::Low => (format!("{about}Charge it soon."), "device.battery.warning", Vec::new(), None),
        Warning::Critical => (
            format!("{about}Plug it in to keep using it wirelessly."),
            "device.battery.critical",
            vec![action(REMIND_KEY, "Remind at 5%"), action(DISMISS_KEY, "Dismiss")],
            Some(Duration::ZERO),
        ),
        Warning::Reminder => ("Plug it in now.".to_string(), "device.battery.critical", vec![action(DISMISS_KEY, "Dismiss")], Some(Duration::ZERO)),
    };
    LocalNotification {
        app_name: BLUETOOTH_APP.into(),
        summary: format!("{}, {}%", d.label(), alert.level),
        body,
        icon: glyph_icon(d),
        urgency: Urgency::Normal,
        timeout,
        actions,
        category: Some(category.into()),
        tag: Some(format!("bt-battery:{}", d.address)),
    }
}

/// The toast for an audio device that went; `output` is the sound server's default output
/// now (its description), unless that is still the Bluetooth device.
pub fn audio_gone_notice(d: &Device, output: Option<&str>) -> LocalNotification {
    LocalNotification {
        app_name: BLUETOOTH_APP.into(),
        summary: format!("{} disconnected", d.label()),
        body: match output {
            Some(o) => format!("Audio moved to {o}."),
            None => "Audio output disconnected.".into(),
        },
        icon: glyph_icon(d),
        urgency: Urgency::Normal,
        timeout: None,
        actions: vec![action(RECONNECT_KEY, "Reconnect")],
        category: Some("device.removed".into()),
        tag: Some(format!("bt-audio:{}", d.address)),
    }
}

/// The default sink, unless it is still (a profile of) the Bluetooth device `address`
/// (`bluez_output.C8_7B_23_40_A1_00.1`).
pub fn moved_to<'a>(sink: Option<(&str, &'a str)>, address: &str) -> Option<&'a str> {
    let (name, description) = sink?;
    let key = address.replace(':', "_").to_ascii_lowercase();
    (!name.to_ascii_lowercase().contains(&key)).then_some(description)
}

fn wire_bluetooth(services: &Services, cx: &mut App) {
    let warnings = Rc::new(RefCell::new(Warnings::default()));
    let notifications = services.notifications.handle.clone();
    let audio = services.audio.state.clone();
    let mut prev: Option<Vec<Device>> = None;
    cx.observe(&services.bluetooth.state, {
        let warnings = warnings.clone();
        move |state, cx| {
            let s: BluetoothState = state.read(cx).clone();
            let now = battery::unix_now();
            for alert in warnings.borrow_mut().update(&s.devices) {
                let Some(d) = s.devices.iter().find(|d| d.address == alert.address) else { continue };
                let left = match battery::estimate(s.history_of(&d.address), alert.level, false, now) {
                    battery::Eta::Left(secs) => Some(battery::fmt_left(secs)),
                    _ => None,
                };
                tracing::info!("bluetooth: {} at {} %: {:?} toast", d.label(), alert.level, alert.warning);
                notifications.post(battery_notice(&alert, d, left.as_deref()));
            }
            if let Some(before) = prev.as_deref() {
                for tr in battery::audio_transitions(before, &s.devices) {
                    let Transition::Disconnected(d) = tr else { continue };
                    let (notifications, audio) = (notifications.clone(), audio.clone());
                    cx.spawn(async move |cx| {
                        cx.background_executor().timer(AUDIO_SETTLE).await;
                        let output = cx.update(|cx| {
                            let a = audio.read(cx);
                            moved_to(a.default_sink().map(|s| (s.name.as_str(), s.description.as_str())), &d.address).map(str::to_string)
                        });
                        tracing::info!("bluetooth: {} disconnected, audio on {output:?}", d.label());
                        notifications.post(audio_gone_notice(&d, output.as_deref()));
                    })
                    .detach();
                }
            }
            prev = s.available.then_some(s.devices);
        }
    })
    .detach();
    // the toasts' buttons
    let bluetooth = services.bluetooth.clone();
    let mut handled = 0u64;
    cx.observe(&services.notifications.state, move |state, cx| {
        let Some(a) = state.read(cx).last_action.clone().filter(|a| a.seq > handled) else { return };
        handled = a.seq;
        if a.app_name != BLUETOOTH_APP {
            return;
        }
        let tag = a.tag.as_deref().unwrap_or("");
        match (a.key.as_str(), tag.split_once(':')) {
            (REMIND_KEY, Some(("bt-battery", addr))) => warnings.borrow_mut().remind_at_5(addr),
            (RECONNECT_KEY, Some(("bt-audio", addr))) => {
                if let Some(d) = bluetooth.state.read(cx).devices.iter().find(|d| d.address == addr) {
                    bluetooth.handle.connect(&d.path);
                }
            }
            _ => {}
        }
    })
    .detach();
}

/// Watch the services and post their notices.
pub(crate) fn wire(services: &Services, cx: &mut App) {
    wire_bluetooth(services, cx);
    let notifications = services.notifications.handle.clone();
    let mut handled = 0u64;
    cx.observe(&services.network.state, move |state, cx| {
        let s = state.read(cx);
        let Some(ev) = s.last_event.as_ref().filter(|e| e.seq > handled) else { return };
        handled = ev.seq;
        tracing::info!("network event {:?} on {}: toast", ev.kind, ev.ifname);
        notifications.post(network_notice(ev, &LinkFacts::of(ev, s)));
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use ashd_svc_bluetooth::mock::scenario;

    use super::*;

    #[test]
    fn bluetooth_wording() {
        let s = scenario("batteries").unwrap();
        let mouse = s.devices.iter().find(|d| d.label() == "MX Master 3S").unwrap();
        let alert = Alert { warning: Warning::Critical, address: mouse.address.clone(), path: mouse.path.clone(), level: 9 };
        let n = battery_notice(&alert, mouse, Some("1 day"));
        assert_eq!((n.app_name.as_str(), n.summary.as_str()), ("Bluetooth", "MX Master 3S, 9%"));
        assert_eq!(n.body, "About 1 day left. Plug it in to keep using it wirelessly.");
        assert_eq!(n.actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(), ["Remind at 5%", "Dismiss"]);
        assert_eq!((n.icon.as_deref(), n.category.as_deref(), n.timeout), (Some("ashd:mouse"), Some("device.battery.critical"), Some(Duration::ZERO)));
        let low = battery_notice(&Alert { warning: Warning::Low, level: 18, ..alert.clone() }, mouse, None);
        assert_eq!((low.body.as_str(), low.category.as_deref()), ("Charge it soon.", Some("device.battery.warning")));
        assert!(low.actions.is_empty());
        let hp = s.devices.iter().find(|d| d.label() == "WH-1000XM5").unwrap();
        let gone = audio_gone_notice(hp, Some("Built-in speakers"));
        assert_eq!((gone.summary.as_str(), gone.body.as_str()), ("WH-1000XM5 disconnected", "Audio moved to Built-in speakers."));
        assert_eq!(gone.actions[0].key, RECONNECT_KEY);
        assert_eq!(gone.tag.as_deref(), Some("bt-audio:C8:7B:23:40:A1:00"));
        assert_eq!(audio_gone_notice(hp, None).body, "Audio output disconnected.");
    }

    #[test]
    fn audio_moved_only_when_the_default_is_not_the_device_any_more() {
        let addr = "C8:7B:23:40:A1:00";
        assert_eq!(moved_to(Some(("alsa_output.pci-0000_0b_00.4.analog-stereo", "Built-in speakers")), addr), Some("Built-in speakers"));
        assert_eq!(moved_to(Some(("bluez_output.C8_7B_23_40_A1_00.1", "WH-1000XM5")), addr), None);
        assert_eq!(moved_to(None, addr), None);
    }

    fn ev(kind: LinkEventKind, detail: &str) -> LinkEvent {
        LinkEvent { seq: 1, kind, ifname: "enp5s0".into(), detail: detail.into() }
    }

    #[test]
    fn link_wording() {
        let cable = LinkFacts { name: Some("Home".into()), value: Some("1 Gb/s".into()), ..Default::default() };
        let n = network_notice(&ev(LinkEventKind::Connected, "1 Gb/s · 192.168.1.24"), &cable);
        assert_eq!((n.app_name.as_str(), n.summary.as_str(), n.body.as_str()), ("Network", "Connected to Home", "1 Gb/s"));
        assert_eq!((n.icon.as_deref(), n.timeout), (Some("ashd:ethernet"), None));
        assert_eq!(network_notice(&ev(LinkEventKind::Reconnected, ""), &cable).summary, "Reconnected to Home");
        // without NetworkManager a wired link has no name
        let bare = network_notice(&ev(LinkEventKind::Connected, ""), &LinkFacts::default());
        assert_eq!((bare.summary.as_str(), bare.body.as_str()), ("Ethernet connected", ""));
        let limited = network_notice(&ev(LinkEventKind::Limited, "No address on enp5s0"), &cable);
        assert_eq!((limited.summary.as_str(), limited.category.as_deref()), ("Connected, no internet", Some("network.error")));
        assert_eq!((limited.body.as_str(), limited.timeout), ("No address on enp5s0", Some(Duration::ZERO)), "a sentence that stays");
        let gone = network_notice(&ev(LinkEventKind::Unplugged, ""), &LinkFacts { wifi_next: true, ..cable.clone() });
        assert_eq!((gone.summary.as_str(), gone.body.as_str()), ("The cable is out", "Trying Wi-Fi"));
        assert_eq!(gone.icon.as_deref(), Some("ashd:ethernet_off"));
        let ended = network_notice(&ev(LinkEventKind::Unplugged, ""), &LinkFacts { cable_in: true, ..cable.clone() });
        assert_eq!(ended.summary, "Ethernet disconnected", "\"Disconnect\" with the cable in");
        assert_eq!(network_notice(&ev(LinkEventKind::Unplugged, ""), &cable).body, "", "nothing is tried without a Wi-Fi card");
        let wifi = LinkFacts { wifi: true, name: Some("home".into()), value: Some("5 GHz".into()), wifi_next: false, cable_in: false };
        let n = network_notice(&ev(LinkEventKind::Connected, ""), &wifi);
        assert_eq!((n.summary.as_str(), n.body.as_str(), n.icon.as_deref()), ("Connected to home", "5 GHz", Some("ashd:wifi")));
        assert_eq!(network_notice(&ev(LinkEventKind::Unplugged, ""), &wifi).summary, "Wi-Fi disconnected");
        // every link notice replaces the previous one
        assert!([LinkEventKind::Connected, LinkEventKind::Unplugged].iter().all(|k| network_notice(&ev(*k, ""), &cable).tag.as_deref() == Some("network-link")));
    }
}
