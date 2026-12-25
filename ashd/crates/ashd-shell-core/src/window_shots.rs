//! Window pictures: one window at a time rendered by niri into a PNG, decoded and scaled for
//! the panels that show what a window looks like (the dock's preview cards, the canvas map's tiles).
//!
//! niri renders one window on its own: `ScreenshotWindow { id }` with the ashd fork fields
//! `copy_to_clipboard: false, notify: false` (the screenshot panel's "Window" capture uses the
//! same action for the focused window). It works for windows on any workspace (niri renders the
//! window's last buffers, not the screen). The caller waits for the file on a background thread
//! ([`load`]), which decodes it, scales it to fit a box at the device scale and deletes it;
//! [`Thumbs`] keeps the picture per window.
//!
//! Take pictures one window at a time (niri renders and reads back on its main thread, the PNG
//! encoding runs on a thread of its own) and retake them every [`REFRESH`] while they are on
//! screen: "live" means a picture at most that old, not a video stream (niri has no per-window
//! stream the shell could read without a screencast portal session).

use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use ashd_niri::niri_ipc::Action;
use gpui::RenderImage;

/// A picture older than this is taken again while it is on screen.
pub const REFRESH: Duration = Duration::from_secs(2);
/// How long to wait for niri to write a picture.
const TIMEOUT: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(25);

/// The pictures of the windows, and the queue of windows waiting for one.
#[derive(Default)]
pub struct Thumbs {
    shots: HashMap<u64, Shot>,
    queue: VecDeque<u64>,
    busy: bool,
}

struct Shot {
    /// `None`: niri could not render it (keep trying, but not more often than [`REFRESH`]).
    image: Option<Arc<RenderImage>>,
    taken: Instant,
}

impl Thumbs {
    /// The picture of window `id`, if one was taken.
    pub fn image(&self, id: u64) -> Option<Arc<RenderImage>> {
        self.shots.get(&id).and_then(|s| s.image.clone())
    }

    /// Queue the windows of `ids` whose picture is missing or older than [`REFRESH`].
    pub fn want(&mut self, ids: impl IntoIterator<Item = u64>, now: Instant) {
        for id in ids {
            let fresh = self.shots.get(&id).is_some_and(|s| now.saturating_duration_since(s.taken) < REFRESH);
            if !fresh && !self.queue.contains(&id) {
                self.queue.push_back(id);
            }
        }
    }

    /// The next window to take a picture of, unless one is being taken now.
    pub fn start_next(&mut self) -> Option<u64> {
        if self.busy {
            return None;
        }
        let id = self.queue.pop_front()?;
        self.busy = true;
        Some(id)
    }

    /// A picture of `id` arrived (or failed: `None`). Returns the picture it replaces.
    pub fn finish(&mut self, id: u64, image: Option<Arc<RenderImage>>, now: Instant) -> Option<Arc<RenderImage>> {
        self.busy = false;
        let old = self.shots.remove(&id).and_then(|s| s.image);
        // a failure keeps the last good picture
        let (image, replaced) = match image {
            Some(i) => (Some(i), old),
            None => (old, None),
        };
        self.shots.insert(id, Shot { image, taken: now });
        replaced
    }

    /// Forget windows that are gone; returns their pictures.
    pub fn retain(&mut self, alive: impl Fn(u64) -> bool) -> Vec<Arc<RenderImage>> {
        self.queue.retain(|id| alive(*id));
        let gone: Vec<u64> = self.shots.keys().copied().filter(|id| !alive(*id)).collect();
        gone.into_iter().filter_map(|id| self.shots.remove(&id).and_then(|s| s.image)).collect()
    }

    /// Drop the queue (the panel closed); a picture being taken still arrives.
    pub fn cancel(&mut self) {
        self.queue.clear();
    }
}

/// File name prefix of the pictures in [`dir`].
const PREFIX: &str = "win-shot-";

/// `<runtime dir>/ashd` (next to the shell socket).
fn dir() -> PathBuf {
    ashd_ipc::socket_path().parent().map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir)
}

/// A fresh path for niri to write a picture to, and the action that writes it.
pub fn request(id: u64) -> (PathBuf, Action) {
    static N: AtomicU64 = AtomicU64::new(0);
    let path = dir().join(format!("{PREFIX}{}-{}.png", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let action = Action::ScreenshotWindow {
        id: Some(id),
        write_to_disk: true,
        show_pointer: false,
        path: Some(path.to_string_lossy().into_owned()),
        copy_to_clipboard: false,
        notify: false,
    };
    (path, action)
}

/// Blocking: make the directory and remove pictures a cancelled wait left behind.
pub fn prepare() {
    let dir = dir();
    let _ = std::fs::create_dir_all(&dir);
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if !((name.starts_with(PREFIX) || name.starts_with("dock-thumb-")) && name.ends_with(".png")) {
            continue;
        }
        let age = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
        if age.is_some_and(|a| a > Duration::from_secs(60)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Blocking: wait for niri to finish writing `path` (from a thread, not atomically: a
/// half-written file fails to decode and is retried), decode it, scale it to fit `max`
/// device pixels (aspect kept), delete the file.
pub fn load(path: &Path, max: (u32, u32)) -> Option<Arc<RenderImage>> {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if path.exists()
            && let Ok(img) = image::open(path)
        {
            let _ = std::fs::remove_file(path);
            return Some(to_render_image(img, max));
        }
        if Instant::now() >= deadline {
            let _ = std::fs::remove_file(path);
            return None;
        }
        std::thread::sleep(POLL);
    }
}

/// `img` reduced to fit `max` (never enlarged), as the BGRA frame GPUI draws.
fn to_render_image(img: image::DynamicImage, max: (u32, u32)) -> Arc<RenderImage> {
    let (w, h) = fit((img.width(), img.height()), max);
    let mut rgba = if (w, h) == (img.width(), img.height()) { img.into_rgba8() } else { img.thumbnail_exact(w, h).into_rgba8() };
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]))
}

/// The largest size with the aspect of `src` inside `max` (at most `src`, at least 1×1).
pub fn fit(src: (u32, u32), max: (u32, u32)) -> (u32, u32) {
    let (sw, sh) = (src.0.max(1) as f64, src.1.max(1) as f64);
    let s = (max.0 as f64 / sw).min(max.1 as f64 / sh).min(1.0);
    (((sw * s).round() as u32).max(1), ((sh * s).round() as u32).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_fit_the_box_and_keep_their_aspect() {
        assert_eq!(fit((1920, 1080), (440, 276)), (440, 248));
        assert_eq!(fit((800, 1600), (440, 276)), (138, 276));
        assert_eq!(fit((100, 50), (440, 276)), (100, 50), "never enlarged");
        assert_eq!(fit((0, 0), (10, 10)), (1, 1));
    }

    #[test]
    fn the_queue_takes_one_window_at_a_time_and_skips_fresh_pictures() {
        let mut t = Thumbs::default();
        let now = Instant::now();
        t.want([1, 2, 1], now);
        assert_eq!(t.start_next(), Some(1));
        assert_eq!(t.start_next(), None, "one at a time");
        let img = Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(1, 1))]));
        assert!(t.finish(1, Some(img.clone()), now).is_none());
        assert!(t.image(1).is_some());
        // fresh: not queued again; stale: queued
        t.want([1], now);
        assert_eq!(t.start_next(), Some(2));
        assert!(t.finish(2, None, now).is_none());
        assert!(t.image(2).is_none());
        t.want([1], now + REFRESH);
        assert_eq!(t.start_next(), Some(1));
        // a failed retake keeps the old picture
        assert!(t.finish(1, None, now + REFRESH).is_none());
        assert!(t.image(1).is_some());
        // a window that is gone gives its picture back
        assert_eq!(t.retain(|id| id != 1).len(), 1);
        assert!(t.image(1).is_none());
    }
}
