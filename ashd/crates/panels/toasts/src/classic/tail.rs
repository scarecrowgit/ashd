//! The old tail's sums per app and the old ages, without GPUI.

use ashd_svc_notifications::Notification;

/// One app in the tail: its name, how many, and its newest notification (for the icon).
#[derive(Clone, Debug)]
pub struct TailGroup<'a> {
    pub app: &'a str,
    pub count: usize,
    pub latest: &'a Notification,
}

/// Per app, most notifications first (ties: the most recent first).
pub fn tail_groups(items: &[Notification]) -> Vec<TailGroup<'_>> {
    let mut groups: Vec<TailGroup<'_>> = Vec::new();
    for n in items {
        match groups.iter_mut().find(|g| g.app == n.app_name) {
            Some(g) => {
                g.count += 1;
                if n.seq > g.latest.seq {
                    g.latest = n;
                }
            }
            None => groups.push(TailGroup { app: &n.app_name, count: 1, latest: n }),
        }
    }
    groups.sort_by_key(|g| (std::cmp::Reverse(g.count), std::cmp::Reverse(g.latest.seq)));
    groups
}

/// "now", "5m", "2h", "3d" (the age label of a card).
pub fn age_label(received: chrono::DateTime<chrono::Local>, now: chrono::DateTime<chrono::Local>) -> String {
    let secs = (now - received).num_seconds().max(0);
    match secs {
        0..=59 => "now".into(),
        60..=3599 => format!("{}m", secs / 60),
        3600..=86399 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86400),
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_notifications::Urgency;

    use super::*;

    #[test]
    fn the_tail_counts_per_app_most_first() {
        let apps = ["mail", "tg", "tg", "cal", "tg"];
        let items: Vec<Notification> = apps
            .iter()
            .enumerate()
            .map(|(i, app)| Notification {
                id: i as u32 + 1,
                seq: i as u64 + 1,
                app_name: (*app).into(),
                summary: String::new(),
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
                received: chrono::Local::now(),
            })
            .collect();
        let groups: Vec<_> = tail_groups(&items).iter().map(|g| (g.app.to_string(), g.count, g.latest.id)).collect();
        // ties go to the most recent
        assert_eq!(groups, [("tg".into(), 3, 5), ("cal".into(), 1, 4), ("mail".into(), 1, 1)]);
    }

    #[test]
    fn age_labels() {
        let now = chrono::Local::now();
        let ago = |s: i64| now - chrono::Duration::seconds(s);
        assert_eq!(age_label(ago(5), now), "now");
        assert_eq!(age_label(ago(65), now), "1m");
        assert_eq!(age_label(ago(2 * 3600 + 5), now), "2h");
        assert_eq!(age_label(ago(3 * 86400), now), "3d");
        assert_eq!(age_label(now + chrono::Duration::seconds(30), now), "now");
    }
}
