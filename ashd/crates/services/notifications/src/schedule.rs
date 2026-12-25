//! The do-not-disturb schedule: on the chosen weekdays do-not-disturb turns itself on at
//! `start` and off at `end` (local time). A window that crosses midnight belongs to the day
//! it starts on: "Friday 23:00 to 08:00" ends on Saturday morning.
//!
//! The service holds the schedule and follows it (`Core::follow_schedule`, once a minute
//! while it is enabled). Any panel reads and writes it like this:
//!
//! ```ignore
//! let st = services.notifications.state.read(cx);
//! st.schedule;                 // Schedule { enabled, days, start, end }, Copy
//! st.dnd_line();               // "Weeknights from 23:00 to 08:00", "On until 08:00", "Off" …
//! services.notifications.handle.set_schedule(Schedule { enabled: true, ..st.schedule });
//! services.notifications.handle.set_dnd(true);   // by hand: stays until turned off by hand
//! ```
//!
//! The file (`dnd-schedule.json` in the state dir) is read and written by the notification
//! centre's crate, which watches [`crate::NotificationsState::schedule`]; whoever changes the
//! schedule does not have to save it.

use std::time::Duration;

use chrono::{Datelike as _, Local, Timelike as _};

const DAY: u16 = 24 * 60;

/// A time of day in minutes since midnight (0..1440).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Tod(pub u16);

impl Tod {
    pub fn new(hour: u16, minute: u16) -> Self {
        Self((hour * 60 + minute) % DAY)
    }

    /// `23:00`.
    pub fn label(self) -> String {
        format!("{:02}:{:02}", self.0 / 60, self.0 % 60)
    }

    /// `23:05`, `7:30`; also typed without the colon: `2305`, `730`, `23`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let digits = |s: &str| !s.is_empty() && s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit());
        let (h, m) = match text.split_once(':') {
            Some(parts) => parts,
            None if !text.is_ascii() => return None,
            None if text.len() > 2 => text.split_at(text.len() - 2),
            None => (text, "0"),
        };
        if !digits(h) || !digits(m) {
            return None;
        }
        let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60).then(|| Self::new(h, m))
    }

    /// `self` moved by `delta` minutes, wrapping around midnight.
    pub fn shifted(self, delta: i32) -> Self {
        Self((i32::from(self.0) + delta).rem_euclid(i32::from(DAY)) as u16)
    }
}

/// A set of weekdays; index 0 is Monday, 6 is Sunday.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Days(u8);

impl Days {
    pub const NONE: Days = Days(0);
    pub const ALL: Days = Days(0b111_1111);
    /// Monday to Friday.
    pub const WEEKDAYS: Days = Days(0b001_1111);
    /// Saturday and Sunday.
    pub const WEEKEND: Days = Days(0b110_0000);

    /// `Mon` … `Sun`, by index.
    pub const NAMES: [&'static str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

    pub fn has(self, day: usize) -> bool {
        day < 7 && self.0 & (1 << day) != 0
    }

    #[must_use]
    pub fn with(self, day: usize, on: bool) -> Self {
        match day {
            0..7 if on => Self(self.0 | 1 << day),
            0..7 => Self(self.0 & !(1 << day)),
            _ => self,
        }
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn iter(self) -> impl Iterator<Item = usize> {
        (0..7).filter(move |d| self.has(*d))
    }

    /// `Mon, Wed, Fri`; three or more in a row are a range: `Mon–Thu, Sat`.
    pub fn label(self) -> String {
        let mut parts = Vec::new();
        let mut day = 0;
        while day < 7 {
            if !self.has(day) {
                day += 1;
                continue;
            }
            let first = day;
            while self.has(day) {
                day += 1;
            }
            match day - first {
                1 => parts.push(Self::NAMES[first].to_string()),
                2 => parts.extend([Self::NAMES[first].to_string(), Self::NAMES[first + 1].to_string()]),
                _ => parts.push(format!("{}–{}", Self::NAMES[first], Self::NAMES[day - 1])),
            }
        }
        parts.join(", ")
    }
}

impl FromIterator<usize> for Days {
    fn from_iter<I: IntoIterator<Item = usize>>(days: I) -> Self {
        days.into_iter().fold(Self::NONE, |set, d| set.with(d, true))
    }
}

/// A moment of the week, as the schedule sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeekTime {
    /// 0 = Monday.
    pub day: usize,
    pub time: Tod,
}

impl WeekTime {
    pub fn now() -> Self {
        let t = Local::now();
        Self { day: t.weekday().num_days_from_monday() as usize, time: Tod::new(t.hour() as u16, t.minute() as u16) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Schedule {
    /// "Turn on by itself".
    pub enabled: bool,
    /// The days a window starts on. None chosen: it never does.
    pub days: Days,
    pub start: Tod,
    pub end: Tod,
}

impl Default for Schedule {
    /// Off; weeknights from 23:00 to 08:00 once it is turned on.
    fn default() -> Self {
        Self { enabled: false, days: Days::WEEKDAYS, start: Tod::new(23, 0), end: Tod::new(8, 0) }
    }
}

impl Schedule {
    /// The window crosses midnight.
    pub fn overnight(&self) -> bool {
        self.start > self.end
    }

    /// Whether `now` is inside a window. Independent of `enabled`; `start == end` is an empty
    /// window.
    pub fn contains(&self, now: WeekTime) -> bool {
        let t = now.time;
        if self.overnight() {
            let yesterday = (now.day + 6) % 7;
            (t >= self.start && self.days.has(now.day)) || (t < self.end && self.days.has(yesterday))
        } else {
            self.start <= t && t < self.end && self.days.has(now.day)
        }
    }

    /// The schedule asks for do-not-disturb right now.
    pub fn wants_dnd(&self, now: WeekTime) -> bool {
        self.enabled && self.contains(now)
    }

    /// `Weeknights from 23:00 to 08:00`.
    pub fn phrase(&self) -> String {
        if self.days.is_empty() {
            return "No days chosen".into();
        }
        let days = match (self.days, self.overnight()) {
            (Days::ALL, true) => "Every night".to_string(),
            (Days::ALL, false) => "Every day".to_string(),
            (Days::WEEKDAYS, true) => "Weeknights".to_string(),
            (Days::WEEKDAYS, false) => "Weekdays".to_string(),
            (Days::WEEKEND, _) => "Weekends".to_string(),
            (days, _) => days.label(),
        };
        format!("{days} from {} to {}", self.start.label(), self.end.label())
    }
}

/// Time until the next minute boundary (+20 ms): window edges are whole minutes, so the timer
/// wakes exactly there.
pub(crate) fn until_next_minute() -> Duration {
    let now = Local::now();
    let into_minute = u64::from(now.timestamp_subsec_millis()) + u64::from(now.second()) * 1000;
    Duration::from_millis(60_000 - into_minute.min(59_999) + 20)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: usize = 0;
    const FRI: usize = 4;
    const SAT: usize = 5;
    const SUN: usize = 6;

    fn at(day: usize, h: u16, m: u16) -> WeekTime {
        WeekTime { day, time: Tod::new(h, m) }
    }

    fn sched(days: Days, s: (u16, u16), e: (u16, u16)) -> Schedule {
        Schedule { enabled: true, days, start: Tod::new(s.0, s.1), end: Tod::new(e.0, e.1) }
    }

    #[test]
    fn daytime_window() {
        let s = sched(Days::ALL, (9, 0), (17, 30));
        assert!(!s.contains(at(MON, 8, 59)));
        assert!(s.contains(at(MON, 9, 0)));
        assert!(s.contains(at(MON, 17, 29)));
        assert!(!s.contains(at(MON, 17, 30)));
        let s = sched(Days::WEEKDAYS, (9, 0), (17, 30));
        assert!(s.contains(at(FRI, 12, 0)) && !s.contains(at(SAT, 12, 0)));
    }

    #[test]
    fn overnight_window_belongs_to_the_day_it_starts_on() {
        let s = sched(Days::WEEKDAYS, (23, 0), (8, 0));
        assert!(!s.contains(at(FRI, 22, 59)));
        assert!(s.contains(at(FRI, 23, 0)));
        assert!(s.contains(at(SAT, 0, 0)) && s.contains(at(SAT, 7, 59)), "Friday's night ends on Saturday");
        assert!(!s.contains(at(SAT, 8, 0)));
        assert!(!s.contains(at(SAT, 23, 30)) && !s.contains(at(SUN, 3, 0)));
        assert!(!s.contains(at(MON, 3, 0)), "Sunday is off, so Monday's early hours are too");
        assert!(s.contains(at(MON, 23, 0)));
        // Sunday wraps to Monday
        assert!(sched(Days::NONE.with(SUN, true), (23, 0), (8, 0)).contains(at(MON, 1, 0)));
    }

    #[test]
    fn empty_windows_no_days_and_disabled_never_want() {
        assert!(!sched(Days::ALL, (8, 0), (8, 0)).contains(at(MON, 8, 0)));
        assert!(!sched(Days::NONE, (23, 0), (8, 0)).contains(at(MON, 23, 30)));
        let mut s = sched(Days::ALL, (23, 0), (8, 0));
        assert!(s.wants_dnd(at(MON, 1, 0)));
        s.enabled = false;
        assert!(!s.wants_dnd(at(MON, 1, 0)));
    }

    #[test]
    fn times_parse_print_and_shift() {
        assert_eq!(Tod::parse("23:05"), Some(Tod::new(23, 5)));
        assert_eq!(Tod::parse(" 7:30 "), Some(Tod::new(7, 30)));
        assert_eq!(Tod::parse("2305"), Some(Tod::new(23, 5)));
        assert_eq!(Tod::parse("730"), Some(Tod::new(7, 30)));
        assert_eq!(Tod::parse("22"), Some(Tod::new(22, 0)));
        for bad in ["24:00", "25:00", "12:60", "noon", "", ":", "12:", "-1:00", "+1:00", "12345", "1:2:3", "двa"] {
            assert_eq!(Tod::parse(bad), None, "{bad:?}");
        }
        assert_eq!(Tod::new(7, 5).label(), "07:05");
        assert_eq!(Tod::new(23, 45).shifted(30), Tod::new(0, 15));
        assert_eq!(Tod::new(0, 10).shifted(-30), Tod::new(23, 40));
    }

    #[test]
    fn day_sets() {
        let d: Days = [0, 2, 4].into_iter().collect();
        assert!(d.has(0) && !d.has(1) && !d.has(7));
        assert_eq!(d.label(), "Mon, Wed, Fri");
        assert_eq!(d.with(0, false).with(9, true).iter().collect::<Vec<_>>(), [2, 4]);
        assert_eq!([0, 1, 2, 3, 5].into_iter().collect::<Days>().label(), "Mon–Thu, Sat");
        assert_eq!([0, 1].into_iter().collect::<Days>().label(), "Mon, Tue");
        assert_eq!(Days::NONE.label(), "");
    }

    /// The wording of the `Notifications` board, and what it leaves open.
    #[test]
    fn phrases() {
        assert_eq!(Schedule::default().phrase(), "Weeknights from 23:00 to 08:00");
        let p = |days, s, e| sched(days, s, e).phrase();
        assert_eq!(p(Days::ALL, (22, 30), (6, 0)), "Every night from 22:30 to 06:00");
        assert_eq!(p(Days::ALL, (13, 0), (14, 0)), "Every day from 13:00 to 14:00");
        assert_eq!(p(Days::WEEKDAYS, (9, 0), (17, 0)), "Weekdays from 09:00 to 17:00");
        assert_eq!(p(Days::WEEKEND, (23, 0), (8, 0)), "Weekends from 23:00 to 08:00");
        assert_eq!(p([0, 2].into_iter().collect(), (23, 0), (8, 0)), "Mon, Wed from 23:00 to 08:00");
        assert_eq!(p(Days::NONE, (23, 0), (8, 0)), "No days chosen");
    }
}
