//! How long ago a window had the focus. `Window::focus_timestamp` is on the monotonic clock, which
//! does not count the time the machine slept: after a night asleep "5 h" may read "20 min".

use std::time::Duration;

use ashd_niri::niri_ipc::{Timestamp, Window};

/// The compositor's clock (CLOCK_MONOTONIC) now.
pub fn monotonic_now() -> Duration {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    Duration::new(t.tv_sec.max(0) as u64, t.tv_nsec.clamp(0, 999_999_999) as u32)
}

/// Time since `stamp`.
pub fn since(stamp: &Timestamp) -> Duration {
    monotonic_now().saturating_sub(Duration::new(stamp.secs, stamp.nanos))
}

/// Time since the window had the focus; `None` if it never had.
pub fn unfocused_for(w: &Window) -> Option<Duration> {
    if w.is_focused { Some(Duration::ZERO) } else { w.focus_timestamp.as_ref().map(since) }
}

/// "now", "2 min", "5 h", "3 d": the ages of the boards.
pub fn short(d: Duration) -> String {
    match d.as_secs() {
        0..60 => "now".into(),
        s @ 60..3600 => format!("{} min", s / 60),
        s @ 3600..86400 => format!("{} h", s / 3600),
        s => format!("{} d", s / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_read_like_the_boards() {
        let at = |s| short(Duration::from_secs(s));
        assert_eq!([at(0), at(59), at(60), at(1900), at(7300), at(86400 * 3 + 5)], ["now", "now", "1 min", "31 min", "2 h", "3 d"]);
    }

    #[test]
    fn the_clock_runs_forward() {
        let a = monotonic_now();
        let stamp = Timestamp { secs: a.as_secs().saturating_sub(120), nanos: 0 };
        assert!(monotonic_now() >= a && a > Duration::ZERO);
        assert!(since(&stamp) >= Duration::from_secs(120) || a.as_secs() < 120);
    }
}
