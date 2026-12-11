//! Album art on disk. `file://` URLs are used as they are; `http(s)` URLs (Spotify, browsers)
//! are downloaded once with `curl` into `$XDG_CACHE_HOME/ashd/mpris-art/` (keyed by the URL)
//! and used from there. No HTTP client in the workspace: `curl` is part of the base system.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use crate::parse::art_path_from_url;

/// Files above this are not downloaded (a cover is a few hundred KB).
const MAX_BYTES: &str = "20M";
const TIMEOUT: Duration = Duration::from_secs(15);

/// `$XDG_CACHE_HOME/ashd/mpris-art` (else `~/.cache/…`, else the temp dir).
pub fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("ashd/mpris-art")
}

/// An `http://` / `https://` URL (the only remote kind fetched).
pub fn is_remote(url: &str) -> bool {
    let u = url.trim();
    u.starts_with("https://") || u.starts_with("http://")
}

/// FNV-1a, a stable cache key.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Where the download of `url` lives in `dir`.
pub fn cached_path(dir: &Path, url: &str) -> PathBuf {
    dir.join(format!("{:016x}.img", fnv(url.trim().as_bytes())))
}

/// The local file for an art URL, if there is one now: the `file://` path, or the cached
/// download of an `http(s)` URL.
pub fn resolve(dir: &Path, url: &str) -> Option<PathBuf> {
    let path = if is_remote(url) { cached_path(dir, url) } else { art_path_from_url(url)? };
    path.is_file().then_some(path)
}

/// Download `url` into the cache (atomically: a half-written file is never seen). `true` when
/// the file is there afterwards.
pub async fn fetch(dir: &Path, url: &str) -> bool {
    if !is_remote(url) {
        return false;
    }
    let dst = cached_path(dir, url);
    if dst.is_file() {
        return true;
    }
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let tmp = dst.with_extension(format!("part{}", std::process::id()));
    let run = smol::process::Command::new("curl")
        .args(["-fsSL", "--proto", "=http,https", "--proto-redir", "=http,https", "--max-filesize", MAX_BYTES])
        .arg("--max-time")
        .arg(TIMEOUT.as_secs().to_string())
        .arg("-o")
        .arg(&tmp)
        .arg(url.trim())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    let ok = matches!(run.await, Ok(s) if s.success()) && std::fs::metadata(&tmp).is_ok_and(|m| m.len() > 0);
    if ok && std::fs::rename(&tmp, &dst).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    tracing::debug!("mpris: could not fetch the art {url}");
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_and_cached_paths() {
        let dir = std::env::temp_dir().join(format!("ashd-art-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let url = "https://i.scdn.co/image/ab67616d0000b273";
        assert!(is_remote(url) && is_remote(" http://x/y") && !is_remote("file:///a.png"));
        assert_eq!(cached_path(&dir, url), cached_path(&dir, &format!(" {url} ")), "trimmed");
        assert_ne!(cached_path(&dir, url), cached_path(&dir, "https://i.scdn.co/image/other"));
        assert_eq!(resolve(&dir, url), None, "not downloaded yet");
        std::fs::write(cached_path(&dir, url), b"img").unwrap();
        assert_eq!(resolve(&dir, url), Some(cached_path(&dir, url)));
        let local = dir.join("c.png");
        std::fs::write(&local, b"png").unwrap();
        assert_eq!(resolve(&dir, &format!("file://{}", local.display())), Some(local));
        assert_eq!(resolve(&dir, "file:///nope/c.png"), None);
        assert_eq!(resolve(&dir, "ftp://x/y"), None);
        assert!(!smol::block_on(fetch(&dir, "file:///etc/hostname")), "only http(s) is fetched");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
