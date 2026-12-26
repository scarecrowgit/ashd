//! What the old view shows of today's lists, and in which words: cards of the hidden windows with
//! where they came from, the images (screenshots and copied ones together), the instant search over
//! all four lists, the old ages and sizes. The lists themselves are `crate::model`'s.

use std::{
    collections::HashMap,
    path::PathBuf,
    time::Instant,
};

use ashd_niri::NiriState;
use ashd_shell_core::apps::{app_for_app_id, app_glyph};
use ashd_svc_apps::App;
use ashd_svc_clipboard::{Entry, Kind};
use ashd_ui::Icon;

use crate::{
    images::ImageFile,
    model::{self, ItemKey},
    shelf::ShelfFile,
};

/// Images shown (clipboard images and screenshots together).
pub const MAX_IMAGES: usize = 12;
/// Clipboard rows rendered (the search still looks through the whole history).
pub const MAX_CLIPS: usize = 40;

/// A hidden window as its card shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub window: model::HiddenWindow,
    pub icon_path: Option<PathBuf>,
    /// Without an icon of its own.
    pub glyph: Icon,
    /// `02 code` — the workspace the window was hidden from, when it still exists.
    pub origin: Option<String>,
}

/// `02 code` / `02` for a workspace (the rail's naming).
pub fn workspace_label(idx: u8, name: Option<&str>) -> String {
    match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => format!("{idx:02} {n}"),
        None => format!("{idx:02}"),
    }
}

pub fn cards(niri: &NiriState, apps: &[App], since: &HashMap<u64, Instant>, now: Instant) -> Vec<Card> {
    model::hidden_windows(niri, apps, since, now)
        .into_iter()
        .map(|window| {
            let app = app_for_app_id(apps, &window.app_id);
            let origin = niri
                .windows
                .get(&window.id)
                .and_then(|w| w.hidden_from_workspace_id)
                .and_then(|id| niri.desk(id).or_else(|| niri.workspaces.get(&id)))
                .map(|ws| {
                    let n = niri.visible_number(ws.id).map_or(ws.idx.max(1), |n| n.min(u8::MAX as usize) as u8);
                    workspace_label(n, ws.name.as_deref())
                });
            Card {
                icon_path: app.and_then(|a| a.icon_path.clone()),
                glyph: app_glyph(app, &window.app_id),
                origin,
                window,
            }
        })
        .collect()
}

// ── images ────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct ImageItem {
    pub key: ItemKey,
    pub name: String,
    /// The original (preview, open).
    pub path: PathBuf,
    /// What the 96×60 grid cell shows.
    pub thumb: PathBuf,
    pub dims: Option<(u32, u32)>,
    pub bytes: u64,
    /// Unix milliseconds (copy time / file mtime).
    pub at_ms: u64,
}

/// Clipboard images and screenshots, newest first, at most `cap`.
pub fn merge_images(clips: &[Entry], files: &[ImageFile], cap: usize) -> Vec<ImageItem> {
    let mut out: Vec<ImageItem> = clips
        .iter()
        .filter(|e| e.kind == Kind::Image)
        .filter_map(|e| {
            let info = e.image.as_ref()?;
            Some(ImageItem {
                key: ItemKey::ClipImage(e.id),
                name: format!("clip {}", clock_label(e.copied_at)),
                path: info.path.clone(),
                thumb: info.thumb.clone().unwrap_or_else(|| info.path.clone()),
                dims: (info.width > 0).then_some((info.width, info.height)),
                bytes: e.size,
                at_ms: e.copied_at,
            })
        })
        .chain(files.iter().map(|f| ImageItem {
            key: ItemKey::Shot(f.path.clone()),
            name: f.name.clone(),
            path: f.path.clone(),
            thumb: f.thumb.clone().unwrap_or_else(|| f.path.clone()),
            dims: f.dims,
            bytes: f.bytes,
            at_ms: f.modified_ms,
        }))
        .collect();
    out.sort_by(|a, b| b.at_ms.cmp(&a.at_ms).then_with(|| a.name.cmp(&b.name)));
    out.truncate(cap);
    out
}

/// `1920×1080 · 412 KB` (either part may be missing).
pub fn image_meta(item: &ImageItem) -> String {
    let dims = item.dims.map(|(w, h)| format!("{w}×{h}"));
    let size = (item.bytes > 0).then(|| human_size(item.bytes));
    [dims, size].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

// ── clipboard ─────────────────────────────────────────────────────────────────

/// The row text: first line, or a description for images.
pub fn clip_text(e: &Entry) -> String {
    match (e.kind, e.image.as_ref()) {
        (Kind::Image, Some(i)) if i.width > 0 => format!("{} · {}×{} · {}", e.mime, i.width, i.height, human_size(e.size)),
        (Kind::Image, _) => format!("{} · {}", e.mime, human_size(e.size)),
        (Kind::Colour, _) => e.colour.map(|c| c.hex()).unwrap_or_else(|| e.first_line()),
        _ => e.first_line(),
    }
}

/// `now` / `5m` / `3h` / `2d` / `6w`.
pub fn age_label(now_ms: u64, then_ms: u64) -> String {
    age_secs(now_ms.saturating_sub(then_ms) / 1000)
}

pub fn age_secs(s: u64) -> String {
    match s {
        0..=59 => "now".into(),
        60..=3599 => format!("{}m", s / 60),
        3600..=86_399 => format!("{}h", s / 3600),
        86_400..=604_799 => format!("{}d", s / 86_400),
        _ => format!("{}w", s / 604_800),
    }
}

/// `4 KB`-style sizes.
pub fn human_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else if b >= KB {
        format!("{} KB", (b / KB).round() as u64)
    } else {
        format!("{bytes} B")
    }
}

/// `14:51` in local time.
pub fn clock_label(ms: u64) -> String {
    use chrono::{Local, TimeZone as _};
    Local.timestamp_millis_opt(ms as i64).single().map(|t| t.format("%H:%M").to_string()).unwrap_or_default()
}

// ── search ────────────────────────────────────────────────────────────────────

/// Every whitespace-separated term of `query` occurs in `haystack`, ignoring case. An
/// empty query matches everything. Instant: no scoring, no animation.
pub fn matches(query: &str, haystack: &str) -> bool {
    let hay = haystack.to_lowercase();
    query.split_whitespace().all(|term| hay.contains(&term.to_lowercase()))
}

fn window_haystack(c: &Card) -> String {
    let w = &c.window;
    format!("{} {} {} {}", w.title, w.app_id, w.app_name.as_deref().unwrap_or(""), c.origin.as_deref().unwrap_or(""))
}

fn shelf_haystack(f: &ShelfFile) -> String {
    let kind = if f.is_dir { "folder" } else if crate::images::is_image(&f.path) { "image file" } else { "file" };
    format!("{} {kind} {}", f.name, f.path.parent().map(|p| p.display().to_string()).unwrap_or_default())
}

/// `1920×1080 · 412 KB` / `412 KB` / `folder` — a shelf row's trailing text.
pub fn shelf_meta(f: &ShelfFile) -> String {
    if f.is_dir {
        return "folder".into();
    }
    let dims = f.dims.map(|(w, h)| format!("{w}×{h}"));
    [dims, Some(human_size(f.bytes))].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn image_haystack(i: &ImageItem) -> String {
    format!("{} image {}", i.name, image_meta(i))
}

fn clip_haystack(e: &Entry) -> String {
    let head: String = e.preview.chars().take(1024).collect();
    format!("{} {} {}", head, e.kind.label(), e.mime)
}

/// The four lists after the search.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lists {
    pub windows: Vec<Card>,
    pub shelf: Vec<ShelfFile>,
    pub images: Vec<ImageItem>,
    pub clips: Vec<Entry>,
    /// Totals before the search.
    pub total_windows: usize,
    pub total_shelf: usize,
    pub total_images: usize,
    pub total_clips: usize,
}

/// Filter all four lists by `query`.
pub fn filter(query: &str, windows: Vec<Card>, shelf: Vec<ShelfFile>, images: Vec<ImageItem>, clips: &[Entry]) -> Lists {
    let (total_windows, total_shelf, total_images, total_clips) = (windows.len(), shelf.len(), images.len(), clips.len());
    Lists {
        windows: windows.into_iter().filter(|w| matches(query, &window_haystack(w))).collect(),
        shelf: shelf.into_iter().filter(|f| matches(query, &shelf_haystack(f))).collect(),
        images: images.into_iter().filter(|i| matches(query, &image_haystack(i))).collect(),
        clips: clips.iter().filter(|e| matches(query, &clip_haystack(e))).take(MAX_CLIPS).cloned().collect(),
        total_windows,
        total_shelf,
        total_images,
        total_clips,
    }
}

// ── keyboard order ────────────────────────────────────────────────────────────

/// The items Up / Down walk through, in display order.
pub fn items(lists: &Lists) -> Vec<ItemKey> {
    let windows = lists.windows.iter().map(|w| ItemKey::Window(w.window.id));
    let shelf = lists.shelf.iter().map(|f| ItemKey::Shelf(f.path.clone()));
    let images = lists.images.iter().map(|i| i.key.clone());
    let clips = lists.clips.iter().map(|e| ItemKey::Clip(e.id));
    windows.chain(shelf).chain(images).chain(clips).collect()
}

/// Index of the selection in `items`: the chosen item if it is still there; otherwise the first
/// item while a search is running.
pub fn selection(items: &[ItemKey], chosen: Option<&ItemKey>, searching: bool) -> Option<usize> {
    chosen.and_then(|k| items.iter().position(|i| i == k)).or_else(|| (searching && !items.is_empty()).then_some(0))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ashd_niri::niri_ipc::{Window, Workspace};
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

    #[test]
    fn hidden_windows_come_with_origin_and_age() {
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
        let list = cards(&n, &[], &since, now);
        // 4 was hidden last, then 2, then the unknown 3.
        assert_eq!(list.iter().map(|w| w.window.id).collect::<Vec<_>>(), vec![4, 2, 3]);
        assert_eq!(list[1].origin.as_deref(), Some("02 code"));
        assert_eq!(list[0].origin, None, "the origin workspace is gone");
    }

    #[test]
    fn images_merge_newest_first_and_capped() {
        let mut clip = entry(5, Kind::Image, "");
        clip.mime = "image/png".into();
        clip.size = 412 * 1024;
        clip.image = Some(ImageInfo { width: 1920, height: 1080, path: "/c/5.png".into(), thumb: Some("/c/5.thumb.png".into()) });
        let files = vec![
            ImageFile { path: "/p/a.png".into(), name: "a.png".into(), modified_ms: 9_000, bytes: 10, thumb: None, dims: None },
            ImageFile { path: "/p/b.png".into(), name: "b.png".into(), modified_ms: 1_000, bytes: 10, thumb: Some("/t/b.png".into()), dims: Some((4, 3)) },
        ];
        let items = merge_images(&[clip.clone(), entry(6, Kind::Text, "x")], &files, 12);
        assert_eq!(items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().len(), 3);
        assert_eq!(items[0].name, "a.png");
        assert_eq!(items[1].key, ItemKey::ClipImage(5));
        assert_eq!(items[1].thumb, PathBuf::from("/c/5.thumb.png"));
        assert_eq!(items[0].thumb, PathBuf::from("/p/a.png"), "no thumbnail yet: the file itself");
        assert_eq!(image_meta(&items[1]), "1920×1080 · 412 KB");
        assert_eq!(merge_images(&[clip], &files, 1).len(), 1);
    }

    #[test]
    fn search_is_instant_and_forgiving() {
        assert!(matches("", "anything"));
        assert!(matches("BTOP", "x btop y"));
        assert!(matches("code btop", "from 02 code · btop"));
        assert!(!matches("code zzz", "from 02 code · btop"));
    }

    #[test]
    fn filter_counts() {
        let clips = vec![entry(3, Kind::Text, "newest"), entry(2, Kind::Link, "https://a.b"), entry(1, Kind::Text, "note")];
        let all = filter("", Vec::new(), Vec::new(), Vec::new(), &clips);
        assert_eq!(all.clips.iter().map(|e| e.id).collect::<Vec<_>>(), vec![3, 2, 1]);
        let q = filter("link", Vec::new(), Vec::new(), Vec::new(), &clips);
        assert_eq!(q.clips.iter().map(|e| e.id).collect::<Vec<_>>(), vec![2], "the kind is searchable");
        assert_eq!((q.total_clips, q.clips.len()), (3, 1));
    }

    #[test]
    fn keyboard_order_and_selection() {
        let pdf = ShelfFile { path: "/s/a.pdf".into(), name: "a.pdf".into(), is_dir: false, bytes: 2048, added_ms: 0, thumb: None, dims: None };
        let image = ImageItem {
            key: ItemKey::ClipImage(7),
            name: "n".into(),
            path: "/p".into(),
            thumb: "/p".into(),
            dims: None,
            bytes: 0,
            at_ms: 0,
        };
        let clips = [entry(7, Kind::Image, ""), entry(2, Kind::Text, "y")];
        let lists = filter("", Vec::new(), vec![pdf.clone()], vec![image], &clips);
        let all = items(&lists);
        // A copied image stands in both places, each with a selection of its own.
        assert_eq!(all, vec![ItemKey::Shelf("/s/a.pdf".into()), ItemKey::ClipImage(7), ItemKey::Clip(7), ItemKey::Clip(2)]);
        assert_eq!(shelf_meta(&pdf), "2 KB");
        assert_eq!(filter("pdf", Vec::new(), vec![pdf.clone()], Vec::new(), &[]).shelf.len(), 1);
        assert_eq!(filter("zzz", Vec::new(), vec![pdf], Vec::new(), &[]).shelf.len(), 0);
        assert_eq!(selection(&all, Some(&ItemKey::Clip(2)), false), Some(3));
        assert_eq!(selection(&all, Some(&ItemKey::Clip(99)), false), None);
        assert_eq!(selection(&all, None, true), Some(0), "a search chooses the first match");
        assert_eq!(selection(&[], None, true), None);
    }

    #[test]
    fn labels() {
        assert_eq!(workspace_label(2, Some("code")), "02 code");
        assert_eq!(workspace_label(11, None), "11");
        assert_eq!(workspace_label(1, Some("  ")), "01");
        assert_eq!([30, 120, 7200, 200_000].map(age_secs), ["now", "2m", "2h", "2d"]);
        assert_eq!(human_size(412 * 1024), "412 KB");
        assert_eq!(human_size(10), "10 B");
    }
}
