//! Pure panel logic: the four lists (hidden windows, shelf, screenshots, clipboard), the item
//! order used by the keyboard, the words of the rows, and the scratch window ops against a niri
//! snapshot. No GPUI beyond the `Icon` enum.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use ashd_ipc::ScratchOp;
use ashd_niri::{
    NiriState,
    niri_ipc::{Action, Window},
};
use ashd_shell_core::apps::{app_for_app_id, app_glyph, dock_glyph};
use ashd_svc_apps::App;
use ashd_svc_clipboard::{Entry, Kind};
use ashd_ui::Icon;

use crate::{images::ImageFile, shelf::ShelfFile};

/// Screenshots shown: one row (board Scratchpad). The rest is behind "Open folder".
pub const MAX_SHOTS: usize = 3;
/// Clipboard rows shown (board Scratchpad). The rest is behind "Show all".
pub const MAX_CLIPS: usize = 4;

/// Shown when the compositor has no hidden workspace (stock niri, or the config lacks it).
pub const NO_HIDDEN_WORKSPACE: &str = "the compositor has no hidden workspace: add `workspace \"scratch\" { hidden }` \
     to the niri config (needs the ashd niri fork)";

// ── items ─────────────────────────────────────────────────────────────────────

/// One selectable thing in the panel.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ItemKey {
    Window(u64),
    /// A file on the shelf.
    Shelf(PathBuf),
    /// A screenshot file.
    Shot(PathBuf),
    Clip(u64),
    /// A copied image among the images of the Classic face (it is a [`Self::Clip`] there too).
    ClipImage(u64),
}

// ── hidden windows ────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct HiddenWindow {
    pub id: u64,
    pub title: String,
    pub app_id: String,
    pub app_name: Option<String>,
    pub glyph: Icon,
    /// Since when it has been hidden, if the panel saw it happen.
    pub age: Option<Duration>,
}

/// Ids of the hidden workspaces.
pub fn hidden_workspace_ids(niri: &NiriState) -> HashSet<u64> {
    niri.workspaces.values().filter(|w| w.is_hidden).map(|w| w.id).collect()
}

/// Windows on a hidden workspace.
pub fn hidden_window_ids(niri: &NiriState) -> HashSet<u64> {
    let hidden = hidden_workspace_ids(niri);
    niri.windows.values().filter(|w| w.workspace_id.is_some_and(|id| hidden.contains(&id))).map(|w| w.id).collect()
}

/// Every window on a hidden workspace, most recently hidden first (windows whose hiding
/// the panel did not see, e.g. at startup, follow, most recently focused first).
pub fn hidden_windows(niri: &NiriState, apps: &[App], since: &HashMap<u64, Instant>, now: Instant) -> Vec<HiddenWindow> {
    let ids = hidden_window_ids(niri);
    let mut windows: Vec<&Window> = niri.windows.values().filter(|w| ids.contains(&w.id)).collect();
    windows.sort_by(|a, b| {
        let (ta, tb) = (since.get(&a.id), since.get(&b.id));
        tb.cmp(&ta)
            .then_with(|| {
                let key = |w: &Window| w.focus_timestamp.as_ref().map(|t| (t.secs, t.nanos));
                key(b).cmp(&key(a))
            })
            .then(a.id.cmp(&b.id))
    });
    windows
        .into_iter()
        .map(|w| {
            let app_id = w.app_id.clone().unwrap_or_default();
            let app = app_for_app_id(apps, &app_id);
            HiddenWindow {
                id: w.id,
                title: w.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| app_id.clone()),
                app_name: app.map(|a| a.name.clone()),
                glyph: dock_glyph(app, &app_id, &app_id).unwrap_or_else(|| app_glyph(app, &app_id)),
                app_id,
                age: since.get(&w.id).map(|t| now.saturating_duration_since(*t)),
            }
        })
        .collect()
}

/// Keep `since` in step with the windows that are hidden now: new ones get `now` (unless
/// this is the first snapshot, when their age is unknown), gone ones are dropped.
pub fn track_hidden(since: &mut HashMap<u64, Instant>, hidden: &HashSet<u64>, first_snapshot: bool, now: Instant) {
    since.retain(|id, _| hidden.contains(id));
    if !first_snapshot {
        for id in hidden {
            since.entry(*id).or_insert(now);
        }
    }
}

impl HiddenWindow {
    /// The line under the title: `kitty, 12 min ago`; only the app when the age is unknown.
    pub fn sub(&self) -> String {
        let app = self.app_name.as_deref().unwrap_or(&self.app_id);
        let age = self.age.map(|a| match age_secs(a.as_secs()) {
            now if now == "now" => now,
            age => format!("{age} ago"),
        });
        match (app.is_empty(), age) {
            (false, Some(age)) => format!("{app}, {age}"),
            (false, None) => app.to_string(),
            (true, age) => age.unwrap_or_default(),
        }
    }
}

/// The window "Hide the window in focus" means while the panel itself has the keyboard: the
/// active one of the focused workspace, else the last one that had it.
pub fn window_in_focus(niri: &NiriState, last: Option<u64>) -> Option<u64> {
    let hidden = hidden_window_ids(niri);
    let there = |id: &u64| niri.windows.contains_key(id) && !hidden.contains(id);
    niri.workspaces
        .values()
        .find(|w| w.is_focused && !w.is_hidden)
        .and_then(|w| w.active_window_id)
        .filter(there)
        .or(last.filter(there))
}

// ── scratch window ops ────────────────────────────────────────────────────────

/// The niri action for `ashd scratch hide|show [--id N]`, or the reason it cannot be done.
/// `fallback_focus`: the window to hide when niri reports no focused one (the panel itself
/// has the keyboard).
pub fn plan_scratch_window(op: ScratchOp, niri: &NiriState, fallback_focus: Option<u64>) -> Result<Action, String> {
    if !niri.connected {
        return Err("niri is not connected".into());
    }
    if !niri.workspaces.values().any(|w| w.is_hidden) {
        return Err(NO_HIDDEN_WORKSPACE.into());
    }
    let hidden = hidden_window_ids(niri);
    match op {
        ScratchOp::Hide | ScratchOp::HideWindow(_) => {
            let id = match op {
                ScratchOp::HideWindow(id) => {
                    if !niri.windows.contains_key(&id) {
                        return Err(format!("no window with id {id}"));
                    }
                    id
                }
                _ => niri
                    .focused_window()
                    .map(|w| w.id)
                    .or_else(|| fallback_focus.filter(|id| niri.windows.contains_key(id)))
                    .ok_or("no focused window to hide")?,
            };
            if hidden.contains(&id) {
                return Err(format!("window {id} is already hidden"));
            }
            Ok(Action::HideWindow { id: Some(id) })
        }
        ScratchOp::Show => {
            if hidden.is_empty() {
                Err("no hidden windows".into())
            } else {
                // niri's default: the most recently hidden one.
                Ok(Action::UnhideWindow { id: None })
            }
        }
        ScratchOp::ShowWindow(id) => {
            if hidden.contains(&id) {
                Ok(Action::UnhideWindow { id: Some(id) })
            } else {
                Err(format!("window {id} is not hidden"))
            }
        }
        ScratchOp::Toggle | ScratchOp::Open | ScratchOp::Close => Err("not a window operation".into()),
    }
}

// ── files ─────────────────────────────────────────────────────────────────────

/// The MIME type `wl-copy --type` gets for an image file.
pub fn image_mime(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        _ => "image/png",
    }
}

// ── clipboard ─────────────────────────────────────────────────────────────────

/// The row text: first line, or a description for images.
pub fn clip_text(e: &Entry) -> String {
    match (e.kind, e.image.as_ref()) {
        (Kind::Image, Some(i)) if i.width > 0 => format!("Image, {} × {}", i.width, i.height),
        (Kind::Image, _) => "Image".into(),
        (Kind::Colour, _) => e.colour.map(|c| c.hex()).unwrap_or_else(|| e.first_line()),
        _ => e.first_line(),
    }
}

// ── words ─────────────────────────────────────────────────────────────────────

/// `now` / `4 min` / `1 h` / `2 d` / `3 w`.
pub fn age_label(now_ms: u64, then_ms: u64) -> String {
    age_secs(now_ms.saturating_sub(then_ms) / 1000)
}

pub fn age_secs(s: u64) -> String {
    match s {
        0..=59 => "now".into(),
        60..=3599 => format!("{} min", s / 60),
        3600..=86_399 => format!("{} h", s / 3600),
        86_400..=604_799 => format!("{} d", s / 86_400),
        _ => format!("{} w", s / 604_800),
    }
}

/// `214K`, `8.1M`, `1.2G`; `12B` for a tiny one.
pub fn short_size(bytes: u64) -> String {
    const K: f64 = 1024.0;
    let b = bytes as f64;
    if b >= K * K * K {
        format!("{:.1}G", b / (K * K * K))
    } else if b.round() >= (K - 0.5) * K {
        format!("{:.1}M", b / (K * K))
    } else if b >= K {
        format!("{}K", (b / K).round() as u64)
    } else {
        format!("{bytes}B")
    }
}

/// The right end of a shelf row.
pub fn shelf_size(f: &ShelfFile) -> String {
    if f.is_dir { "folder".into() } else { short_size(f.bytes) }
}

/// `text` in at most `max` characters, the middle cut out (a path keeps its two ends).
pub fn middle_cut(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    let keep = max.saturating_sub(1);
    let head = keep / 3;
    let tail = keep - head;
    chars[..head].iter().chain(&['…']).chain(&chars[chars.len() - tail..]).collect()
}

// ── keyboard order ────────────────────────────────────────────────────────────

/// What the four sections show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lists {
    pub windows: Vec<HiddenWindow>,
    pub shelf: Vec<ShelfFile>,
    pub shots: Vec<ImageFile>,
    pub clips: Vec<Entry>,
}

/// The items Up / Down walk through, in display order.
pub fn items(lists: &Lists) -> Vec<ItemKey> {
    let windows = lists.windows.iter().map(|w| ItemKey::Window(w.id));
    let shelf = lists.shelf.iter().map(|f| ItemKey::Shelf(f.path.clone()));
    let shots = lists.shots.iter().map(|f| ItemKey::Shot(f.path.clone()));
    let clips = lists.clips.iter().map(|e| ItemKey::Clip(e.id));
    windows.chain(shelf).chain(shots).chain(clips).collect()
}

/// Where an arrow key goes from `current`: Up and Down take the row of screenshots as one row,
/// Left and Right walk inside it. `None`: the key does nothing here.
pub fn arrow(items: &[ItemKey], current: Option<usize>, key: &str) -> Option<usize> {
    let shot = |i: usize| matches!(items.get(i), Some(ItemKey::Shot(_)));
    match key {
        "up" | "down" => {
            let delta = if key == "down" { 1 } else { -1 };
            let mut next = step(items.len(), current, delta)?;
            if current.is_some_and(shot) {
                while shot(next) && Some(next) != current {
                    next = step(items.len(), Some(next), delta)?;
                }
            }
            // Into the row from below: its first picture, as from above.
            while shot(next) && next > 0 && shot(next - 1) && !current.is_some_and(shot) {
                next -= 1;
            }
            Some(next)
        }
        "left" => current.filter(|c| shot(*c) && *c > 0 && shot(*c - 1)).map(|c| c - 1),
        "right" => current.filter(|c| shot(*c) && shot(*c + 1)).map(|c| c + 1),
        _ => None,
    }
}

/// Move the selection by `delta` (wrapping); from no selection Down goes to the first item,
/// Up to the last.
pub fn step(len: usize, current: Option<usize>, delta: isize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match current {
        Some(c) => (c as isize + delta).rem_euclid(len as isize) as usize,
        None if delta >= 0 => 0,
        None => len - 1,
    })
}

#[cfg(test)]
mod tests {
    use ashd_niri::niri_ipc::Workspace;
    use ashd_svc_clipboard::ImageInfo;

    use super::*;

    fn ws(id: u64, idx: u8, name: Option<&str>, hidden: bool) -> Workspace {
        serde_json::from_value(serde_json::json!({
            "id": id, "idx": idx, "name": name, "output": "X", "is_urgent": false,
            "is_active": !hidden, "is_focused": id == 1, "active_window_id": null, "is_hidden": hidden
        }))
        .unwrap()
    }

    fn win(id: u64, workspace: u64, focused: bool, from: Option<u64>, title: &str, app: &str) -> Window {
        serde_json::from_value(serde_json::json!({
            "id": id, "title": title, "app_id": app, "pid": null, "workspace_id": workspace,
            "is_focused": focused, "is_floating": false, "is_urgent": false,
            "layout": {"pos_in_scrolling_layout": null, "tile_size": [1.0, 1.0], "window_size": [1, 1],
                       "tile_pos_in_workspace_view": null, "window_offset_in_tile": [0.0, 0.0]},
            "focus_timestamp": null, "hidden_from_workspace_id": from
        }))
        .unwrap()
    }

    fn niri(workspaces: Vec<Workspace>, windows: Vec<Window>) -> NiriState {
        NiriState {
            connected: true,
            workspaces: workspaces.into_iter().map(|w| (w.id, w)).collect(),
            windows: windows.into_iter().map(|w| (w.id, w)).collect(),
            ..NiriState::default()
        }
    }

    fn entry(id: u64, kind: Kind, preview: &str) -> Entry {
        Entry {
            id,
            kind,
            mime: "text/plain".into(),
            alt_mimes: Vec::new(),
            preview: preview.into(),
            truncated: false,
            lines: preview.lines().count().max(1) as u32,
            size: preview.len() as u64,
            copied_at: 1_000 * id,
            pinned: false,
            colour: None,
            image: None,
        }
    }

    fn p(op: ScratchOp, n: &NiriState, fb: Option<u64>) -> Result<String, String> {
        plan_scratch_window(op, n, fb).map(|a| serde_json::to_string(&a).unwrap())
    }

    #[test]
    fn hidden_windows_come_with_their_age() {
        let n = niri(
            // the fork: hidden scratch idx 0, visible ones by visual index
            vec![ws(9, 0, Some("scratch"), true), ws(5, 1, Some("web"), false), ws(1, 2, Some("code"), false)],
            vec![
                win(1, 1, true, None, "main", "kitty"),
                win(2, 9, false, Some(1), "btop", "btop"),
                win(3, 9, false, None, "", "foot"),
                win(4, 9, false, Some(77), "gone", "x"),
            ],
        );
        let now = Instant::now();
        let mut since = HashMap::new();
        since.insert(2, now - Duration::from_secs(120));
        since.insert(4, now - Duration::from_secs(5));
        let list = hidden_windows(&n, &[], &since, now);
        // 4 was hidden last, then 2, then the unknown 3.
        assert_eq!(list.iter().map(|w| w.id).collect::<Vec<_>>(), vec![4, 2, 3]);
        assert_eq!(list[1].age, Some(Duration::from_secs(120)));
        assert_eq!(list[2].title, "foot", "no title falls back to the app id");
        assert_eq!(list[2].age, None);
        assert_eq!(list[1].glyph, Icon::AppTaskMonitor, "the dock's glyph");
        // board Scratchpad: "kitty, 12 min ago"
        assert_eq!([list[1].sub(), list[0].sub(), list[2].sub()], ["btop, 2 min ago", "x, now", "foot"]);
        let named = HiddenWindow { app_name: Some("Spotify".into()), age: Some(Duration::from_secs(3700)), ..list[1].clone() };
        assert_eq!(named.sub(), "Spotify, 1 h ago");
    }

    #[test]
    fn tracking_when_windows_were_hidden() {
        let now = Instant::now();
        let mut since = HashMap::new();
        track_hidden(&mut since, &HashSet::from([1, 2]), true, now);
        assert!(since.is_empty(), "windows already hidden at the first snapshot have an unknown age");
        track_hidden(&mut since, &HashSet::from([1, 2, 3]), false, now);
        assert_eq!(since.len(), 3);
        track_hidden(&mut since, &HashSet::from([3]), false, now + Duration::from_secs(1));
        assert_eq!(since.keys().copied().collect::<Vec<_>>(), vec![3]);
    }

    #[test]
    fn scratch_window_plans() {
        let n = niri(
            vec![ws(1, 1, None, false), ws(9, 0, Some("scratch"), true)],
            vec![win(1, 1, true, None, "a", "a"), win(2, 1, false, None, "b", "b"), win(3, 9, false, Some(1), "c", "c")],
        );
        assert_eq!(p(ScratchOp::Hide, &n, None), Ok(r#"{"HideWindow":{"id":1}}"#.to_string()));
        assert_eq!(p(ScratchOp::HideWindow(2), &n, None), Ok(r#"{"HideWindow":{"id":2}}"#.to_string()));
        assert_eq!(p(ScratchOp::Show, &n, None), Ok(r#"{"UnhideWindow":{"id":null}}"#.to_string()));
        assert_eq!(p(ScratchOp::ShowWindow(3), &n, None), Ok(r#"{"UnhideWindow":{"id":3}}"#.to_string()));
        assert!(p(ScratchOp::HideWindow(3), &n, None).unwrap_err().contains("already hidden"));
        assert!(p(ScratchOp::HideWindow(8), &n, None).unwrap_err().contains("no window"));
        assert!(p(ScratchOp::ShowWindow(2), &n, None).unwrap_err().contains("not hidden"));
    }

    #[test]
    fn scratch_window_errors() {
        // No hidden workspace: stock niri / missing config.
        let n = niri(vec![ws(1, 1, None, false)], vec![win(1, 1, true, None, "a", "a")]);
        for op in [ScratchOp::Hide, ScratchOp::Show, ScratchOp::HideWindow(1), ScratchOp::ShowWindow(1)] {
            assert_eq!(p(op, &n, None), Err(NO_HIDDEN_WORKSPACE.to_string()), "{op:?}");
        }
        // Nothing focused: the panel's remembered window is used if it still exists.
        let n = niri(vec![ws(1, 1, None, false), ws(9, 0, None, true)], vec![win(1, 1, false, None, "a", "a")]);
        assert_eq!(p(ScratchOp::Hide, &n, None), Err("no focused window to hide".into()));
        assert_eq!(p(ScratchOp::Hide, &n, Some(1)), Ok(r#"{"HideWindow":{"id":1}}"#.to_string()));
        assert_eq!(p(ScratchOp::Hide, &n, Some(55)), Err("no focused window to hide".into()));
        assert_eq!(p(ScratchOp::Show, &n, None), Err("no hidden windows".into()));
        let mut off = n.clone();
        off.connected = false;
        assert_eq!(p(ScratchOp::Show, &off, None), Err("niri is not connected".into()));
    }

    #[test]
    fn the_window_in_focus_while_the_panel_has_the_keyboard() {
        let mut active = ws(1, 1, None, false);
        active.active_window_id = Some(2);
        let n = niri(
            vec![active, ws(9, 0, Some("scratch"), true)],
            vec![win(1, 1, false, None, "a", "a"), win(2, 1, false, None, "b", "b"), win(3, 9, false, Some(1), "c", "c")],
        );
        assert_eq!(window_in_focus(&n, Some(1)), Some(2), "the active one of the focused workspace");
        let mut n = n;
        n.workspaces.get_mut(&1).unwrap().active_window_id = None;
        assert_eq!(window_in_focus(&n, Some(1)), Some(1), "else the last one that had the keyboard");
        assert_eq!(window_in_focus(&n, Some(3)), None, "a window just hidden cannot be hidden again");
        assert_eq!(window_in_focus(&n, Some(77)), None);
    }

    #[test]
    fn mime_by_extension() {
        assert_eq!(image_mime(Path::new("/a/b.PNG")), "image/png");
        assert_eq!(image_mime(Path::new("/a/b.jpeg")), "image/jpeg");
        assert_eq!(image_mime(Path::new("/a/b.webp")), "image/webp");
        assert_eq!(image_mime(Path::new("/a/b")), "image/png");
    }

    fn shot(p: &str) -> ImageFile {
        ImageFile { path: p.into(), name: p.into(), modified_ms: 0, bytes: 0, thumb: None, dims: None }
    }

    fn lists() -> Lists {
        Lists {
            windows: vec![HiddenWindow {
                id: 4,
                title: "t".into(),
                app_id: "a".into(),
                app_name: None,
                glyph: Icon::Grid,
                age: None,
            }],
            shelf: vec![ShelfFile {
                path: "/s/a.pdf".into(),
                name: "a.pdf".into(),
                is_dir: false,
                bytes: 2048,
                added_ms: 0,
                thumb: None,
                dims: None,
            }],
            shots: vec![shot("/1.png"), shot("/2.png"), shot("/3.png")],
            clips: vec![entry(1, Kind::Text, "x"), entry(2, Kind::Text, "y")],
        }
    }

    #[test]
    fn keyboard_order() {
        assert_eq!(
            items(&lists()),
            vec![
                ItemKey::Window(4),
                ItemKey::Shelf("/s/a.pdf".into()),
                ItemKey::Shot("/1.png".into()),
                ItemKey::Shot("/2.png".into()),
                ItemKey::Shot("/3.png".into()),
                ItemKey::Clip(1),
                ItemKey::Clip(2)
            ]
        );
        assert!(items(&Lists::default()).is_empty());
    }

    #[test]
    fn arrows_walk_the_sections_and_wrap() {
        let items = items(&lists());
        let go = |from, key| arrow(&items, from, key);
        assert_eq!((go(None, "down"), go(None, "up")), (Some(0), Some(6)), "from nothing: the first or the last");
        assert_eq!((go(Some(6), "down"), go(Some(0), "up")), (Some(0), Some(6)), "wraps");
        assert_eq!(go(Some(1), "down"), Some(2), "into the row of screenshots");
        assert_eq!((go(Some(2), "right"), go(Some(3), "left")), (Some(3), Some(2)), "along it");
        assert_eq!((go(Some(4), "right"), go(Some(2), "left"), go(Some(0), "right")), (None, None, None), "not out of it");
        assert_eq!((go(Some(3), "down"), go(Some(3), "up")), (Some(5), Some(1)), "it is one row");
        assert_eq!(go(Some(5), "up"), Some(2), "from below: its first");
        assert_eq!(arrow(&[], None, "down"), None);
        let only: Vec<ItemKey> = items[2..5].to_vec();
        assert_eq!(arrow(&only, Some(1), "down"), Some(1), "nowhere else to go");
        assert_eq!(arrow(&only, None, "up"), Some(0));
    }

    #[test]
    fn steps_wrap() {
        assert_eq!((step(4, None, 1), step(4, None, -1)), (Some(0), Some(3)));
        assert_eq!((step(4, Some(3), 1), step(4, Some(0), -1)), (Some(0), Some(3)));
        assert_eq!(step(0, None, 1), None);
    }

    /// Board Scratchpad: "12 min ago", "1 h ago", "4 min", "214K", "8.1M".
    #[test]
    fn words_of_the_rows() {
        let ages = [30, 240, 7200, 200_000, 2_000_000].map(age_secs);
        assert_eq!(ages, ["now", "4 min", "2 h", "2 d", "3 w"]);
        assert_eq!(age_label(10_000, 20_000), "now", "a clock set back");
        assert_eq!([214 * 1024, 8_493_466, 10, 3 << 30].map(short_size), ["214K", "8.1M", "10B", "3.0G"]);
        assert_eq!(short_size(1024 * 1024 - 1), "1.0M", "never 1024K");
        let mut f = lists().shelf.remove(0);
        assert_eq!(shelf_size(&f), "2K");
        f.is_dir = true;
        assert_eq!(shelf_size(&f), "folder");
        let mut e = entry(1, Kind::Image, "");
        assert_eq!(clip_text(&e), "Image");
        e.image = Some(ImageInfo { width: 1920, height: 1080, path: "/c".into(), thumb: None });
        assert_eq!(clip_text(&e), "Image, 1920 × 1080");
        assert_eq!(middle_cut("/home/me/a.png", 20), "/home/me/a.png");
        let cut = middle_cut("/home/me/a/very/long/way/to/the/file.png", 20);
        assert_eq!((cut.chars().count(), cut.as_str()), (20, "/home/…/the/file.png"));
    }
}
