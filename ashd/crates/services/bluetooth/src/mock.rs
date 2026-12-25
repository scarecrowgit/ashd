//! `ASHD_BT_MOCK=<scenario>`: canned states for screenshots and UI development. Nothing is
//! read from the machine and no D-Bus is touched; commands change the canned state in the
//! obvious way, so the whole panel (scan, connect, pairing prompt) can be clicked through.

use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};
use smol::future::or;

use crate::model::*;

pub const SCENARIOS: &[&str] = &["off", "on", "devices", "scanning", "pairing", "pairing-display", "error", "unavailable", "batteries", "draining"];

/// `draining`: the mouse starts here and loses 1 % every [`DRAIN_EVERY`].
pub const DRAIN_FROM: u8 = 23;
pub const DRAIN_EVERY: Duration = Duration::from_secs(3);

fn dev(n: u8, name: &str, kind: DeviceKind, icon: &str, paired: bool, connected: bool, rssi: Option<i16>, battery: Option<u8>) -> Device {
    let address = format!("11:22:33:44:55:{n:02X}");
    Device {
        path: format!("/org/bluez/hci0/dev_{}", address.replace(':', "_")),
        address,
        name: name.into(),
        alias: name.into(),
        icon: Some(icon.into()),
        class: None,
        kind,
        paired,
        trusted: paired,
        connected,
        blocked: false,
        rssi,
        battery,
        busy: None,
        charging: false,
        buds: None,
        profile: None,
    }
}

/// The six devices of the "Bluetooth and device batteries" board.
fn board_devices() -> Vec<Device> {
    let at = |d: Device, n: u8| Device { address: format!("C8:7B:23:4{n}:A1:0{n}"), path: format!("/org/bluez/hci0/dev_C8_7B_23_4{n}_A1_0{n}"), ..d };
    let profile = |d: Device, p: &str| Device { profile: Some(p.into()), ..d };
    let mut buds = at(profile(dev(1, "Galaxy Buds2", DeviceKind::Headphones, "audio-headphones", true, true, None, Some(61)), "A2DP · SBC · 41 ms"), 1);
    buds.buds = Some(Buds { left: Some(64), right: Some(61), case: Some(30), case_charging: true });
    let mut pad = at(profile(dev(4, "DualSense", DeviceKind::Gamepad, "input-gaming", true, true, None, Some(46)), "HID"), 4);
    pad.charging = true;
    vec![
        at(profile(dev(0, "WH-1000XM5", DeviceKind::Headphones, "audio-headphones", true, true, None, Some(82)), "A2DP · AAC · 34 ms"), 0),
        buds,
        at(profile(dev(2, "MX Master 3S", DeviceKind::Mouse, "input-mouse", true, true, None, Some(9)), "HID · low energy"), 2),
        at(profile(dev(3, "Keychron K3", DeviceKind::Keyboard, "input-keyboard", true, true, None, Some(58)), "HID · low energy"), 3),
        pad,
        at(dev(5, "Pixel 8", DeviceKind::Phone, "phone", true, false, None, None), 5),
    ]
}

/// A made-up past for the board's devices: a linear run over the last `hours` from `from`
/// to the current level (charging runs rise), one sample per level step.
fn synth_history(devices: &[Device], now: u64) -> std::collections::BTreeMap<String, Vec<BatterySample>> {
    let mut out = std::collections::BTreeMap::new();
    for d in devices.iter().filter(|d| d.connected) {
        let Some(level) = d.level() else { continue };
        let (from, hours) = match d.label() {
            "WH-1000XM5" => (100u8, 20u64),
            "Galaxy Buds2" => (100, 9),
            "MX Master 3S" => (31, 24),
            "Keychron K3" => (61, 24),
            "DualSense" => (12, 2),
            _ => (level, 1),
        };
        let span = hours * 3600;
        let steps = u64::from(from.abs_diff(level)).max(1);
        let mut v = Vec::new();
        for i in 0..=steps {
            let l = if from >= level { from - (i as u8).min(from - level) } else { from + (i as u8).min(level - from) };
            v.push(BatterySample { at: now - span + span * i / steps, level: l, charging: d.charging });
        }
        v.dedup_by_key(|s| s.level);
        out.insert(d.address.clone(), v);
    }
    out
}

fn adapter(powered: bool, discovering: bool) -> Adapter {
    Adapter {
        path: "/org/bluez/hci0".into(),
        address: "AA:BB:CC:00:00:01".into(),
        alias: "ashd-box".into(),
        powered,
        discovering,
        discoverable: false,
        pairable: true,
    }
}

fn devices() -> Vec<Device> {
    vec![
        dev(1, "WH-1000XM5", DeviceKind::Headphones, "audio-headphones", true, true, None, Some(82)),
        dev(2, "Keychron K3", DeviceKind::Keyboard, "input-keyboard", true, true, None, Some(64)),
        dev(3, "Pixel 8", DeviceKind::Phone, "phone", true, false, None, None),
        dev(4, "MX Anywhere 3", DeviceKind::Mouse, "input-mouse", false, false, Some(-58), None),
    ]
}

pub fn scenario(name: &str) -> Option<BluetoothState> {
    let mut s = BluetoothState { available: true, adapter: Some(adapter(true, false)), ..Default::default() };
    match name {
        "off" => {
            s.adapter = Some(adapter(false, false));
            s.devices = devices().into_iter().filter(|d| d.paired).map(|d| Device { connected: false, battery: None, ..d }).collect();
        }
        "on" => {}
        "devices" => s.devices = devices(),
        "scanning" => {
            s.adapter = Some(adapter(true, true));
            s.devices = devices();
            s.devices.push(dev(5, "JBL Flip 6", DeviceKind::Speaker, "audio-card", false, false, Some(-71), None));
            s.scan_deadline = Some(Instant::now() + Duration::from_secs(SCAN_SECS));
        }
        "pairing" | "pairing-display" => {
            s.adapter = Some(adapter(true, true));
            s.devices = devices();
            let target = s.devices.iter_mut().find(|d| !d.paired).expect("an unpaired device");
            target.busy = Some(Busy::Pairing);
            let kind = if name == "pairing" { PairingKind::Confirm { passkey: 482_913 } } else { PairingKind::DisplayPasskey { passkey: 118_204, entered: 3 } };
            s.pairing = Some(PairingRequest { seq: 1, path: target.path.clone(), address: target.address.clone(), name: target.alias.clone(), kind });
        }
        "error" => {
            s.devices = devices();
            s.error = Some("connect: Page Timeout".into());
        }
        "unavailable" => s = BluetoothState::default(),
        "batteries" | "draining" => {
            s.devices = board_devices();
            if name == "draining"
                && let Some(m) = s.devices.iter_mut().find(|d| d.kind == DeviceKind::Mouse)
            {
                m.battery = Some(DRAIN_FROM);
            }
            s.history = synth_history(&s.devices, crate::battery::unix_now());
            // "Show in status bar" is on for the headphones and the mouse on the board
            s.pinned = s.devices.iter().filter(|d| matches!(d.label(), "WH-1000XM5" | "MX Master 3S")).map(|d| d.address.clone()).collect();
        }
        _ => return None,
    }
    Some(s)
}

pub(crate) async fn run(name: &str, commands: Receiver<Command>, state: Sender<BluetoothState>) {
    let Some(mut s) = scenario(name) else {
        tracing::warn!("ASHD_BT_MOCK: unknown scenario {name:?}; known: {SCENARIOS:?}");
        let _ = state.force_send(BluetoothState::default());
        while commands.recv().await.is_ok() {}
        return;
    };
    let mut ops: Vec<(Instant, String, Busy)> = Vec::new();
    let mut drain = (name == "draining").then(|| Instant::now() + DRAIN_EVERY);
    let _ = state.force_send(s.clone());
    loop {
        let wake = ops.iter().map(|(t, _, _)| *t).chain(s.scan_deadline).chain(drain).min().unwrap_or_else(|| Instant::now() + Duration::from_secs(3600));
        let ev = or(async { Some(commands.recv().await) }, async {
            smol::Timer::at(wake).await;
            None
        })
        .await;
        match ev {
            Some(Err(_)) => return,
            Some(Ok(cmd)) => {
                tracing::info!(target: "ashd_svc_bluetooth::mock", "{cmd:?}");
                apply(&mut s, cmd, &mut ops);
            }
            None => {}
        }
        let now = Instant::now();
        if drain.is_some_and(|t| now >= t) {
            drain = Some(now + DRAIN_EVERY);
            if let Some(m) = s.devices.iter_mut().find(|d| d.kind == DeviceKind::Mouse && d.connected)
                && let Some(b) = m.battery.as_mut()
            {
                *b = b.saturating_sub(1).max(3);
            }
        }
        if s.scan_deadline.is_some_and(|t| now >= t) {
            s.scan_deadline = None;
            if let Some(a) = s.adapter.as_mut() {
                a.discovering = false;
            }
        }
        let (due, rest): (Vec<_>, Vec<_>) = ops.drain(..).partition(|(t, _, _)| now >= *t);
        ops = rest;
        for (_, path, busy) in due {
            if let Some(d) = s.devices.iter_mut().find(|d| d.path == path) {
                d.busy = None;
                match busy {
                    Busy::Connecting => d.connected = true,
                    Busy::Disconnecting => {
                        d.connected = false;
                        d.charging = false;
                    }
                    Busy::Pairing => {}
                }
            }
        }
        let _ = state.force_send(s.clone());
    }
}

fn apply(s: &mut BluetoothState, cmd: Command, ops: &mut Vec<(Instant, String, Busy)>) {
    let later = |ms: u64| Instant::now() + Duration::from_millis(ms);
    match cmd {
        Command::SetPowered(on) => {
            if let Some(a) = s.adapter.as_mut() {
                a.powered = on;
                if !on {
                    a.discovering = false;
                    s.scan_deadline = None;
                    for d in &mut s.devices {
                        d.connected = false;
                        d.battery = None;
                    }
                }
            }
        }
        Command::StartDiscovery => {
            if let Some(a) = s.adapter.as_mut() {
                a.discovering = true;
                s.scan_deadline = Some(Instant::now() + Duration::from_secs(SCAN_SECS));
            }
        }
        Command::StopDiscovery => {
            if let Some(a) = s.adapter.as_mut() {
                a.discovering = false;
            }
            s.scan_deadline = None;
        }
        Command::Connect { path } => {
            if let Some(d) = s.devices.iter_mut().find(|d| d.path == path) {
                d.busy = Some(Busy::Connecting);
                ops.push((later(1200), path, Busy::Connecting));
            }
        }
        Command::Disconnect { path } => {
            if let Some(d) = s.devices.iter_mut().find(|d| d.path == path) {
                d.busy = Some(Busy::Disconnecting);
                ops.push((later(500), path, Busy::Disconnecting));
            }
        }
        Command::Pair { path } => {
            if let Some(d) = s.devices.iter_mut().find(|d| d.path == path) {
                d.busy = Some(Busy::Pairing);
                s.pairing = Some(PairingRequest {
                    seq: 1,
                    path: path.clone(),
                    address: d.address.clone(),
                    name: d.alias.clone(),
                    kind: PairingKind::Confirm { passkey: 482_913 },
                });
            }
        }
        Command::PairingReply { reply, .. } => {
            if let Some(req) = s.pairing.take()
                && let Some(d) = s.devices.iter_mut().find(|d| d.path == req.path)
            {
                d.busy = None;
                if reply == PairingReply::Accept {
                    d.paired = true;
                    d.trusted = true;
                    d.busy = Some(Busy::Connecting);
                    ops.push((later(1000), req.path, Busy::Connecting));
                }
            }
        }
        Command::SetTrusted { path, trusted } => {
            if let Some(d) = s.devices.iter_mut().find(|d| d.path == path) {
                d.trusted = trusted;
            }
        }
        Command::Remove { path } => s.devices.retain(|d| d.path != path),
        Command::SetPinned { address, pinned } => {
            s.pinned.retain(|a| *a != address);
            s.hidden.retain(|a| *a != address);
            if pinned { s.pinned.push(address) } else { s.hidden.push(address) }
        }
        Command::Refresh => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenarios_exist() {
        for n in SCENARIOS {
            assert!(scenario(n).is_some(), "{n}");
        }
        assert!(scenario("nope").is_none());
        assert_eq!(scenario("off").unwrap().tile_subtitle(), "off");
        assert_eq!(scenario("on").unwrap().tile_subtitle(), "on");
        assert_eq!(scenario("devices").unwrap().tile_subtitle(), "2 devices");
        assert!(!scenario("unavailable").unwrap().available);
        assert!(scenario("pairing").unwrap().pairing.is_some());
        let b = scenario("batteries").unwrap();
        assert_eq!(b.tile_subtitle(), "5 devices");
        let buds = b.devices.iter().find(|d| d.buds.is_some()).unwrap();
        assert_eq!(buds.level(), Some(61));
        assert!(b.devices.iter().any(|d| d.charging));
        assert_eq!(b.pinned.len(), 2);
        assert_eq!(b.active_audio().map(|d| d.label()), Some("WH-1000XM5"));
        // every connected device with a level has a past, ending at its level
        for d in b.devices.iter().filter(|d| d.connected) {
            let h = b.history_of(&d.address);
            assert!(h.len() >= 2, "{}", d.label());
            assert_eq!(h.last().map(|s| s.level), d.level(), "{}", d.label());
        }
        let dr = scenario("draining").unwrap();
        assert_eq!(dr.devices.iter().find(|d| d.kind == DeviceKind::Mouse).and_then(|d| d.battery), Some(DRAIN_FROM));
    }

    #[test]
    fn pairing_flow() {
        let mut s = scenario("devices").unwrap();
        let mut ops = Vec::new();
        let path = s.devices.iter().find(|d| !d.paired).unwrap().path.clone();
        apply(&mut s, Command::Pair { path: path.clone() }, &mut ops);
        let seq = s.pairing.as_ref().unwrap().seq;
        apply(&mut s, Command::PairingReply { seq, reply: PairingReply::Accept }, &mut ops);
        assert!(s.pairing.is_none());
        assert!(s.device(&path).unwrap().paired);
        assert_eq!(ops.len(), 1);
    }
}
