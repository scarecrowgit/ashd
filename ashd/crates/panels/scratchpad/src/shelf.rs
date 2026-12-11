//! The shelf: files dropped on the panel (from a file manager, a browser, …), kept **by
//! reference** in `<state dir>/scratch-shelf.json`, newest first, until removed with the
//! cross or until the file is gone. Each one can be dragged back out into any application.
//! Blocking (disk, image decoding): the panel calls [`resolve`] and [`save`] off the main
//! thread.
//!
//! ```json
//! { "files": [{ "path": "/home/me/report.pdf", "added_ms": 1763290000000 }] }
//! ```

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use serde::{Deserialize, Serialize};

use crate::images;

/// `<state dir>/scratch-shelf.json`.
pub const FILE_NAME: &str = "scratch-shelf.json";
/// Files kept; dropping more forgets the oldest.
pub const MAX_SHELF: usize = 24;
/// Images above this are listed but not decoded.
const MAX_DECODE_BYTES: u64 = 64 * 1024 * 1024;

pub fn path() -> PathBuf {
    ashd_tokens::state::state_dir().join(FILE_NAME)
}

/// One remembered file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stored {
    pub path: PathBuf,
    /// Unix milliseconds of the drop.
    #[serde(default)]
    pub added_ms: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    files: Vec<Stored>,
}

/// The stored list; a missing or unreadable file is an empty shelf.
pub fn load(path: &Path) -> Vec<Stored> {
    fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<File>(&t).ok())
        .map(|f| f.files)
        .unwrap_or_default()
}

/// Write the list atomically (a watcher never sees half a file).
pub fn save(path: &Path, files: &[Stored]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(&File { files: files.to_vec() }).map_err(io::Error::other)?;
    ashd_tokens::state::write_atomic(path, &json)
}

/// Put dropped paths on top of the shelf (a path already there moves up), keeping at most
/// [`MAX_SHELF`]. Relative paths are ignored. Returns how many paths were taken.
pub fn add(shelf: &mut Vec<Stored>, dropped: &[PathBuf], now_ms: u64) -> usize {
    let mut taken = 0;
    for p in dropped.iter().rev().filter(|p| p.is_absolute()) {
        shelf.retain(|s| s.path != *p);
        shelf.insert(0, Stored { path: p.clone(), added_ms: now_ms });
        taken += 1;
    }
    shelf.truncate(MAX_SHELF);
    taken
}

/// Forget one path. Returns whether it was there.
pub fn remove(shelf: &mut Vec<Stored>, path: &Path) -> bool {
    let before = shelf.len();
    shelf.retain(|s| s.path != path);
    shelf.len() != before
}

/// A shelf entry as the panel draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct ShelfFile {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub bytes: u64,
    pub added_ms: u64,
    /// Images: the cached thumbnail.
    pub thumb: Option<PathBuf>,
    pub dims: Option<(u32, u32)>,
}

impl ShelfFile {
    pub fn is_image(&self) -> bool {
        !self.is_dir && images::is_image(&self.path)
    }
}

/// Stat every stored path (and thumbnail the images): the files that still exist, and the
/// stored list without the ones that are gone.
pub fn resolve(stored: &[Stored], cache: &Path) -> (Vec<ShelfFile>, Vec<Stored>) {
    let _ = fs::create_dir_all(cache);
    let mut files = Vec::new();
    let mut kept = Vec::new();
    for s in stored {
        let Ok(meta) = fs::metadata(&s.path) else { continue };
        kept.push(s.clone());
        let name = s
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| s.path.display().to_string());
        let is_dir = meta.is_dir();
        let bytes = if is_dir { 0 } else { meta.len() };
        let (thumb, dims) = if !is_dir && images::is_image(&s.path) && bytes <= MAX_DECODE_BYTES {
            let modified_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let dst = images::thumb_path(cache, &s.path, modified_ms, bytes);
            if dst.is_file() {
                (Some(dst), image::image_dimensions(&s.path).ok())
            } else {
                match images::make_thumb(&s.path, &dst) {
                    Some(dims) => (Some(dst), Some(dims)),
                    None => (None, None),
                }
            }
        } else {
            (None, None)
        };
        files.push(ShelfFile { path: s.path.clone(), name, is_dir, bytes, added_ms: s.added_ms, thumb, dims });
    }
    (files, kept)
}

/// `file:///a%20b` — a `text/uri-list` line for a path (RFC 8089, percent-encoded bytes).
pub fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt as _;
    let mut out = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~!$&'()*+,;=:@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(p: &str, ms: u64) -> Stored {
        Stored { path: p.into(), added_ms: ms }
    }

    #[test]
    fn adding_puts_new_files_on_top_once() {
        let mut shelf = vec![s("/a", 1), s("/b", 2)];
        let n = add(&mut shelf, &["/c".into(), "/a".into(), "rel".into()], 9);
        assert_eq!(n, 2, "a relative path is not taken");
        assert_eq!(shelf, vec![s("/c", 9), s("/a", 9), s("/b", 2)], "drop order kept, /a moved up");
        let many: Vec<PathBuf> = (0..40).map(|i| PathBuf::from(format!("/f{i}"))).collect();
        add(&mut shelf, &many, 10);
        assert_eq!(shelf.len(), MAX_SHELF);
        assert_eq!(shelf[0].path, PathBuf::from("/f0"));
        assert!(remove(&mut shelf, Path::new("/f0")));
        assert!(!remove(&mut shelf, Path::new("/f0")));
    }

    #[test]
    fn save_load_and_resolve_drop_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("state/scratch-shelf.json");
        assert!(load(&file).is_empty(), "no file: empty shelf");
        let png = dir.path().join("shot one.png");
        image::RgbaImage::from_pixel(40, 20, image::Rgba([1, 2, 3, 255])).save(&png).unwrap();
        let txt = dir.path().join("notes.txt");
        fs::write(&txt, b"hello").unwrap();
        let stored = vec![
            Stored { path: png.clone(), added_ms: 3 },
            Stored { path: dir.path().join("gone.pdf"), added_ms: 2 },
            Stored { path: txt.clone(), added_ms: 1 },
            Stored { path: dir.path().to_path_buf(), added_ms: 0 },
        ];
        save(&file, &stored).unwrap();
        assert_eq!(load(&file), stored);
        let (files, kept) = resolve(&load(&file), &dir.path().join("cache"));
        assert_eq!(kept.len(), 3, "the missing file is forgotten");
        assert_eq!(files[0].name, "shot one.png");
        assert!(files[0].is_image() && files[0].thumb.is_some());
        assert_eq!(files[0].dims, Some((40, 20)));
        assert_eq!((files[1].bytes, files[1].is_image()), (5, false));
        assert!(files[2].is_dir && !files[2].is_image());
        fs::write(&file, "{ not json").unwrap();
        assert!(load(&file).is_empty(), "a broken file is an empty shelf");
    }

    #[test]
    fn uris_are_percent_encoded() {
        assert_eq!(file_uri(Path::new("/home/me/a b/ü.png")), "file:///home/me/a%20b/%C3%BC.png");
        assert_eq!(file_uri(Path::new("/x/100%.txt")), "file:///x/100%25.txt");
    }
}
