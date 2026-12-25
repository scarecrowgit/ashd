//! Saved views of canvas workspaces ("Overview · canvas map": five views on 1–5,
//! Ctrl+number saves the current one): `<state dir>/canvas-views.json`. No GPUI; the shell's
//! canvas map panel and `ashd canvas-view <N> [--save]` share this module.
//!
//! ```json
//! { "canvases": { "board": { "1": { "cx": 7350.0, "cy": 1800.0, "zoom": 0.7 } } } }
//! ```
//!
//! A view is the plane point at the centre of the output and the zoom. Canvases are keyed by
//! [`canvas_key`]: the workspace name when it has one (names survive a compositor restart,
//! niri's workspace ids do not), else `<output>/<number>`. A missing or unreadable file is
//! "no saved views"; readers never fail on it. Writes are atomic
//! ([`crate::state::write_atomic`]).

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::state::{state_dir, write_atomic};

/// `<state dir>/canvas-views.json`.
pub const FILE_NAME: &str = "canvas-views.json";
/// Views per canvas: slots `1..=SLOTS`.
pub const SLOTS: u8 = 5;

/// `$ASHD_STATE_DIR/canvas-views.json` (see [`state_dir`]).
pub fn path() -> PathBuf {
    state_dir().join(FILE_NAME)
}

/// One saved view: the plane point at the centre of the output and the zoom.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct SavedView {
    pub cx: f64,
    pub cy: f64,
    pub zoom: f64,
}

/// Every canvas's saved views.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CanvasViews {
    /// By [`canvas_key`], then by slot (`1..=SLOTS`).
    #[serde(default)]
    pub canvases: BTreeMap<String, BTreeMap<u8, SavedView>>,
}

/// The key of a canvas workspace: its name when it has a non-empty one, else
/// `<output>/<number>` (the number the user sees), else `workspace`.
pub fn canvas_key(name: Option<&str>, output: Option<&str>, number: Option<usize>) -> String {
    if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) {
        return n.to_string();
    }
    match (output, number) {
        (Some(o), Some(n)) => format!("{o}/{n}"),
        (None, Some(n)) => format!("?/{n}"),
        _ => "workspace".to_string(),
    }
}

/// `n` is a valid slot.
pub fn valid_slot(n: u8) -> bool {
    (1..=SLOTS).contains(&n)
}

impl CanvasViews {
    /// The file at `path`; missing or corrupt = empty.
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Write to `path` atomically.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut json = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        json.push('\n');
        write_atomic(path, json.as_bytes())
    }

    /// Saved view `slot` of canvas `key`.
    pub fn get(&self, key: &str, slot: u8) -> Option<SavedView> {
        self.canvases.get(key)?.get(&slot).copied()
    }

    /// The views of canvas `key`, slot `1..=SLOTS` (index 0 = slot 1).
    pub fn slots(&self, key: &str) -> [Option<SavedView>; SLOTS as usize] {
        std::array::from_fn(|i| self.get(key, i as u8 + 1))
    }

    /// Save `view` as slot `slot` of canvas `key` (an invalid slot is ignored).
    pub fn set(&mut self, key: &str, slot: u8, view: SavedView) {
        if valid_slot(slot) && view.cx.is_finite() && view.cy.is_finite() && view.zoom.is_finite() && view.zoom > 0.0 {
            self.canvases.entry(key.to_string()).or_default().insert(slot, view);
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn keys() {
        assert_eq!(canvas_key(Some("board"), Some("DP-1"), Some(6)), "board");
        assert_eq!(canvas_key(Some("  "), Some("DP-1"), Some(6)), "DP-1/6");
        assert_eq!(canvas_key(None, None, Some(2)), "?/2");
        assert_eq!(canvas_key(None, Some("DP-1"), None), "workspace");
    }

    #[test]
    fn round_trip_and_leniency() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub").join(FILE_NAME);
        assert_eq!(CanvasViews::load(&p), CanvasViews::default(), "missing file = empty");
        let mut v = CanvasViews::default();
        v.set("board", 1, SavedView { cx: 10.0, cy: -20.5, zoom: 0.7 });
        v.set("board", 6, SavedView { cx: 0.0, cy: 0.0, zoom: 1.0 });
        v.set("board", 2, SavedView { cx: f64::NAN, cy: 0.0, zoom: 1.0 });
        v.set("board", 3, SavedView { cx: 0.0, cy: 0.0, zoom: 0.0 });
        v.save(&p).unwrap();
        let back = CanvasViews::load(&p);
        assert_eq!(back, v);
        assert_eq!(back.get("board", 1), Some(SavedView { cx: 10.0, cy: -20.5, zoom: 0.7 }));
        assert_eq!(back.get("board", 6), None, "slot out of range is never stored");
        assert_eq!(back.get("board", 2), None, "a NaN centre is never stored");
        assert_eq!(back.get("board", 3), None, "a zero zoom is never stored");
        assert_eq!(back.slots("board").iter().filter(|s| s.is_some()).count(), 1);
        assert_eq!(back.slots("other"), [None; 5]);
        let text = fs::read_to_string(&p).unwrap();
        assert!(text.contains(r#""1": {"#), "slots are string keys: {text}");
        fs::write(&p, "{ not json").unwrap();
        assert_eq!(CanvasViews::load(&p), CanvasViews::default(), "corrupt file = empty");
    }
}
