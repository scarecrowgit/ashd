//! The notices of a battery that runs low (board Polkit, view "battery-low"): one at 10 % with
//! "Turn on Saver", one at 3 % for whoever closed the countdown card and is still on battery.
//! Each once per discharge; gone again when the charger is connected or the level is back above
//! what the notice is about ([`Notices::update`]). They say only what the shell knows: how much is left, for how long at
//! the draw of this moment, and what one can do.

use std::time::Duration;

use ashd_svc_notifications::{ASHD_ICON_PREFIX, Action, LocalNotification, Notification, Urgency};
use ashd_svc_powerprofiles::{PowerProfilesState, Profile};
use ashd_svc_sysinfo::{BatteryInfo, BatteryStatus};

use crate::CRITICAL_PERCENT;

/// The first notice.
pub const LOW_PERCENT: u8 = 10;
/// The last one.
pub const LAST_PERCENT: u8 = 3;
/// How far above its level a notice may come again without a charger: a reading that wavers by
/// one must not post it over and over.
const REARM: u8 = 2;
/// `app_name` and tag of the notices, key of the button.
pub const APP: &str = "Battery";
pub const TAG: &str = "battery-low";
pub const SAVER_KEY: &str = "power-saver";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Low,
    Last,
}

/// What a battery sample asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// The notice on screen or in the centre is not true any more: take it away.
    pub withdraw: bool,
    pub post: Option<Level>,
}

/// Which notices this discharge has had (no GPUI; unit-tested).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Notices {
    low: bool,
    last: bool,
}

impl Notices {
    /// A new battery sample; `card` says that the countdown card is up, which says more than a
    /// notice would.
    pub fn update(&mut self, battery: Option<&BatteryInfo>, card: bool) -> Change {
        let Some(b) = battery else { return Change::default() };
        if b.plugged() || b.status == BatteryStatus::Full || b.charging() {
            *self = Self::default();
            return Change { withdraw: true, post: None };
        }
        // Only the last notice is left once it is posted (it replaces the first).
        let withdraw = b.percent > LOW_PERCENT || (self.last && b.percent > LAST_PERCENT);
        self.low &= b.percent < LOW_PERCENT + REARM;
        self.last &= b.percent < LAST_PERCENT + REARM;
        Change { withdraw, post: self.due(b, card) }
    }

    fn due(&mut self, b: &BatteryInfo, card: bool) -> Option<Level> {
        // A sample that does not know what the battery does is no reason to say something.
        if b.status != BatteryStatus::Discharging {
            return None;
        }
        if b.percent <= LAST_PERCENT && !card && !self.last {
            *self = Self { low: true, last: true };
            return Some(Level::Last);
        }
        if b.percent <= LOW_PERCENT && !self.low {
            self.low = true;
            // Found at 5 % or less already (just started, just woken): that is the card's.
            return (b.percent > CRITICAL_PERCENT).then_some(Level::Low);
        }
        None
    }
}

/// The ids of the battery notices among `all`.
pub fn posted(all: &[Notification]) -> Vec<u32> {
    all.iter().filter(|n| n.app_name == APP && n.sync_tag.as_deref() == Some(TAG)).map(|n| n.id).collect()
}

/// `42 min`, `1 h`, `1 h 5 min`.
fn length(d: Duration) -> String {
    let mins = (d.as_secs() + 30) / 60;
    match (mins / 60, mins % 60) {
        (0, m) => format!("{} min", m.max(1)),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Power saver can be switched on, and is not on.
pub fn can_save(p: &PowerProfilesState) -> bool {
    p.available && p.profiles.contains(&Profile::PowerSaver) && p.active != Some(Profile::PowerSaver)
}

pub fn notice(level: Level, b: &BatteryInfo, saver: bool) -> LocalNotification {
    let left = b.draw_w().and_then(|w| b.time_left(w)).map(|d| format!(", about {}", length(d))).unwrap_or_default();
    LocalNotification {
        app_name: APP.into(),
        summary: format!("{}% left{left}", b.percent),
        body: match level {
            Level::Low => "Plug in a charger soon.",
            Level::Last => "Plug in a charger now.",
        }
        .into(),
        icon: Some(format!("{ASHD_ICON_PREFIX}battery_0")),
        // "It needs you now": the white card.
        urgency: Urgency::Critical,
        timeout: None,
        actions: if saver { vec![Action { key: SAVER_KEY.into(), label: "Turn on Saver".into() }] } else { Vec::new() },
        category: Some("device.battery.critical".into()),
        tag: Some(TAG.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bat(percent: u8, status: BatteryStatus) -> BatteryInfo {
        BatteryInfo { percent, status, ..Default::default() }
    }

    fn post(n: &mut Notices, percent: u8, card: bool) -> Option<Level> {
        n.update(Some(&bat(percent, BatteryStatus::Discharging)), card).post
    }

    #[test]
    fn one_notice_at_ten_and_one_at_three_per_discharge() {
        let mut n = Notices::default();
        assert_eq!(post(&mut n, 11, false), None);
        assert_eq!(post(&mut n, 10, false), Some(Level::Low));
        assert_eq!(post(&mut n, 9, false), None, "no second one");
        assert_eq!(post(&mut n, 5, true), None, "the card is up");
        assert_eq!(post(&mut n, 3, true), None);
        assert_eq!(post(&mut n, 3, false), Some(Level::Last), "the card was closed");
        assert_eq!(post(&mut n, 2, false), None);
        n.update(Some(&bat(2, BatteryStatus::Unknown)), false);
        assert_eq!(post(&mut n, 2, false), None, "an unknown sample re-arms nothing");
        assert_eq!(n.update(None, false), Change::default());
    }

    #[test]
    fn the_charger_withdraws_a_notice_and_the_next_discharge_has_its_own() {
        let mut n = Notices::default();
        for (percent, level) in [(10, Level::Low), (3, Level::Last)] {
            assert_eq!(post(&mut n, percent, false), Some(level));
            let charging = bat(percent, BatteryStatus::Charging);
            assert_eq!(n.update(Some(&charging), false), Change { withdraw: true, post: None }, "still {percent} %");
            assert_eq!(post(&mut n, percent, false), Some(level), "again");
            // on the charger, though the firmware has not said "Charging" yet
            let plugged = BatteryInfo { ac_online: Some(true), ..bat(percent, BatteryStatus::Discharging) };
            assert_eq!(n.update(Some(&plugged), false), Change { withdraw: true, post: None });
        }
    }

    #[test]
    fn a_level_back_above_withdraws_a_notice() {
        let at = |n: &mut Notices, p| n.update(Some(&bat(p, BatteryStatus::Discharging)), false);
        let mut n = Notices::default();
        assert_eq!(at(&mut n, 10), Change { withdraw: false, post: Some(Level::Low) });
        assert_eq!(at(&mut n, 9), Change::default(), "it stays while it is true");
        assert_eq!(at(&mut n, 74), Change { withdraw: true, post: None });
        assert_eq!(at(&mut n, 10), Change { withdraw: false, post: Some(Level::Low) }, "down again: it comes back");
        assert_eq!(at(&mut n, 3).post, Some(Level::Last));
        assert_eq!(at(&mut n, 6), Change { withdraw: true, post: None });
        assert_eq!(at(&mut n, 3), Change { withdraw: false, post: Some(Level::Last) });
        // a reading that wavers by one takes it away, and does not post it again
        let mut n = Notices::default();
        at(&mut n, 10);
        assert_eq!(at(&mut n, 11), Change { withdraw: true, post: None });
        assert_eq!(at(&mut n, 10), Change::default());
    }

    #[test]
    fn only_the_battery_notices_are_taken_away() {
        let of = |id, app: &str, tag: Option<&str>| Notification {
            id,
            seq: id.into(),
            app_name: app.into(),
            summary: String::new(),
            body: String::new(),
            actions: Vec::new(),
            urgency: Urgency::Normal,
            image: None,
            category: None,
            desktop_entry: None,
            expire_timeout_ms: None,
            resident: false,
            transient: false,
            progress: None,
            reply_placeholder: None,
            expired: true,
            sync_tag: tag.map(Into::into),
            received: Default::default(),
        };
        assert_eq!(posted(&[of(1, APP, Some(TAG)), of(2, APP, None), of(3, "Bluetooth", Some("bt-battery:x"))]), [1]);
    }

    #[test]
    fn found_nearly_empty_the_card_speaks_first() {
        let mut n = Notices::default();
        assert_eq!(post(&mut n, 4, true), None);
        assert_eq!(post(&mut n, 4, false), None);
        assert_eq!(post(&mut n, 3, false), Some(Level::Last));
    }

    #[test]
    fn wording() {
        // Polkit.dc.html "battery-low": "10% left, about 42 min", "Turn on Saver"
        let b = BatteryInfo { energy_wh: Some(4.7), power_w: Some(6.7), ..bat(10, BatteryStatus::Discharging) };
        let n = notice(Level::Low, &b, true);
        assert_eq!((n.app_name.as_str(), n.summary.as_str(), n.body.as_str()), ("Battery", "10% left, about 42 min", "Plug in a charger soon."));
        assert_eq!((n.urgency, n.actions[0].label.as_str()), (Urgency::Critical, "Turn on Saver"));
        let bare = notice(Level::Last, &bat(3, BatteryStatus::Discharging), false);
        assert_eq!((bare.summary.as_str(), bare.actions.len()), ("3% left", 0), "no figures, no estimate");
        assert_eq!(length(Duration::from_secs(3600)), "1 h");
        assert_eq!(length(Duration::from_secs(3900)), "1 h 5 min");
        assert_eq!(length(Duration::from_secs(5)), "1 min");
    }

    #[test]
    fn saver_is_offered_when_it_can_be_switched_on() {
        let p = |available, active| PowerProfilesState {
            available,
            active: Some(active),
            profiles: vec![Profile::PowerSaver, Profile::Balanced],
            ..Default::default()
        };
        assert!(can_save(&p(true, Profile::Balanced)));
        assert!(!can_save(&p(true, Profile::PowerSaver)) && !can_save(&p(false, Profile::Balanced)));
        assert!(!can_save(&PowerProfilesState { profiles: vec![Profile::Balanced], ..p(true, Profile::Balanced) }));
    }
}
