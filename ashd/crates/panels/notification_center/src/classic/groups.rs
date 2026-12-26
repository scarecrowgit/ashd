//! The old list's text helpers: ages per note and the glyph guessed for a group. The grouping is the
//! panel's own (`crate::groups`).

use chrono::{DateTime, Local};
use ashd_svc_notifications::Notification;
use ashd_ui::Icon;

/// `now`, `5m`, `3h`, `2d` (shown upper-case in the list).
pub fn age_label(received: DateTime<Local>, now: DateTime<Local>) -> String {
    let secs = (now - received).num_seconds().max(0);
    match secs {
        0..=59 => "now".into(),
        60..=3599 => format!("{}m", secs / 60),
        3600..=86_399 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86_400),
    }
}

/// The 13px glyph of a group header, guessed from the app name / category / desktop entry.
pub fn group_icon(n: &Notification) -> Icon {
    let hay = format!(
        "{} {} {}",
        n.app_name.to_lowercase(),
        n.category.as_deref().unwrap_or("").to_lowercase(),
        n.desktop_entry.as_deref().unwrap_or("").to_lowercase()
    );
    let has = |words: &[&str]| words.iter().any(|w| hay.contains(w));
    if has(&["battery", "upower"]) {
        Icon::Battery
    } else if has(&["transfer", "download"]) {
        Icon::Download
    } else if has(&["network", "wifi", "networkmanager"]) {
        Icon::Wifi
    } else if has(&["volume", "audio", "sound"]) {
        Icon::Volume
    } else if has(&["screenshot", "screencast"]) {
        Icon::Camera
    } else if has(&["system", "update", "upgrade", "settings", "power", "nix", "pacman", "apt"]) {
        Icon::Sliders
    } else if ["fm", "ashd-fm"].iter().any(|name| n.app_name.eq_ignore_ascii_case(name)) || has(&["file", "nautilus", "thunar", "dolphin", "folder", "device", "storage", "udisks"]) {
        Icon::Folder
    } else if has(&["mail", "calendar", "reminder"]) {
        Icon::Clock
    } else {
        Icon::Chat
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use ashd_svc_notifications::Urgency;

    fn n(id: u32, seq: u64, app: &str) -> Notification {
        Notification {
            id,
            seq,
            app_name: app.into(),
            summary: format!("s{id}"),
            body: String::new(),
            actions: vec![],
            urgency: Urgency::Normal,
            image: None,
            category: None,
            desktop_entry: None,
            expire_timeout_ms: None,
            resident: false,
            transient: false,
            progress: None,
            reply_placeholder: None,
            expired: false,
            sync_tag: None,
            received: Local::now(),
        }
    }

    #[test]
    fn ages() {
        let now = Local::now();
        assert_eq!(age_label(now, now), "now");
        assert_eq!(age_label(now - Duration::seconds(59), now), "now");
        assert_eq!(age_label(now - Duration::seconds(60), now), "1m");
        assert_eq!(age_label(now - Duration::minutes(18), now), "18m");
        assert_eq!(age_label(now - Duration::minutes(59), now), "59m");
        assert_eq!(age_label(now - Duration::hours(1), now), "1h");
        assert_eq!(age_label(now - Duration::hours(23), now), "23h");
        assert_eq!(age_label(now - Duration::hours(50), now), "2d");
        assert_eq!(age_label(now + Duration::minutes(5), now), "now", "clock skew never goes negative");
    }

    #[test]
    fn icons_follow_the_app() {
        assert_eq!(group_icon(&n(1, 1, "matrix")), Icon::Chat);
        assert_eq!(group_icon(&n(1, 1, "fm")), Icon::Folder);
        assert_eq!(group_icon(&n(1, 1, "ashd-fm")), Icon::Folder);
        assert_eq!(group_icon(&n(1, 1, "system")), Icon::Sliders);
        assert_eq!(group_icon(&n(1, 1, "upower")), Icon::Battery);
        let mut x = n(1, 1, "x");
        x.category = Some("transfer.complete".into());
        assert_eq!(group_icon(&x), Icon::Download);
    }
}
