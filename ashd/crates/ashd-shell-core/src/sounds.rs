//! Event sounds: the charger being plugged in and pulled out.
//!
//! The sounds are the freedesktop theme's `power-plug` and `power-unplug`
//! (`sounds/freedesktop/stereo/*.oga` under `$XDG_DATA_DIRS`, i.e. the
//! `sound-theme-freedesktop` package), played with `pw-play`, which niri starts for us
//! (`Action::Spawn`), so nothing here waits for it. PipeWire's own volume and mute apply.
//!
//! Only a change seen while the machine is awake makes a sound. A suspended laptop cannot
//! play anything, and a chirp on opening the lid for a charger that went in hours ago would
//! be noise: a gap of more than [`MAX_GAP`] between two samples (a suspend) forgets the
//! previous state. Starting the shell on the charger is silent for the same reason.
//!
//! Without the file, or in a nested test session (`ASHD_NESTED`), nothing is played.
//! `ASHD_SOUND_POWER_PLUG` / `ASHD_SOUND_POWER_UNPLUG` name other files; an empty value or
//! `off` turns that sound off.

use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use gpui::App;

use crate::Services;

const PLAYER: &str = "pw-play";

/// Samples further apart than this are not compared: the machine slept in between (the
/// sysinfo tick is a second or two).
pub const MAX_GAP: Duration = Duration::from_secs(10);

/// What happened to the charger between two samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charger {
    Plugged,
    Unplugged,
}

impl Charger {
    /// The file below a data dir.
    pub fn file(self) -> &'static str {
        match self {
            Charger::Plugged => "sounds/freedesktop/stereo/power-plug.oga",
            Charger::Unplugged => "sounds/freedesktop/stereo/power-unplug.oga",
        }
    }

    /// The environment variable that replaces or silences it.
    pub fn env(self) -> &'static str {
        match self {
            Charger::Plugged => "ASHD_SOUND_POWER_PLUG",
            Charger::Unplugged => "ASHD_SOUND_POWER_UNPLUG",
        }
    }
}

/// Remembers the last sample and reports a change of the charger seen while awake.
#[derive(Debug, Default)]
pub struct Watch {
    prev: Option<(bool, SystemTime)>,
}

impl Watch {
    /// A new sample: `plugged` is `None` without a battery. The first sample, a sample after
    /// a gap and a clock that went backwards never report a change.
    pub fn sample(&mut self, plugged: Option<bool>, at: SystemTime) -> Option<Charger> {
        let Some(now) = plugged else {
            self.prev = None;
            return None;
        };
        let change = match self.prev {
            Some((was, t)) if was != now && at.duration_since(t).is_ok_and(|d| d <= MAX_GAP) => {
                Some(if now { Charger::Plugged } else { Charger::Unplugged })
            }
            _ => None,
        };
        self.prev = Some((now, at));
        change
    }
}

/// The first existing `rel` under the colon-separated `data_dirs`.
pub fn find_in_data_dirs(data_dirs: &str, rel: &str) -> Option<PathBuf> {
    data_dirs.split(':').filter(|d| !d.is_empty()).map(|d| Path::new(d).join(rel)).find(|p| p.is_file())
}

/// The file to play for `what`, from the override (`None` = unset) or the data dirs.
pub fn sound_path(what: Charger, override_: Option<&str>, data_dirs: &str) -> Option<PathBuf> {
    match override_ {
        Some("") | Some("off") => None,
        Some(p) => Some(PathBuf::from(p)).filter(|p| p.is_file()),
        None => find_in_data_dirs(data_dirs, what.file()),
    }
}

pub(crate) fn wire(services: &Services, cx: &mut App) {
    if std::env::var_os("ASHD_NESTED").is_some() {
        return;
    }
    let niri = services.niri.handle.clone();
    let mut watch = Watch::default();
    cx.observe(&services.sysinfo.state, move |state, cx| {
        let plugged = state.read(cx).battery.as_ref().map(|b| b.plugged());
        let Some(what) = watch.sample(plugged, SystemTime::now()) else { return };
        let override_ = std::env::var(what.env()).ok();
        let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/run/current-system/sw/share:/usr/local/share:/usr/share".into());
        match sound_path(what, override_.as_deref(), &dirs) {
            Some(path) => niri.send_action(ashd_niri::spawn_action([PLAYER.to_string(), path.to_string_lossy().into_owned()])),
            None => tracing::debug!("charger {what:?}: no {} in XDG_DATA_DIRS, no sound", what.file()),
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + secs)
    }

    #[test]
    fn a_change_seen_while_awake_is_reported_once() {
        let mut w = Watch::default();
        assert_eq!(w.sample(Some(true), at(0)), None, "started on the charger");
        assert_eq!(w.sample(Some(true), at(2)), None);
        assert_eq!(w.sample(Some(false), at(4)), Some(Charger::Unplugged));
        assert_eq!(w.sample(Some(false), at(6)), None);
        assert_eq!(w.sample(Some(true), at(8)), Some(Charger::Plugged));
        assert_eq!(w.sample(Some(true), at(10)), None);
    }

    #[test]
    fn a_change_across_a_suspend_or_without_a_battery_is_silent() {
        let mut w = Watch::default();
        w.sample(Some(false), at(0));
        assert_eq!(w.sample(Some(true), at(3 * 3600)), None, "plugged in while asleep");
        assert_eq!(w.sample(Some(false), at(3 * 3600 + 2)), Some(Charger::Unplugged), "awake again");
        // the battery went away and came back plugged: no previous state to compare with
        assert_eq!(w.sample(None, at(3 * 3600 + 4)), None);
        assert_eq!(w.sample(Some(true), at(3 * 3600 + 6)), None);
        // the clock stepped back between two samples
        w.sample(Some(false), at(4 * 3600));
        assert_eq!(w.sample(Some(true), at(4 * 3600 - 30)), None);
    }

    #[test]
    fn finds_the_theme_files_and_honours_the_overrides() {
        let dir = std::env::temp_dir().join(format!("ashd-sounds-{}", std::process::id()));
        let plug = dir.join("b").join(Charger::Plugged.file());
        std::fs::create_dir_all(plug.parent().unwrap()).unwrap();
        std::fs::write(&plug, b"x").unwrap();
        let dirs = format!("{}::{}", dir.join("a").display(), dir.join("b").display());
        assert_eq!(find_in_data_dirs(&dirs, Charger::Plugged.file()), Some(plug.clone()));
        assert_eq!(sound_path(Charger::Plugged, None, &dirs), Some(plug.clone()));
        assert_eq!(sound_path(Charger::Unplugged, None, &dirs), None, "that file is not there");
        assert_eq!(sound_path(Charger::Plugged, Some("off"), &dirs), None);
        assert_eq!(sound_path(Charger::Plugged, Some(""), &dirs), None);
        assert_eq!(sound_path(Charger::Plugged, Some("/nonexistent/x.oga"), &dirs), None);
        assert_eq!(sound_path(Charger::Unplugged, Some(plug.to_str().unwrap()), ""), Some(plug));
        assert_eq!(sound_path(Charger::Plugged, None, "/nonexistent"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
