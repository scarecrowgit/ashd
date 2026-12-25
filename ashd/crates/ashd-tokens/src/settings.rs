//! The settings of `shell.json` that programs without GPUI honour too (the lock screen). The
//! shell itself reads the whole file (`ashd-shell-core/src/config.rs`); the precedence is the same.

use std::{fs, path::Path};

use serde::Deserialize;

use crate::dock_pins::config_paths;

/// Movement off, short fades only: `ASHD_REDUCE_MOTION` when it is set, else `reduceMotion` of the
/// last configuration file that has it, else no.
pub fn reduce_motion() -> bool {
    match std::env::var("ASHD_REDUCE_MOTION") {
        Ok(v) => matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        Err(_) => config_reduce_motion(&config_paths()),
    }
}

/// `reduceMotion` of the last of `paths` that has one; missing and malformed files are skipped.
pub fn config_reduce_motion(paths: &[impl AsRef<Path>]) -> bool {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Raw {
        reduce_motion: Option<bool>,
    }
    paths
        .iter()
        .filter_map(|p| serde_json::from_str::<Raw>(&fs::read_to_string(p).ok()?).ok()?.reduce_motion)
        .next_back()
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_file_that_says_something_wins() {
        let dir = tempfile::tempdir().unwrap();
        let (sys, user, none) = (dir.path().join("sys.json"), dir.path().join("user.json"), dir.path().join("none.json"));
        let read = || config_reduce_motion(&[&sys, &user, &none]);
        assert!(!read(), "no files");
        fs::write(&sys, r#"{"dock":["kitty"],"reduceMotion" : true}"#).unwrap();
        assert!(read());
        for silent in ["{ not json", r#"{"apps":{"reduceMotion":false}}"#, r#"{"reduceMotion":null}"#] {
            fs::write(&user, silent).unwrap();
            assert!(read(), "{silent}: says nothing");
        }
        fs::write(&user, r#"{"reduceMotion":false}"#).unwrap();
        assert!(!read(), "the user's file is last");
    }
}
