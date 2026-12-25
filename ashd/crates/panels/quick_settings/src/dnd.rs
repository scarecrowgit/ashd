//! What the "Do not disturb" row says. On or off comes from the notifications service.
//!
//! The schedule moves into that service (weekdays included, part F2). Until that is merged this
//! file is the only place that knows where the schedule lives: it reads the window from
//! `<state dir>/dnd-schedule.json`, the file the notification centre writes, and changes nothing.
//! Afterwards `NotificationsState::dnd_line()` says the whole sentence: use it in `main_page` and
//! remove this file, `state.quiet` and its load in `on_open`.

use std::path::Path;

/// The daily window of the schedule, `HH:MM`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Quiet {
    pub start: String,
    pub end: String,
}

/// The value of `"key"` in a flat JSON object, without its quotes. (The crate has no JSON
/// parser and will not need one: see above.)
fn value<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let rest = &json[json.find(&format!("\"{key}\""))? + key.len() + 2..];
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    match rest.strip_prefix('"') {
        Some(text) => text.split('"').next(),
        None => rest.split([',', '}']).next().map(str::trim),
    }
}

fn is_time(s: &str) -> bool {
    s.len() == 5 && s.as_bytes()[2] == b':' && s.bytes().enumerate().all(|(i, c)| i == 2 || c.is_ascii_digit())
}

/// The window, when the schedule is switched on. Missing times are the file's defaults.
pub fn parse(json: &str) -> Option<Quiet> {
    if value(json, "enabled") != Some("true") {
        return None;
    }
    let time = |key, default: &str| value(json, key).filter(|t| is_time(t)).unwrap_or(default).to_string();
    let q = Quiet { start: time("start", "23:00"), end: time("end", "08:00") };
    (q.start != q.end).then_some(q)
}

/// Blocking: read it off the main thread.
pub fn load(state_dir: &Path) -> Option<Quiet> {
    parse(&std::fs::read_to_string(state_dir.join("dnd-schedule.json")).ok()?)
}

/// Is `now` inside the window (which may go over midnight)?
fn inside(q: &Quiet, now: &str) -> bool {
    let (s, e) = (q.start.as_str(), q.end.as_str());
    if s < e { s <= now && now < e } else { now >= s || now < e }
}

/// The sentence under "Do not disturb"; `now` is `HH:MM`.
pub fn text(on: bool, quiet: Option<&Quiet>, now: &str) -> String {
    match (on, quiet) {
        (true, Some(q)) if inside(q, now) => format!("On until {}", q.end),
        (true, _) => "On until you turn it off".into(),
        // Switched off by hand inside the window: it comes back with the next one.
        (false, Some(q)) => format!("From {}", q.start),
        (false, None) => "Off".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_centre_s_file() {
        let on = "{\n  \"enabled\": true,\n  \"start\": \"22:30\",\n  \"end\": \"06:45\"\n}\n";
        assert_eq!(parse(on), Some(Quiet { start: "22:30".into(), end: "06:45".into() }));
        assert_eq!(parse(&on.replace("true", "false")), None);
        assert_eq!(parse(r#"{"enabled": true}"#), Some(Quiet { start: "23:00".into(), end: "08:00".into() }));
        assert_eq!(parse(r#"{"enabled": true, "start": "soon"}"#).unwrap().start, "23:00");
        assert_eq!(parse("{ not json"), None);
        assert_eq!(parse(r#"{"enabled":true,"start":"08:00","end":"08:00"}"#), None, "an empty window");
        assert_eq!(load(Path::new("/nonexistent")), None);
    }

    #[test]
    fn the_row_says_until_when() {
        let q = Quiet { start: "23:00".into(), end: "08:00".into() };
        assert_eq!(text(false, None, "12:00"), "Off");
        assert_eq!(text(false, Some(&q), "12:00"), "From 23:00");
        assert_eq!(text(true, None, "12:00"), "On until you turn it off");
        assert_eq!(text(true, Some(&q), "23:30"), "On until 08:00");
        assert_eq!(text(true, Some(&q), "07:59"), "On until 08:00");
        assert_eq!(text(true, Some(&q), "12:00"), "On until you turn it off", "by hand, outside the window");
    }
}
