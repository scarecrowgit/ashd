//! Grouping of the notification history by app, plus the small text helpers of the list.
//! No GPUI.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};
use ashd_shell_core::apps::dock_glyph;
use ashd_svc_apps::{App, find_app_for_window};
use ashd_svc_notifications::{Notification, NotificationImage};
use ashd_ui::Icon;

/// The notifications of one app, newest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// The app name as the first (newest) notification spelled it.
    pub app: String,
    pub items: Vec<Notification>,
}

impl Group {
    pub fn newest_seq(&self) -> u64 {
        self.items.first().map_or(0, |n| n.seq)
    }

    /// Header text: the app name, or `Unknown` when the app sent none.
    pub fn title(&self) -> &str {
        if self.app.trim().is_empty() { "Unknown" } else { self.app.trim() }
    }
}

/// Group by app name (case-insensitive), groups ordered by their newest notification,
/// items newest first.
pub fn group_by_app(notifications: &[Notification]) -> Vec<Group> {
    let mut sorted: Vec<&Notification> = notifications.iter().collect();
    sorted.sort_by_key(|n| std::cmp::Reverse(n.seq));
    let mut groups: Vec<Group> = Vec::new();
    for n in sorted {
        let key = n.app_name.trim().to_lowercase();
        match groups.iter_mut().find(|g| g.app.trim().to_lowercase() == key) {
            Some(g) => g.items.push(n.clone()),
            None => groups.push(Group { app: n.app_name.clone(), items: vec![n.clone()] }),
        }
    }
    groups
}

/// Notes shown per app before "N more from X" (board Notifications).
pub const SHOWN: usize = 2;

/// Which of a group's rows to draw: the [`SHOWN`] newest (all of them once expanded), plus rows
/// that are fading out among them; and how many are left for "N more". `present[i]` is false
/// for a row that is leaving.
pub fn visible(present: &[bool], expanded: bool) -> (Vec<usize>, usize) {
    let (mut rows, mut live, mut more) = (Vec::new(), 0, 0);
    for (ix, &here) in present.iter().enumerate() {
        if expanded || live < SHOWN {
            rows.push(ix);
        } else if here {
            more += 1;
        }
        live += usize::from(here);
    }
    (rows, more)
}

/// The time of a group: the clock today ("14:48"), then the weekday, then the date.
pub fn time_label(received: DateTime<Local>, now: DateTime<Local>) -> String {
    let days = (now.date_naive() - received.date_naive()).num_days();
    match days {
        ..=0 => received.format("%H:%M").to_string(),
        1..=6 => received.format("%a %H:%M").to_string(),
        _ => received.format("%-d %b").to_string(),
    }
}

/// An old note is one from before today: it is drawn dimmer.
pub fn is_old(received: DateTime<Local>, now: DateTime<Local>) -> bool {
    received.date_naive() < now.date_naive()
}

/// The installed app that sent `n`: the one named by the `desktop-entry` hint, else the one
/// whose id / name / executable matches the app name (the dock's window rules).
pub fn sender_app<'a>(apps: &'a [App], n: &Notification) -> Option<&'a App> {
    let entry = n.desktop_entry.as_deref().map(str::trim).filter(|e| !e.is_empty());
    let by_entry = entry.and_then(|e| {
        let id = e.strip_suffix(".desktop").unwrap_or(e);
        // `com.ayugram.desktop` is a whole id: as written first.
        apps.iter().find(|a| a.id.eq_ignore_ascii_case(e)).or_else(|| apps.iter().find(|a| a.id.eq_ignore_ascii_case(id))).or_else(|| find_app_for_window(apps, id))
    });
    by_entry.or_else(|| find_app_for_window(apps, n.app_name.trim()))
}

/// The colour icon file of the app that sent `n`: that of [`sender_app`], else the picture the
/// app sent if it is an icon-theme file (an `app_icon` name the service resolved; avatars and
/// screenshots are not).
pub fn app_icon_path(apps: &[App], n: &Notification) -> Option<PathBuf> {
    let app = sender_app(apps, n);
    if let Some(path) = app.and_then(|a| a.icon_path.clone()) {
        return Some(path);
    }
    match &n.image {
        Some(NotificationImage::Path(p)) if is_theme_icon(p) => Some(p.clone()),
        _ => None,
    }
}

/// A file from an icon theme or the pixmaps dir (not an arbitrary picture).
fn is_theme_icon(p: &Path) -> bool {
    p.components().any(|c| matches!(c.as_os_str().to_str(), Some("icons" | "pixmaps")))
}

/// `assets/icons/<name>.svg`.
fn named_icon(name: &str) -> Option<Icon> {
    Icon::ALL.iter().copied().find(|ic| ic.path().strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg")) == Some(name))
}

/// The line glyph of the sender when it has one of its own: the one a shell notice names, else
/// the mock's glyph of the app.
pub fn own_glyph(n: &Notification, app: Option<&App>) -> Option<Icon> {
    if let Some(NotificationImage::Name(name)) = &n.image
        && let Some(ic) = named_icon(name)
    {
        return Some(ic);
    }
    let name = n.app_name.trim();
    dock_glyph(app, n.desktop_entry.as_deref().unwrap_or(name), name)
}

/// The glyph of a sender that has neither a glyph nor an icon of its own.
pub fn guessed_glyph(n: &Notification) -> Icon {
    named_icon(n.glyph_name()).unwrap_or(Icon::Chat)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone as _;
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
    fn groups_by_app_newest_first() {
        // Oldest first, as the service delivers them.
        let list = vec![n(1, 1, "matrix"), n(2, 2, "fm"), n(3, 3, "Matrix"), n(4, 4, "system"), n(5, 5, "fm")];
        let groups = group_by_app(&list);
        let names: Vec<_> = groups.iter().map(|g| g.app.as_str()).collect();
        assert_eq!(names, ["fm", "system", "Matrix"], "groups ordered by their newest item");
        assert_eq!(groups[0].items.iter().map(|i| i.id).collect::<Vec<_>>(), [5, 2]);
        assert_eq!(groups[2].items.iter().map(|i| i.id).collect::<Vec<_>>(), [3, 1]);
        assert_eq!(groups[2].app, "Matrix", "spelled like the newest item");
        assert_eq!(groups[0].newest_seq(), 5);
    }

    #[test]
    fn replaced_notifications_float_to_the_top() {
        // A replace bumps `seq`: the entry id 1 is now the newest.
        let list = vec![n(2, 2, "a"), n(1, 3, "a")];
        let groups = group_by_app(&list);
        assert_eq!(groups[0].items.iter().map(|i| i.id).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn empty_app_name_is_titled_unknown() {
        let groups = group_by_app(&[n(1, 1, "  ")]);
        assert_eq!(groups[0].title(), "Unknown");
        assert!(group_by_app(&[]).is_empty());
    }

    #[test]
    fn two_notes_per_app_then_n_more() {
        assert_eq!(visible(&[true, true, true, true], false), (vec![0, 1], 2));
        assert_eq!(visible(&[true, true, true, true], true), (vec![0, 1, 2, 3], 0));
        assert_eq!(visible(&[true, true], false), (vec![0, 1], 0));
        // the newest is fading out: the third takes its place, and is not counted any more
        assert_eq!(visible(&[false, true, true, true], false), (vec![0, 1, 2], 1));
        // one that was out of sight leaves unseen
        assert_eq!(visible(&[true, true, false], false), (vec![0, 1], 0));
    }

    #[test]
    fn times_and_old_notes() {
        let now = Local.with_ymd_and_hms(2026, 11, 20, 14, 50, 0).unwrap();
        let at = |d, h, m| Local.with_ymd_and_hms(2026, 11, d, h, m, 0).unwrap();
        assert_eq!(time_label(at(20, 14, 48), now), "14:48");
        assert_eq!(time_label(at(19, 23, 59), now), "Thu 23:59");
        assert_eq!(time_label(at(14, 9, 0), now), "Sat 09:00");
        assert_eq!(time_label(at(12, 9, 0), now), "12 Nov");
        assert_eq!(time_label(at(20, 14, 55), now), "14:55", "clock skew stays today");
        assert!(is_old(at(19, 23, 59), now) && !is_old(at(20, 0, 0), now));
    }

    #[test]
    fn glyphs_follow_the_sender() {
        assert_eq!(own_glyph(&n(1, 1, "kitty"), None), Some(Icon::AppKitty));
        assert_eq!(own_glyph(&n(1, 1, "AyuGram"), None), Some(Icon::AppAyugram));
        let mut x = n(1, 1, "Network");
        x.image = Some(NotificationImage::Name("ethernet_off".into()));
        assert_eq!(own_glyph(&x, None), Some(Icon::EthernetOff), "a shell notice names its own");
        x.image = Some(NotificationImage::Name("some-theme-icon".into()));
        assert_eq!(own_glyph(&x, None), None);
        // every name the service can guess is a glyph we have
        for (app, glyph) in [
            ("matrix", Icon::Chat),
            ("fm", Icon::Folder),
            ("System", Icon::Window),
            ("nixos", Icon::Sliders),
            ("upower", Icon::Battery),
            ("Network", Icon::Wifi),
            ("Bluetooth", Icon::Bluetooth),
            ("screenshot", Icon::Camera),
            ("audio", Icon::Volume),
            ("downloads", Icon::Download),
            ("Mail", Icon::AppMail),
            ("calendar", Icon::Calendar),
        ] {
            assert_eq!(guessed_glyph(&n(1, 1, app)), glyph, "{app}");
        }
    }

    fn app(id: &str, name: &str, icon: &str) -> App {
        App { id: id.into(), name: name.into(), icon_path: Some(icon.into()), ..Default::default() }
    }

    #[test]
    fn app_icons_come_from_the_installed_apps() {
        let apps = vec![
            app("org.telegram.desktop", "Telegram Desktop", "/i/telegram.svg"),
            app("firefox", "Firefox", "/i/firefox.svg"),
            App { id: "noicon".into(), name: "NoIcon".into(), ..Default::default() },
        ];
        let mut x = n(1, 1, "whatever");
        x.desktop_entry = Some("org.telegram.desktop.desktop".into());
        assert_eq!(app_icon_path(&apps, &x), Some("/i/telegram.svg".into()), "desktop-entry hint wins");
        assert_eq!(app_icon_path(&apps, &n(1, 1, "Firefox")), Some("/i/firefox.svg".into()), "by app name");
        assert_eq!(app_icon_path(&apps, &n(1, 1, "Telegram Desktop")), Some("/i/telegram.svg".into()), "by display name");
        assert_eq!(app_icon_path(&apps, &n(1, 1, "notify-send")), None);
        assert_eq!(app_icon_path(&apps, &n(1, 1, "noicon")), None);

        let mut themed = n(1, 1, "notify-send");
        themed.image = Some(NotificationImage::Path("/usr/share/icons/hicolor/48x48/apps/foo.png".into()));
        assert_eq!(app_icon_path(&apps, &themed), Some("/usr/share/icons/hicolor/48x48/apps/foo.png".into()));
        let mut avatar = n(1, 1, "notify-send");
        avatar.image = Some(NotificationImage::Path("/tmp/avatar.png".into()));
        assert_eq!(app_icon_path(&apps, &avatar), None, "a sent picture is not an app icon");
    }
}
