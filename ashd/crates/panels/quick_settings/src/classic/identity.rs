//! The old strings about who is logged in where, and for how long: the footer of quick settings and
//! the head of the session menu.

use std::time::Duration;

use crate::identity::Identity;

/// `user@host`.
pub fn label(id: &Identity) -> String {
    format!("{}@{}", id.user, id.host)
}

/// The avatar letter.
pub(crate) fn initial(id: &Identity) -> String {
    id.user.chars().next().map(|c| c.to_lowercase().collect()).unwrap_or_else(|| "u".into())
}

/// `up 4d 02h` / `up 3h 05m` / `up 12m`.
pub fn uptime(up: Duration) -> String {
    let s = up.as_secs();
    let (d, h, m) = (s / 86_400, s / 3_600 % 24, s / 60 % 60);
    if d > 0 {
        format!("up {d}d {h:02}h")
    } else if h > 0 {
        format!("up {h}h {m:02}m")
    } else {
        format!("up {m}m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uptime_formats() {
        assert_eq!(uptime(Duration::from_secs(4 * 86_400 + 2 * 3_600 + 59)), "up 4d 02h");
        assert_eq!(uptime(Duration::from_secs(3 * 3_600 + 5 * 60)), "up 3h 05m");
        assert_eq!(uptime(Duration::from_secs(12 * 60 + 40)), "up 12m");
        assert_eq!(uptime(Duration::ZERO), "up 0m");
    }

    #[test]
    fn who_and_where() {
        let id = Identity { user: "Ivan".into(), host: "forge".into() };
        assert_eq!((label(&id), initial(&id)), ("Ivan@forge".into(), "i".into()));
    }
}
