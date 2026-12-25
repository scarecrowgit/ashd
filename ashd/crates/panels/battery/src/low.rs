//! The notices of a battery that runs low (board Polkit, view "battery-low"): one at 10 % with
//! "Turn on Saver", one at 3 % for whoever closed the countdown card and is still on battery.
//! Each once per discharge. They say only what the shell knows: how much is left, for how long at
//! the draw of this moment, and what one can do.

use std::time::Duration;

use ashd_svc_notifications::{ASHD_ICON_PREFIX, Action, LocalNotification, Urgency};
use ashd_svc_powerprofiles::{PowerProfilesState, Profile};
use ashd_svc_sysinfo::{BatteryInfo, BatteryStatus};

use crate::CRITICAL_PERCENT;

/// The first notice.
pub const LOW_PERCENT: u8 = 10;
/// The last one.
pub const LAST_PERCENT: u8 = 3;
/// `app_name` and tag of the notices, key of the button.
pub const APP: &str = "Battery";
pub const TAG: &str = "battery-low";
pub const SAVER_KEY: &str = "power-saver";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Low,
    Last,
}

/// Which notices this discharge has had (no GPUI; unit-tested).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Notices {
    low: bool,
    last: bool,
}

impl Notices {
    /// A new battery sample; `card` says that the countdown card is up, which says more than a
    /// notice would. Returns the notice to post.
    pub fn update(&mut self, battery: Option<&BatteryInfo>, card: bool) -> Option<Level> {
        let b = battery?;
        match b.status {
            BatteryStatus::Charging | BatteryStatus::Full => {
                *self = Self::default();
                return None;
            }
            BatteryStatus::Discharging => {}
            // A sample that says nothing changes nothing.
            _ => return None,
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

    #[test]
    fn one_notice_at_ten_and_one_at_three_per_discharge() {
        let mut n = Notices::default();
        let mut at = |p, card| n.update(Some(&bat(p, BatteryStatus::Discharging)), card);
        assert_eq!(at(11, false), None);
        assert_eq!(at(10, false), Some(Level::Low));
        assert_eq!(at(9, false), None, "no second one");
        assert_eq!(at(5, true), None, "the card is up");
        assert_eq!(at(3, true), None);
        assert_eq!(at(3, false), Some(Level::Last), "the card was closed");
        assert_eq!(at(2, false), None);
        n.update(Some(&bat(2, BatteryStatus::Unknown)), false);
        assert_eq!(n.update(Some(&bat(2, BatteryStatus::Discharging)), false), None, "an unknown sample re-arms nothing");
        n.update(Some(&bat(12, BatteryStatus::Charging)), false);
        assert_eq!(n.update(Some(&bat(9, BatteryStatus::Discharging)), false), Some(Level::Low), "armed again by the charger");
        assert_eq!(n.update(None, false), None);
    }

    #[test]
    fn found_nearly_empty_the_card_speaks_first() {
        let mut n = Notices::default();
        assert_eq!(n.update(Some(&bat(4, BatteryStatus::Discharging)), true), None);
        assert_eq!(n.update(Some(&bat(4, BatteryStatus::Discharging)), false), None);
        assert_eq!(n.update(Some(&bat(3, BatteryStatus::Discharging)), false), Some(Level::Last));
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
