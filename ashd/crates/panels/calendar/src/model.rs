//! Calendar arithmetic with no GPUI: the Monday-first grid (only the weeks that hold days of the
//! month), ISO week numbers, keyboard movement, the agenda's window and the place of "now",
//! English names (locale-independent, as in the mockup).

use chrono::{Datelike as _, Duration, NaiveDate, NaiveDateTime};

use crate::ics::Occurrence;

pub const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];

/// Header cells of the grid, Monday first.
pub const WEEKDAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

fn same_month(a: NaiveDate, b: NaiveDate) -> bool {
    (a.year(), a.month()) == (b.year(), b.month())
}

/// The two lines of the header: "13" / "Friday, November 2026" while the month of the picked day
/// is shown, "December" / "2026" for another month.
pub fn header(picked: NaiveDate, shown: NaiveDate) -> (String, String) {
    let month = MONTHS[shown.month0() as usize];
    if same_month(picked, shown) {
        let day = DAYS[picked.weekday().num_days_from_monday() as usize];
        (picked.day().to_string(), format!("{day}, {month} {}", shown.year()))
    } else {
        (month.to_string(), shown.year().to_string())
    }
}

/// Whether the "Today" link is there: another day is picked or another month is shown.
pub fn is_away(picked: NaiveDate, shown: NaiveDate, today: NaiveDate) -> bool {
    picked != today || !same_month(picked, shown)
}

pub fn first_of_month(date: NaiveDate) -> NaiveDate {
    date.with_day(1).expect("day 1 exists")
}

/// The Monday on or before the first of `date`'s month: the top-left cell of the grid.
pub fn grid_start(date: NaiveDate) -> NaiveDate {
    let first = first_of_month(date);
    first - Duration::days(first.weekday().num_days_from_monday() as i64)
}

/// The Mondays of the weeks that hold a day of `date`'s month: 4 to 6.
pub fn weeks(date: NaiveDate) -> Vec<NaiveDate> {
    let last = add_months(first_of_month(date), 1) - Duration::days(1);
    (0..GRID_WEEKS as i64).map(|w| grid_start(date) + Duration::weeks(w)).take_while(|monday| *monday <= last).collect()
}

/// Rows of the Classic grid, whatever the month; also the most a month can need.
pub const GRID_WEEKS: usize = 6;

/// The last day of the grid.
pub fn grid_end(date: NaiveDate) -> NaiveDate {
    grid_start(date) + Duration::days(weeks(date).len() as i64 * 7 - 1)
}

/// ISO week number of a grid row (the week of its Monday).
pub fn iso_week(row_start: NaiveDate) -> u32 {
    row_start.iso_week().week()
}

/// `date` shifted by whole months, the day clamped to the target month's length.
pub fn add_months(date: NaiveDate, months: i32) -> NaiveDate {
    let total = date.year() * 12 + date.month0() as i32 + months;
    let (year, month) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
    let mut day = date.day();
    loop {
        if let Some(d) = NaiveDate::from_ymd_opt(year, month, day) {
            return d;
        }
        day -= 1;
    }
}

/// What a key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// Pick this day (its month is shown).
    Pick(NaiveDate),
    /// Show another month, this many away; the picked day stays.
    Page(i32),
}

/// What a navigation key does (`None`: not a navigation key).
pub fn navigate(picked: NaiveDate, today: NaiveDate, key: &str, shift: bool) -> Option<Move> {
    let step = |days: i64| picked.checked_add_signed(Duration::days(days)).map(Move::Pick);
    let page = if shift { 12 } else { 1 };
    match key {
        "left" => step(-1),
        "right" => step(1),
        "up" => step(-7),
        "down" => step(7),
        "pageup" => Some(Move::Page(-page)),
        "pagedown" => Some(Move::Page(page)),
        "home" => Some(Move::Pick(today)),
        _ => None,
    }
}

/// How many events of the (sorted) day stand above "now": those that have begun.
pub fn before_now(events: &[&Occurrence], now: NaiveDateTime) -> usize {
    events.iter().take_while(|o| o.all_day || o.start <= now).count()
}

/// The rows shown of a long day: `max` of `len`, moved down so that what is coming is not hidden,
/// with the last thing that has begun still on top. Returns the first row's index.
pub fn window_start(len: usize, begun: usize, max: usize) -> usize {
    begun.saturating_sub(1).min(len.saturating_sub(max))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn header_of_the_board() {
        // Calendar.dc.html, views "today" and "other", and its script for another month
        let day = d(2026, 11, 13);
        assert_eq!(header(day, day), ("13".into(), "Friday, November 2026".into()));
        assert_eq!(header(d(2026, 11, 18), day).1, "Wednesday, November 2026");
        assert_eq!(header(day, d(2026, 12, 1)), ("December".into(), "2026".into()));
        assert_eq!(header(day, d(2027, 11, 1)), ("November".into(), "2027".into()));
        assert!(!is_away(day, d(2026, 11, 1), day));
        assert!(is_away(d(2026, 11, 18), day, day) && is_away(day, d(2026, 12, 1), day));
    }

    #[test]
    fn grid_starts_on_monday() {
        // 1 Nov 2026 is a Sunday: the grid starts on Mon 26 Oct (the mockup's week 44).
        assert_eq!(grid_start(d(2026, 11, 13)), d(2026, 10, 26));
        assert_eq!(iso_week(d(2026, 10, 26)), 44);
        assert_eq!(iso_week(d(2026, 11, 2)), 45);
        // A month starting on Monday starts the grid on the 1st.
        assert_eq!(grid_start(d(2026, 6, 20)), d(2026, 6, 1));
        assert_eq!(grid_end(d(2026, 11, 13)), d(2026, 12, 6));
    }

    #[test]
    fn only_weeks_of_the_month_are_shown() {
        // Calendar.dc.html breaks at the first week without a day of the month
        assert_eq!(weeks(d(2026, 11, 13)).len(), 6);
        assert_eq!(weeks(d(2026, 12, 1)).len(), 5);
        assert_eq!(weeks(d(2027, 2, 1)).len(), 4, "a February from Monday to Sunday");
        for month in 1..=12 {
            let any = d(2026, month, 15);
            let last = add_months(first_of_month(any), 1) - Duration::days(1);
            assert!(grid_start(any) <= first_of_month(any) && grid_end(any) >= last, "month {month}");
            assert!(*weeks(any).last().unwrap() <= last, "month {month}");
        }
    }

    #[test]
    fn iso_week_at_year_edges() {
        assert_eq!(iso_week(d(2024, 12, 30)), 1);
        assert_eq!(iso_week(d(2021, 1, 4)), 1);
        assert_eq!(iso_week(d(2020, 12, 28)), 53);
    }

    #[test]
    fn months_clamp_the_day() {
        assert_eq!(add_months(d(2026, 1, 31), 1), d(2026, 2, 28));
        assert_eq!(add_months(d(2024, 1, 31), 1), d(2024, 2, 29));
        assert_eq!(add_months(d(2026, 3, 31), -1), d(2026, 2, 28));
        assert_eq!(add_months(d(2026, 12, 15), 1), d(2027, 1, 15));
        assert_eq!(add_months(d(2026, 1, 15), -1), d(2025, 12, 15));
        assert_eq!(add_months(d(2026, 5, 15), 12), d(2027, 5, 15));
    }

    #[test]
    fn arrows_move_the_picked_day_and_pages_the_month() {
        let today = d(2026, 11, 13);
        let sel = d(2026, 11, 30);
        let key = |k, shift| navigate(sel, today, k, shift);
        assert_eq!(key("right", false), Some(Move::Pick(d(2026, 12, 1))));
        assert_eq!(key("left", false), Some(Move::Pick(d(2026, 11, 29))));
        assert_eq!(key("down", false), Some(Move::Pick(d(2026, 12, 7))));
        assert_eq!(key("up", false), Some(Move::Pick(d(2026, 11, 23))));
        assert_eq!(key("pagedown", false), Some(Move::Page(1)));
        assert_eq!(key("pageup", false), Some(Move::Page(-1)));
        assert_eq!(key("pagedown", true), Some(Move::Page(12)));
        assert_eq!(key("home", false), Some(Move::Pick(today)));
        assert_eq!(key("x", false), None);
    }

    #[test]
    fn now_stands_between_what_has_begun_and_what_comes() {
        let at = |h: u32| d(2026, 11, 13).and_hms_opt(h, 0, 0).unwrap();
        let ev = |h: u32, all_day| Occurrence { summary: "x".into(), location: String::new(), start: at(h), end: at(h + 1), all_day };
        let all = [ev(0, true), ev(10, false), ev(14, false), ev(16, false)];
        let list: Vec<&Occurrence> = all.iter().collect();
        assert_eq!(before_now(&list, at(9)), 1, "an all-day event is above");
        assert_eq!(before_now(&list, at(14)), 3, "a running event has begun");
        assert_eq!(before_now(&list, at(23)), 4);
    }

    #[test]
    fn a_long_day_shows_what_is_coming() {
        assert_eq!(window_start(3, 2, 5), 0);
        assert_eq!(window_start(12, 0, 5), 0);
        assert_eq!(window_start(12, 4, 5), 3, "the last one that began stays");
        assert_eq!(window_start(12, 12, 5), 7, "the window stays full");
    }
}
