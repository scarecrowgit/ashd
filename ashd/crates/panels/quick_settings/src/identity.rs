//! Who is logged in where, and for how long (the head of the session menu), and how quick
//! settings and the session menu write a length of time.

use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub user: String,
    pub host: String,
}

impl Identity {
    /// Environment + `uname(2)`: cheap and non-blocking (no file access).
    pub fn current() -> Self {
        let user = ["USER", "LOGNAME"]
            .iter()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
            .unwrap_or_else(|| "user".into());
        let host = rustix::system::uname().nodename().to_string_lossy().into_owned();
        Self { user, host: if host.is_empty() { "localhost".into() } else { host } }
    }

    /// `forge, up 4 d 6 h`.
    pub fn place(&self, up: Option<Duration>) -> String {
        match up {
            Some(up) => format!("{}, up {}", self.host, duration(up)),
            None => self.host.clone(),
        }
    }
}

/// `4 d 6 h`, `5 h 40 min`, `12 min`: the two largest units, the smaller one left out when it is
/// zero.
pub fn duration(d: Duration) -> String {
    let mins = d.as_secs() / 60;
    let (days, h, m) = (mins / 1440, mins / 60 % 24, mins % 60);
    let two = |a: u64, ua: &str, b: u64, ub: &str| if b > 0 { format!("{a} {ua} {b} {ub}") } else { format!("{a} {ua}") };
    if days > 0 {
        two(days, "d", h, "h")
    } else if h > 0 {
        two(h, "h", m, "min")
    } else {
        format!("{m} min")
    }
}

/// Seconds since boot from `/proc/uptime` (blocking read — call it off the main thread).
pub fn read_proc_uptime() -> Option<Duration> {
    let text = std::fs::read_to_string("/proc/uptime").ok()?;
    text.split_whitespace().next()?.parse::<f64>().ok().map(Duration::from_secs_f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_of_time_as_on_the_boards() {
        let d = |s: u64| duration(Duration::from_secs(s));
        assert_eq!(d(4 * 86_400 + 6 * 3_600 + 59 * 60), "4 d 6 h", "Session, SettingsPages");
        assert_eq!(d(5 * 3_600 + 40 * 60), "5 h 40 min", "SettingsPages: laptop battery");
        assert_eq!(d(3 * 3_600), "3 h");
        assert_eq!(d(12 * 60 + 40), "12 min");
        assert_eq!(d(0), "0 min");
    }

    #[test]
    fn the_head_of_the_session_menu() {
        let id = Identity { user: "vxwwx".into(), host: "forge".into() };
        assert_eq!(id.place(Some(Duration::from_secs(4 * 86_400 + 6 * 3_600))), "forge, up 4 d 6 h");
        assert_eq!(id.place(None), "forge");
    }
}
