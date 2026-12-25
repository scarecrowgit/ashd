//! The file of the do-not-disturb schedule, `<state dir>/dnd-schedule.json`:
//!
//! ```json
//! { "enabled": true, "days": ["Mon", "Tue", "Wed", "Thu", "Fri"], "start": "23:00", "end": "08:00" }
//! ```
//!
//! The schedule itself lives in the notifications service (`ashd_svc_notifications::schedule`):
//! this crate hands it the stored one at start and writes down every change, whoever made it
//! (quick settings too). No GPUI here; the panel reads and writes on a background thread.

use std::{
    io,
    path::{Path, PathBuf},
};

use ashd_svc_notifications::{Days, Schedule, Tod};
use serde::{Deserialize, Serialize};

pub const FILE_NAME: &str = "dnd-schedule.json";

#[derive(Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    enabled: bool,
    /// Missing in files from before there were days: every day, as it was then.
    #[serde(default = "every_day")]
    days: Vec<String>,
    #[serde(default = "default_start")]
    start: String,
    #[serde(default = "default_end")]
    end: String,
}

fn every_day() -> Vec<String> {
    names(Days::ALL)
}

fn default_start() -> String {
    Schedule::default().start.label()
}

fn default_end() -> String {
    Schedule::default().end.label()
}

fn names(days: Days) -> Vec<String> {
    days.iter().map(|d| Days::NAMES[d].to_string()).collect()
}

pub fn path() -> PathBuf {
    ashd_tokens::state::state_dir().join(FILE_NAME)
}

fn parse(text: &str) -> Result<Schedule, String> {
    let s: Stored = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let time = |t: &str| Tod::parse(t).ok_or_else(|| format!("not a HH:MM time: {t:?}"));
    let day = |d: &String| Days::NAMES.iter().position(|n| n.eq_ignore_ascii_case(d)).ok_or_else(|| format!("not a day: {d:?}"));
    Ok(Schedule {
        enabled: s.enabled,
        days: s.days.iter().map(day).collect::<Result<Days, _>>()?,
        start: time(&s.start)?,
        end: time(&s.end)?,
    })
}

/// Read the file; a missing or malformed one gives the default (disabled) schedule.
pub fn load(path: &Path) -> Schedule {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text).unwrap_or_else(|e| {
            tracing::warn!("{}: {e}; using the default schedule", path.display());
            Schedule::default()
        }),
        Err(_) => Schedule::default(),
    }
}

pub fn save(path: &Path, schedule: &Schedule) -> io::Result<()> {
    let stored = Stored {
        enabled: schedule.enabled,
        days: names(schedule.days),
        start: schedule.start.label(),
        end: schedule.end.label(),
    };
    let mut text = serde_json::to_string_pretty(&stored).map_err(io::Error::other)?;
    text.push('\n');
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    ashd_tokens::state::write_atomic(path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_round_trip_and_tolerates_junk() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("state/dnd-schedule.json");
        assert_eq!(load(&file), Schedule::default());
        let s = Schedule { enabled: true, days: [0, 5].into_iter().collect(), start: Tod::new(22, 30), end: Tod::new(6, 45) };
        save(&file, &s).unwrap();
        assert_eq!(load(&file), s);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("\"22:30\"") && text.contains("\"Sat\""));
        let none = Schedule { days: Days::NONE, ..s };
        save(&file, &none).unwrap();
        assert_eq!(load(&file), none, "no days is not the same as an old file");
        for junk in ["{ not json", r#"{"enabled": true, "start": "25:00"}"#, r#"{"days": ["Someday"]}"#] {
            std::fs::write(&file, junk).unwrap();
            assert_eq!(load(&file), Schedule::default());
        }
    }

    /// A file written before there were weekdays keeps meaning every day.
    #[test]
    fn a_file_without_days_means_every_day() {
        let old = parse(r#"{ "enabled": true, "start": "22:00", "end": "07:00" }"#).unwrap();
        assert_eq!(old, Schedule { enabled: true, days: Days::ALL, start: Tod::new(22, 0), end: Tod::new(7, 0) });
        assert_eq!(parse(r#"{"enabled": true}"#).unwrap(), Schedule { enabled: true, days: Days::ALL, ..Schedule::default() });
    }
}
