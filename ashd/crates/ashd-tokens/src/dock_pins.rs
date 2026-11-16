//! The dock's pinned apps as the user edits them: `<state dir>/dock.json`. No GPUI; the
//! shell (right-click menu, file watcher) and `ashd dock …` share this module.
//!
//! ```json
//! { "pins": ["kitty", "firefox", "org.gnome.Nautilus"] }
//! ```
//!
//! Entries are desktop-file ids without the `.desktop` suffix, the same identity the dock
//! matches on (`ashd_svc_apps::App::id`); an app without a desktop entry is pinned by the
//! app id of its windows.
//!
//! The list the Nix configuration generates (`dock` of `/etc/ashd/shell.json`) is the
//! *default*. While no user file exists it applies; the first edit (pin / unpin) writes
//! the file as a copy of it plus the change, and from then on the user's list wins,
//! even when it is empty. `reset` deletes the file. A missing or unreadable file is "no
//! user list" (the Nix list applies); readers never fail on it. Writes are atomic
//! ([`crate::state::write_atomic`]), so a watcher never sees half a file.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::state::{state_dir, write_atomic};

/// `<state dir>/dock.json`.
pub const FILE_NAME: &str = "dock.json";

/// `$ASHD_STATE_DIR/dock.json` (see [`state_dir`]).
pub fn path() -> PathBuf {
    state_dir().join(FILE_NAME)
}

/// The shell configuration files, in the order they are merged: `<etc>/shell.json`
/// (`/etc/ashd`, or `$ASHD_ETC_DIR`; NixOS writes it) then the user's
/// `$XDG_CONFIG_HOME/ashd/shell.json`. Also what the shell itself reads.
pub fn config_paths() -> Vec<PathBuf> {
    let mut paths = vec![crate::state::etc_dir().join("shell.json")];
    paths.extend(
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|d| d.join("ashd/shell.json")),
    );
    paths
}

/// The default list: `dock` of the last of `paths` that has one (missing or malformed files
/// are skipped, like the shell does), normalised.
pub fn config_pins(paths: &[impl AsRef<Path>]) -> Vec<String> {
    #[derive(Deserialize)]
    struct Raw {
        dock: Option<Vec<String>>,
    }
    let mut out = Vec::new();
    for p in paths {
        if let Some(Raw { dock: Some(dock) }) = fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok()) {
            out = clean(dock);
        }
    }
    out
}

/// `kitty.desktop` → `kitty`; surrounding whitespace dropped.
pub fn normalize_id(id: &str) -> String {
    let id = id.trim();
    id.strip_suffix(".desktop").unwrap_or(id).trim_end().to_string()
}

/// Normalised, non-empty, first occurrence kept.
fn clean(ids: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        let id = normalize_id(&id);
        if !id.is_empty() && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

#[derive(Serialize, Deserialize)]
struct File {
    pins: Vec<String>,
}

/// Why the user list could not be read ([`read`]).
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("{0}: {1}")]
    Io(PathBuf, io::Error),
    #[error("{0}: {1}")]
    Corrupt(PathBuf, serde_json::Error),
}

/// The user's list at `path`: `Ok(None)` when there is none (no file), the cleaned list
/// otherwise. An unreadable or malformed file is an error the caller logs before treating
/// it like "no user list".
pub fn read(path: &Path) -> Result<Option<Vec<String>>, ReadError> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ReadError::Io(path.to_path_buf(), e)),
    };
    let file: File = serde_json::from_str(&text).map_err(|e| ReadError::Corrupt(path.to_path_buf(), e))?;
    Ok(Some(clean(file.pins)))
}

/// [`read`] that treats every failure as "no user list" (the error is returned for logging).
pub fn read_lenient(path: &Path) -> (Option<Vec<String>>, Option<ReadError>) {
    match read(path) {
        Ok(list) => (list, None),
        Err(e) => (None, Some(e)),
    }
}

/// Write the user's list (atomically).
pub fn write(path: &Path, pins: &[String]) -> io::Result<()> {
    let text = serde_json::to_string_pretty(&File { pins: clean(pins.iter().cloned()) }).map_err(io::Error::other)?;
    write_atomic(path, format!("{text}\n").as_bytes())
}

/// The list that applies: the user's, else the Nix one (normalised the same way).
pub fn effective(user: Option<&[String]>, nix: &[String]) -> Vec<String> {
    match user {
        Some(list) => clean(list.iter().cloned()),
        None => clean(nix.iter().cloned()),
    }
}

/// `pins` with `id` appended; `None` when it is already there (case-insensitively: window
/// app ids, which the dock matches that way, are not always cased like the desktop file).
pub fn with_pin(pins: &[String], id: &str) -> Option<Vec<String>> {
    let id = normalize_id(id);
    if id.is_empty() || pins.iter().any(|p| p.eq_ignore_ascii_case(&id)) {
        return None;
    }
    let mut out = pins.to_vec();
    out.push(id);
    Some(out)
}

/// `pins` without `id`; `None` when it is not there.
pub fn without_pin(pins: &[String], id: &str) -> Option<Vec<String>> {
    let id = normalize_id(id);
    if !pins.iter().any(|p| p.eq_ignore_ascii_case(&id)) {
        return None;
    }
    Some(pins.iter().filter(|p| !p.eq_ignore_ascii_case(&id)).cloned().collect())
}

/// What an edit did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// The file was written.
    Changed,
    /// Nothing to do (already pinned / not pinned): nothing was written.
    Unchanged,
}

/// Pin `id` (first edit: the Nix list `nix` is copied into the file first).
pub fn pin(path: &Path, nix: &[String], id: &str) -> io::Result<Edit> {
    edit(path, nix, |pins| with_pin(pins, id))
}

/// Unpin `id`.
pub fn unpin(path: &Path, nix: &[String], id: &str) -> io::Result<Edit> {
    edit(path, nix, |pins| without_pin(pins, id))
}

fn edit(path: &Path, nix: &[String], f: impl FnOnce(&[String]) -> Option<Vec<String>>) -> io::Result<Edit> {
    // A corrupt file is replaced: the Nix list is what was showing, so it is the base.
    let (user, _) = read_lenient(path);
    let base = effective(user.as_deref(), nix);
    match f(&base) {
        Some(next) => write(path, &next).map(|()| Edit::Changed),
        None => Ok(Edit::Unchanged),
    }
}

/// Delete the user's list so the Nix list applies again. `true` if there was a file.
pub fn reset(path: &Path) -> io::Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn ids_are_normalised() {
        assert_eq!(normalize_id("kitty.desktop"), "kitty");
        assert_eq!(normalize_id("  kitty "), "kitty");
        assert_eq!(normalize_id("org.gnome.Nautilus.desktop"), "org.gnome.Nautilus");
        assert_eq!(normalize_id("org.gnome.Nautilus"), "org.gnome.Nautilus");
        assert_eq!(normalize_id(".desktop"), "");
        assert_eq!(normalize_id(""), "");
    }

    #[test]
    fn round_trip_cleans_and_keeps_order() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub/dock.json");
        write(&p, &v(&["kitty.desktop", "firefox", "kitty", "", "org.gnome.Nautilus"])).unwrap();
        assert_eq!(read(&p).unwrap(), Some(v(&["kitty", "firefox", "org.gnome.Nautilus"])));
        let text = fs::read_to_string(&p).unwrap();
        assert!(text.contains("\"pins\""), "{text}");
        // no temp file left behind
        let names: Vec<_> = fs::read_dir(p.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, vec![std::ffi::OsString::from("dock.json")]);
        // an empty list is a list
        write(&p, &[]).unwrap();
        assert_eq!(read(&p).unwrap(), Some(vec![]));
    }

    #[test]
    fn missing_or_corrupt_file_means_no_user_list() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("dock.json");
        assert!(matches!(read(&p), Ok(None)));
        assert_eq!(read_lenient(&p).0, None);
        for bad in ["", "{ not json", "[\"kitty\"]", "{\"pins\": \"kitty\"}", "{\"pins\": [1, 2]}", "null"] {
            fs::write(&p, bad).unwrap();
            assert!(matches!(read(&p), Err(ReadError::Corrupt(..))), "{bad:?}");
            let (list, err) = read_lenient(&p);
            assert_eq!((list, err.is_some()), (None, true), "{bad:?}");
            assert_eq!(effective(read_lenient(&p).0.as_deref(), &v(&["nix"])), v(&["nix"]), "{bad:?}");
        }
        // a directory where the file should be: an I/O error, still no panic
        fs::remove_file(&p).unwrap();
        fs::create_dir(&p).unwrap();
        assert!(matches!(read(&p), Err(ReadError::Io(..))));
    }

    #[test]
    fn effective_prefers_the_user_list_even_when_empty() {
        let nix = v(&["kitty.desktop", "firefox"]);
        assert_eq!(effective(None, &nix), v(&["kitty", "firefox"]));
        assert_eq!(effective(Some(&v(&["zen"])), &nix), v(&["zen"]));
        assert_eq!(effective(Some(&[]), &nix), Vec::<String>::new());
    }

    #[test]
    fn first_edit_copies_the_nix_list() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("dock.json");
        let nix = v(&["kitty.desktop", "firefox"]);
        assert_eq!(pin(&p, &nix, "zen.desktop").unwrap(), Edit::Changed);
        assert_eq!(read(&p).unwrap(), Some(v(&["kitty", "firefox", "zen"])));

        let p2 = dir.path().join("dock2.json");
        assert_eq!(unpin(&p2, &nix, "kitty").unwrap(), Edit::Changed);
        assert_eq!(read(&p2).unwrap(), Some(v(&["firefox"])));

        // later changes of the Nix list no longer matter
        assert_eq!(effective(read(&p2).unwrap().as_deref(), &v(&["other"])), v(&["firefox"]));
    }

    #[test]
    fn pin_and_unpin_are_idempotent_and_do_not_touch_the_file_when_nothing_changes() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("dock.json");
        let nix = v(&["kitty"]);
        // already pinned by the Nix list: no file is created
        assert_eq!(pin(&p, &nix, "kitty.desktop").unwrap(), Edit::Unchanged);
        assert!(!p.exists());
        // not pinned: nothing to remove
        assert_eq!(unpin(&p, &nix, "firefox").unwrap(), Edit::Unchanged);
        assert!(!p.exists());

        assert_eq!(pin(&p, &nix, "firefox").unwrap(), Edit::Changed);
        assert_eq!(pin(&p, &nix, "firefox.desktop").unwrap(), Edit::Unchanged);
        assert_eq!(read(&p).unwrap(), Some(v(&["kitty", "firefox"])));
        assert_eq!(unpin(&p, &nix, "firefox").unwrap(), Edit::Changed);
        assert_eq!(unpin(&p, &nix, "firefox").unwrap(), Edit::Unchanged);
        assert_eq!(read(&p).unwrap(), Some(v(&["kitty"])));
        // unpinning the last one leaves an empty user list, not the Nix list
        assert_eq!(unpin(&p, &nix, "kitty.desktop").unwrap(), Edit::Changed);
        assert_eq!(read(&p).unwrap(), Some(vec![]));
        assert_eq!(pin(&p, &nix, "").unwrap(), Edit::Unchanged);
    }

    #[test]
    fn matching_ignores_case_like_the_dock_does_for_window_app_ids() {
        assert_eq!(with_pin(&v(&["Gimp"]), "gimp"), None);
        assert_eq!(without_pin(&v(&["Gimp", "kitty"]), "gimp"), Some(v(&["kitty"])));
    }

    #[test]
    fn an_edit_replaces_a_corrupt_file_starting_from_the_nix_list() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("dock.json");
        fs::write(&p, "{ broken").unwrap();
        assert_eq!(pin(&p, &v(&["kitty"]), "zen").unwrap(), Edit::Changed);
        assert_eq!(read(&p).unwrap(), Some(v(&["kitty", "zen"])));
    }

    #[test]
    fn the_default_list_is_the_last_shell_json_with_a_dock() {
        let dir = tempfile::tempdir().unwrap();
        let (sys, user, none) = (dir.path().join("sys.json"), dir.path().join("user.json"), dir.path().join("none.json"));
        fs::write(&sys, r#"{"dock":["kitty.desktop","firefox"],"apps":{"terminal":"kitty"}}"#).unwrap();
        fs::write(&user, r#"{"reduceMotion":true}"#).unwrap();
        assert_eq!(config_pins(&[&sys, &user, &none]), v(&["kitty", "firefox"]));
        fs::write(&user, r#"{"dock":["zen.desktop"]}"#).unwrap();
        assert_eq!(config_pins(&[&sys, &user]), v(&["zen"]));
        fs::write(&user, "{ not json").unwrap();
        assert_eq!(config_pins(&[&sys, &user]), v(&["kitty", "firefox"]));
        assert_eq!(config_pins(&[&none]), Vec::<String>::new());
    }

    #[test]
    fn reset_deletes_the_user_list() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("dock.json");
        assert!(!reset(&p).unwrap());
        write(&p, &v(&["a"])).unwrap();
        assert!(reset(&p).unwrap());
        assert!(!p.exists());
        assert_eq!(effective(read(&p).unwrap().as_deref(), &v(&["nix"])), v(&["nix"]));
    }
}
