//! Device batteries, pure: the 24 h history, the "≈ N h left" estimate, the low-battery
//! warnings (one toast at 20 %, one at 10 %, an optional reminder at 5 %; never while
//! charging, never twice for the same discharge) and the audio connect / disconnect
//! transitions the shell turns into an OSD and a toast.
//!
//! Times are Unix seconds, so everything here is testable without a clock.

use std::collections::{BTreeMap, HashMap};

use crate::model::Device;

/// How far back the history goes.
pub const HISTORY_SECS: u64 = 24 * 3600;
/// Warn once at or below this level ([`Warning::Low`]).
pub const LOW: u8 = 20;
/// Warn once at or below this level ([`Warning::Critical`], offers the reminder).
pub const CRITICAL: u8 = 10;
/// The "Remind at 5 %" level.
pub const REMIND: u8 = 5;
/// A warning is armed again only once the level is this far above its threshold (a device
/// wobbling between 20 and 21 % is not warned twice).
pub const REARM: u8 = 5;
/// The estimate needs at least this much history in the current run.
pub const MIN_SPAN_SECS: u64 = 15 * 60;

/// One point of the history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatterySample {
    /// Unix seconds.
    pub at: u64,
    pub level: u8,
    pub charging: bool,
}

/// Seconds since the Unix epoch, now.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Add a sample for `address` when the level or the charging state changed (the history is a
/// step function: the last value holds until the next sample) and drop what is older than
/// [`HISTORY_SECS`]. Returns whether the history changed.
pub fn record(history: &mut BTreeMap<String, Vec<BatterySample>>, address: &str, level: u8, charging: bool, now: u64) -> bool {
    let v = history.entry(address.to_string()).or_default();
    let mut changed = false;
    if v.last().is_none_or(|s| s.level != level || s.charging != charging) {
        v.push(BatterySample { at: now, level, charging });
        changed = true;
    }
    let cutoff = now.saturating_sub(HISTORY_SECS);
    // keep the last sample before the cutoff: it is the value at the left edge of the chart
    let old = v.iter().take_while(|s| s.at < cutoff).count();
    if old > 1 {
        v.drain(..old - 1);
        changed = true;
    }
    changed
}

/// The history as a step function sampled into chart points: (fraction of the 24 h window
/// from the left, level 0..=1), from the window's left edge (or the first sample) to `now`.
pub fn chart_points(samples: &[BatterySample], now: u64) -> Vec<(f32, f32)> {
    let start = now.saturating_sub(HISTORY_SECS);
    let x = |at: u64| ((at.max(start) - start) as f32 / HISTORY_SECS as f32).clamp(0.0, 1.0);
    let y = |l: u8| f32::from(l.min(100)) / 100.0;
    let mut out = Vec::new();
    for (i, s) in samples.iter().enumerate() {
        // horizontal run from the previous sample to this one, then the step
        if i > 0 {
            out.push((x(s.at), y(samples[i - 1].level)));
        }
        out.push((x(s.at), y(s.level)));
    }
    if let Some(last) = samples.last() {
        out.push((x(now), y(last.level)));
    }
    out.dedup();
    out
}

/// Time to empty / to full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eta {
    /// Discharging: this many seconds left.
    Left(u64),
    /// Charging: full in this many seconds.
    Full(u64),
    /// Charging, no rate yet.
    Charging,
    /// Charged to 100 % and still on the charger.
    Charged,
    /// Not enough history.
    Unknown,
}

/// Estimate from the current run of the history (the samples since the charging state last
/// changed, or since the level moved the other way): the average rate from the run's
/// first sample to now.
pub fn estimate(samples: &[BatterySample], level: u8, charging: bool, now: u64) -> Eta {
    if charging && level >= 100 {
        return Eta::Charged;
    }
    let mut first: Option<&BatterySample> = None;
    let mut prev_level = level;
    for s in samples.iter().rev() {
        let same_direction = if charging { s.level <= prev_level } else { s.level >= prev_level };
        if s.charging != charging || !same_direction {
            break;
        }
        prev_level = s.level;
        first = Some(s);
    }
    let fallback = if charging { Eta::Charging } else { Eta::Unknown };
    let Some(first) = first else { return fallback };
    let span = now.saturating_sub(first.at);
    let delta = if charging { level.saturating_sub(first.level) } else { first.level.saturating_sub(level) };
    if span < MIN_SPAN_SECS || delta == 0 {
        return fallback;
    }
    let per_sec = f64::from(delta) / span as f64;
    if charging {
        Eta::Full((f64::from(100 - level.min(100)) / per_sec).round() as u64)
    } else {
        Eta::Left((f64::from(level) / per_sec).round() as u64)
    }
}

/// `50 min`, `4 h`, `1 day`, `3 weeks`: how long a battery lasts.
pub fn fmt_left(secs: u64) -> String {
    let mins = (secs as f64 / 60.0).round() as u64;
    let hours = (secs as f64 / 3600.0).round() as u64;
    let days = (secs as f64 / 86_400.0).round() as u64;
    let weeks = (secs as f64 / 604_800.0).round() as u64;
    match secs {
        s if s < 3600 => format!("{} min", mins.max(1)),
        s if s < 36 * 3600 => format!("{hours} h"),
        s if s < 14 * 86_400 => format!("{days} {}", if days == 1 { "day" } else { "days" }),
        _ => format!("{weeks} {}", if weeks == 1 { "week" } else { "weeks" }),
    }
}

/// `50 min`, `1 h 10 min`, `3 h`: how long until full (to 10 minutes above an hour).
pub fn fmt_full(secs: u64) -> String {
    if secs < 3600 {
        return format!("{} min", ((secs as f64 / 60.0).round() as u64).max(1));
    }
    let tens = (secs as f64 / 600.0).round() as u64;
    let (h, m) = (tens / 6, (tens % 6) * 10);
    if m == 0 { format!("{h} h") } else { format!("{h} h {m} min") }
}

/// The line over the sparkline: `≈ 24 h left`, `≈ 1 day left — charge soon`, `charging · full
/// in 1 h 10 min`. Empty while nothing can be said.
pub fn eta_text(eta: Eta, level: u8) -> String {
    let low = level <= LOW;
    match eta {
        Eta::Left(s) if low => format!("≈ {} left — charge soon", fmt_left(s)),
        Eta::Left(s) => format!("≈ {} left", fmt_left(s)),
        Eta::Full(s) => format!("charging · full in {}", fmt_full(s)),
        Eta::Charging => "charging".into(),
        Eta::Charged => "charged".into(),
        Eta::Unknown if low => "charge soon".into(),
        Eta::Unknown => String::new(),
    }
}

// ── warnings ─────────────────────────────────────────────────────────────────────────────

/// A low-battery toast to raise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warning {
    /// ≤ 20 %.
    Low,
    /// ≤ 10 % (the toast offers "Remind at 5 %").
    Critical,
    /// ≤ 5 % after the user asked for the reminder.
    Reminder,
}

/// One warning for one device.
#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    pub warning: Warning,
    pub address: String,
    pub path: String,
    pub level: u8,
}

#[derive(Clone, Copy, Debug, Default)]
struct Track {
    low: bool,
    critical: bool,
    remind: bool,
}

/// The warning state of every device ever seen, by address (it survives disconnects: a
/// device that comes back at the same level is not warned again).
#[derive(Debug, Default)]
pub struct Warnings {
    seen: HashMap<String, Track>,
}

impl Warnings {
    /// The warnings `devices` call for now. Connected devices with a level only; charging
    /// devices never warn; each threshold warns once and is armed again only when the
    /// level climbed [`REARM`] above it. A device first seen at 9 % gets the 10 % toast, not
    /// both.
    pub fn update(&mut self, devices: &[Device]) -> Vec<Alert> {
        let mut out = Vec::new();
        for d in devices.iter().filter(|d| d.connected) {
            let Some(level) = d.level() else { continue };
            let tr = self.seen.entry(d.address.clone()).or_default();
            if level > LOW + REARM {
                tr.low = false;
            }
            if level > CRITICAL + REARM {
                tr.critical = false;
            }
            if d.charging {
                // the user plugged it in: a pending reminder is moot
                tr.remind = false;
                continue;
            }
            let alert = |warning| Alert { warning, address: d.address.clone(), path: d.path.clone(), level };
            if level <= REMIND && tr.remind {
                tr.remind = false;
                out.push(alert(Warning::Reminder));
            } else if level <= CRITICAL && !tr.critical {
                tr.critical = true;
                tr.low = true;
                out.push(alert(Warning::Critical));
            } else if level <= LOW && !tr.low {
                tr.low = true;
                out.push(alert(Warning::Low));
            }
        }
        out
    }

    /// "Remind at 5 %": warn once more when the device reaches [`REMIND`].
    pub fn remind_at_5(&mut self, address: &str) {
        self.seen.entry(address.to_string()).or_default().remind = true;
    }
}

// ── audio connect / disconnect ───────────────────────────────────────────────────────────

/// An audio device came or went.
#[derive(Clone, Debug, PartialEq)]
pub enum Transition {
    Connected(Device),
    /// The device as it was while connected.
    Disconnected(Device),
}

/// Audio devices that connected or disconnected between two snapshots (by address).
pub fn audio_transitions(prev: &[Device], cur: &[Device]) -> Vec<Transition> {
    let was = |addr: &str| prev.iter().find(|d| d.address == addr && d.connected);
    let mut out: Vec<Transition> = cur
        .iter()
        .filter(|d| d.connected && d.is_audio() && was(&d.address).is_none())
        .map(|d| Transition::Connected(d.clone()))
        .collect();
    for p in prev.iter().filter(|d| d.connected && d.is_audio()) {
        if !cur.iter().any(|d| d.address == p.address && d.connected) {
            out.push(Transition::Disconnected(p.clone()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Buds, DeviceKind};

    fn dev(addr: &str, kind: DeviceKind, level: Option<u8>, charging: bool) -> Device {
        Device {
            path: format!("/org/bluez/hci0/dev_{}", addr.replace(':', "_")),
            address: addr.into(),
            name: addr.into(),
            alias: addr.into(),
            kind,
            paired: true,
            connected: true,
            battery: level,
            charging,
            ..Default::default()
        }
    }

    fn at(level: u8, d: &mut Device) -> &Device {
        d.battery = Some(level);
        d
    }

    #[test]
    fn warns_once_at_20_and_once_at_10() {
        let mut w = Warnings::default();
        let mut m = dev("M", DeviceKind::Mouse, Some(40), false);
        assert!(w.update(std::slice::from_ref(at(40, &mut m))).is_empty());
        let a = w.update(std::slice::from_ref(at(20, &mut m)));
        assert_eq!(a.iter().map(|a| a.warning).collect::<Vec<_>>(), [Warning::Low]);
        // the same level, then lower but above 10: nothing more
        assert!(w.update(std::slice::from_ref(at(20, &mut m))).is_empty());
        assert!(w.update(std::slice::from_ref(at(15, &mut m))).is_empty());
        // wobbling back above 20 does not re-arm it
        assert!(w.update(std::slice::from_ref(at(22, &mut m))).is_empty());
        assert!(w.update(std::slice::from_ref(at(19, &mut m))).is_empty());
        let a = w.update(std::slice::from_ref(at(10, &mut m)));
        assert_eq!((a[0].warning, a[0].level), (Warning::Critical, 10));
        assert!(w.update(std::slice::from_ref(at(9, &mut m))).is_empty());
        assert!(w.update(std::slice::from_ref(at(3, &mut m))).is_empty(), "no reminder unless asked");
    }

    #[test]
    fn never_while_charging_and_rearmed_after_a_real_recharge() {
        let mut w = Warnings::default();
        let mut m = dev("M", DeviceKind::Mouse, Some(15), true);
        assert!(w.update(std::slice::from_ref(&m)).is_empty(), "charging never warns");
        m.charging = false;
        assert_eq!(w.update(std::slice::from_ref(&m))[0].warning, Warning::Low, "unplugged low: warn once");
        // charged to 80 and drained again: a new discharge warns again
        m.charging = true;
        assert!(w.update(std::slice::from_ref(at(80, &mut m))).is_empty());
        m.charging = false;
        assert!(w.update(std::slice::from_ref(at(60, &mut m))).is_empty());
        assert_eq!(w.update(std::slice::from_ref(at(20, &mut m)))[0].warning, Warning::Low);
    }

    #[test]
    fn first_seen_below_10_gets_one_toast_and_the_reminder_fires_once() {
        let mut w = Warnings::default();
        let mut m = dev("M", DeviceKind::Mouse, Some(9), false);
        let a = w.update(std::slice::from_ref(&m));
        assert_eq!(a.iter().map(|a| a.warning).collect::<Vec<_>>(), [Warning::Critical]);
        w.remind_at_5("M");
        assert!(w.update(std::slice::from_ref(at(6, &mut m))).is_empty());
        assert_eq!(w.update(std::slice::from_ref(at(5, &mut m)))[0].warning, Warning::Reminder);
        assert!(w.update(std::slice::from_ref(at(4, &mut m))).is_empty(), "once");
    }

    #[test]
    fn disconnected_and_levelless_devices_are_ignored_and_state_survives_a_reconnect() {
        let mut w = Warnings::default();
        let mut m = dev("M", DeviceKind::Mouse, Some(18), false);
        m.connected = false;
        assert!(w.update(std::slice::from_ref(&m)).is_empty());
        m.connected = true;
        assert_eq!(w.update(std::slice::from_ref(&m)).len(), 1);
        m.connected = false;
        let _ = w.update(std::slice::from_ref(&m));
        m.connected = true;
        assert!(w.update(std::slice::from_ref(&m)).is_empty(), "the same level after a reconnect");
        assert!(w.update(&[dev("K", DeviceKind::Keyboard, None, false)]).is_empty());
    }

    #[test]
    fn earbuds_are_judged_by_the_lower_bud() {
        let mut w = Warnings::default();
        let mut b = dev("B", DeviceKind::Headphones, None, false);
        b.buds = Some(Buds { left: Some(60), right: Some(18), case: Some(5), case_charging: false });
        assert_eq!(b.level(), Some(18));
        assert_eq!(w.update(std::slice::from_ref(&b))[0].warning, Warning::Low);
    }

    #[test]
    fn history_records_changes_and_keeps_24_hours() {
        let mut h = BTreeMap::new();
        let t0 = 1_000_000;
        assert!(record(&mut h, "A", 90, false, t0));
        assert!(!record(&mut h, "A", 90, false, t0 + 60), "no change, no sample");
        assert!(record(&mut h, "A", 89, false, t0 + 600));
        assert!(record(&mut h, "A", 89, true, t0 + 700));
        assert_eq!(h["A"].len(), 3);
        // a day later: everything but the last sample before the cutoff goes
        assert!(record(&mut h, "A", 95, true, t0 + HISTORY_SECS + 800));
        let v = &h["A"];
        assert_eq!(v.iter().map(|s| s.level).collect::<Vec<_>>(), [89, 95]);
        assert!(v[0].at < t0 + 800);
    }

    #[test]
    fn chart_points_are_a_step_function_up_to_now() {
        let now = 10 * HISTORY_SECS;
        let s = [BatterySample { at: now - HISTORY_SECS / 2, level: 80, charging: false }, BatterySample { at: now - HISTORY_SECS / 4, level: 60, charging: false }];
        let p = chart_points(&s, now);
        assert_eq!(p, vec![(0.5, 0.8), (0.75, 0.8), (0.75, 0.6), (1.0, 0.6)]);
        assert!(chart_points(&[], now).is_empty());
        // older than the window: clamped to the left edge
        let old = [BatterySample { at: 0, level: 50, charging: false }];
        assert_eq!(chart_points(&old, now), vec![(0.0, 0.5), (1.0, 0.5)]);
    }

    #[test]
    fn estimates_from_the_current_run() {
        let now = 100_000;
        let h = |at: u64, level: u8, charging: bool| BatterySample { at: now - at, level, charging };
        // 100 → 82 over 6 h: 3 %/h, 82 % left = 27.3 h
        let s = [h(8 * 3600, 70, true), h(6 * 3600, 100, false), h(3 * 3600, 90, false), h(60, 82, false)];
        assert_eq!(estimate(&s, 82, false, now), Eta::Left(98_400));
        assert_eq!(eta_text(estimate(&s, 82, false, now), 82), "≈ 27 h left");
        // charging 30 → 60 in 1 h: 40 % to go = 80 min
        let c = [h(2 * 3600, 40, false), h(3600, 30, true), h(60, 60, true)];
        assert_eq!(estimate(&c, 60, true, now), Eta::Full(4800));
        assert_eq!(eta_text(Eta::Full(4800), 60), "charging · full in 1 h 20 min");
        // too little history
        assert_eq!(estimate(&[h(300, 90, false)], 89, false, now), Eta::Unknown);
        assert_eq!(estimate(&[], 50, true, now), Eta::Charging);
        assert_eq!(estimate(&[], 100, true, now), Eta::Charged);
        assert_eq!(eta_text(Eta::Unknown, 50), "");
        assert_eq!(eta_text(Eta::Left(30 * 3600), 9), "≈ 30 h left — charge soon");
    }

    #[test]
    fn durations_read_like_the_board() {
        assert_eq!(fmt_left(50 * 60), "50 min");
        assert_eq!(fmt_left(4 * 3600), "4 h");
        assert_eq!(fmt_left(24 * 3600), "24 h");
        assert_eq!(fmt_left(40 * 3600), "2 days");
        assert_eq!(fmt_left(37 * 3600), "2 days");
        assert_eq!(fmt_left(21 * 86_400), "3 weeks");
        assert_eq!(fmt_full(50 * 60), "50 min");
        assert_eq!(fmt_full(70 * 60), "1 h 10 min");
        assert_eq!(fmt_full(3 * 3600), "3 h");
    }

    #[test]
    fn audio_transitions_by_address() {
        let hp = dev("H", DeviceKind::Headphones, Some(80), false);
        let mouse = dev("M", DeviceKind::Mouse, Some(80), false);
        let off = Device { connected: false, ..hp.clone() };
        assert_eq!(audio_transitions(&[off.clone(), mouse.clone()], &[hp.clone(), mouse.clone()]), vec![Transition::Connected(hp.clone())]);
        let one = std::slice::from_ref(&hp);
        assert_eq!(audio_transitions(one, std::slice::from_ref(&off)), vec![Transition::Disconnected(hp.clone())]);
        assert_eq!(audio_transitions(one, &[]), vec![Transition::Disconnected(hp.clone())], "removed while connected");
        assert!(audio_transitions(one, one).is_empty());
        let mouse_off = Device { connected: false, ..mouse.clone() };
        assert!(audio_transitions(&[mouse], &[mouse_off]).is_empty(), "not an audio device");
    }
}
