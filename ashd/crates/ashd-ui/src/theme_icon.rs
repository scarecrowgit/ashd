//! Colour application icons (freedesktop icon theme files) rasterised for the device pixels
//! they are drawn at.
//!
//! GPUI's `img(path)` draws an SVG at its intrinsic size × 2 and a PNG at its file size, and
//! the GPU then scales that texture to the box with a single bilinear tap (no mipmaps): a
//! 64 px PNG or a 256 px SVG drawn at 20 px skips most of its source pixels and comes out
//! jagged. [`theme_icon`] instead
//! - picks the theme's best file for the device size: the exact `NxN` variant (often drawn
//!   for that size), else the theme's `scalable` SVG, else the smallest raster of at least
//!   twice the size (a filtered reduction keeps its detail; a 1.2× one only blurs), else the
//!   largest one;
//! - renders an SVG straight at the device size;
//! - decodes a raster and resamples it to the device size with a Lanczos-3 filter (support
//!   scaled to the reduction) on premultiplied pixels;
//! - hands GPUI an image of exactly the device size, which it draws 1:1.
//!
//! Work runs once per (file, device size) on the background executor and is cached for the
//! process; the image appears on the next frame (as GPUI's own loader does). A scale change
//! is a new device size; theme switches do not touch colour icons.

use std::{
    collections::HashMap,
    fmt::Write as _,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

use gpui::{
    DevicePixels, Img, ImageCacheError, ImageSource, ObjectFit, RenderImage, SharedString, StyledImage as _, SvgRenderer,
    SvgSize, img, prelude::*, px, size,
};

/// The icon file `path` drawn at `size` px (aspect preserved, centred).
pub fn theme_icon(path: impl AsRef<Path>, size: f32) -> Img {
    let path: Arc<Path> = Arc::from(path.as_ref());
    img(ImageSource::Custom(Arc::new(move |window, cx| {
        let n = (size * window.scale_factor()).round().max(1.0) as u32;
        load(path.clone(), n, cx)
    })))
    .size(px(size))
    .flex_none()
    .object_fit(ObjectFit::Contain)
}

type Rendered = Result<Arc<RenderImage>, SharedString>;

enum Slot {
    Pending,
    Ready(Rendered),
}

static CACHE: LazyLock<Mutex<HashMap<(Arc<Path>, u32), Slot>>> = LazyLock::new(Default::default);

fn cache() -> std::sync::MutexGuard<'static, HashMap<(Arc<Path>, u32), Slot>> {
    CACHE.lock().unwrap_or_else(|e| e.into_inner())
}

fn load(path: Arc<Path>, n: u32, cx: &mut gpui::App) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
    let key = (path, n);
    {
        let mut cache = cache();
        match cache.get(&key) {
            Some(Slot::Ready(r)) => return Some(r.clone().map_err(ImageCacheError::Asset)),
            Some(Slot::Pending) => return None,
            None => {}
        }
        cache.insert(key.clone(), Slot::Pending);
    }
    let renderer = cx.svg_renderer();
    let job = key.clone();
    let task = cx.background_executor().spawn(async move { render(&renderer, &job.0, job.1) });
    cx.spawn(async move |cx| {
        let rendered = task.await;
        cache().insert(key, Slot::Ready(rendered));
        cx.update(|cx| cx.refresh_windows());
    })
    .detach();
    None
}

fn render(renderer: &SvgRenderer, path: &Path, n: u32) -> Rendered {
    let file = best_variant(path, n);
    let bytes = std::fs::read(&file).map_err(|e| SharedString::from(format!("{}: {e}", file.display())))?;
    let err = |what: &str| SharedString::from(format!("{}: {what}", file.display()));
    if is_svg(&file, &bytes) {
        return render_svg(renderer, &bytes, n).ok_or_else(|| err("bad SVG"));
    }
    let mime = match file.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        _ => "image/png",
    };
    // decode at the file's own size, then resample here
    let (w, h) = raster_size(&bytes).ok_or_else(|| err("unknown raster size"))?;
    let src = image_svg(mime, &bytes, w, h, w, h);
    let decoded = rasterise(renderer, &src, w, h).ok_or_else(|| err("cannot decode"))?;
    let (dw, dh) = fit(w, h, n);
    if (dw, dh) == (w, h) {
        return Ok(decoded);
    }
    let pixels = decoded.as_bytes(0).ok_or_else(|| err("no frame"))?;
    let out = resample(pixels, w as usize, h as usize, dw as usize, dh as usize);
    let png = encode_png(&out, dw, dh);
    let svg = image_svg("image/png", &png, dw, dh, dw, dh);
    rasterise(renderer, &svg, dw, dh).ok_or_else(|| err("cannot re-encode"))
}

/// `w`×`h` scaled to fit an `n` box (longer side `n`).
fn fit(w: u32, h: u32, n: u32) -> (u32, u32) {
    if w >= h {
        (n, ((h as f32 * n as f32 / w as f32).round() as u32).max(1))
    } else {
        (((w as f32 * n as f32 / h as f32).round() as u32).max(1), n)
    }
}

fn is_svg(path: &Path, bytes: &[u8]) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("svgz"))
        || bytes.starts_with(b"<?xml")
        || bytes.starts_with(b"<svg")
}

fn render_svg(renderer: &SvgRenderer, bytes: &[u8], n: u32) -> Option<Arc<RenderImage>> {
    let tree = renderer.parse_svg(bytes).ok()?;
    let at = |w: u32| renderer.render_parsed(&tree, SvgSize::Size(size(DevicePixels(w as i32), DevicePixels(w as i32)))).ok();
    let first = at(n)?;
    let s = first.size(0);
    let (w, h) = (s.width.0.max(1) as u32, s.height.0.max(1) as u32);
    if h <= n {
        return Some(first);
    }
    // taller than wide: the height is the side that has to be n
    at(fit(w, h, n).0)
}

fn rasterise(renderer: &SvgRenderer, svg: &str, w: u32, h: u32) -> Option<Arc<RenderImage>> {
    let tree = renderer.parse_svg(svg.as_bytes()).ok()?;
    renderer.render_parsed(&tree, SvgSize::ExactSize(size(DevicePixels(w as i32), DevicePixels(h as i32)))).ok()
}

/// An SVG that draws the raster `bytes` 1:1 (nearest: at identity this copies the pixels).
fn image_svg(mime: &str, bytes: &[u8], w: u32, h: u32, vw: u32, vh: u32) -> String {
    let mut s = String::with_capacity(bytes.len() * 4 / 3 + 256);
    let _ = write!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{vw}" height="{vh}" viewBox="0 0 {w} {h}"><image width="{w}" height="{h}" preserveAspectRatio="none" image-rendering="optimizeSpeed" href="data:{mime};base64,"#
    );
    base64(bytes, &mut s);
    s.push_str(r#""/></svg>"#);
    s
}

/// The best file of the icon theme for `n` device px, given the file the theme lookup chose.
/// Only paths of the theme layout (`<theme>/<NxN|scalable>/<context>/<name>.<ext>`) have
/// variants; anything else is used as it is.
fn best_variant(path: &Path, n: u32) -> PathBuf {
    let (Some(context), Some(name)) = (path.parent(), path.file_stem()) else { return path.to_path_buf() };
    let (Some(size_dir), Some(ctx_name)) = (context.parent(), context.file_name()) else { return path.to_path_buf() };
    let (Some(theme), Some(size_name)) = (size_dir.parent(), size_dir.file_name().and_then(|s| s.to_str())) else {
        return path.to_path_buf();
    };
    if size_name != "scalable" && dir_size(size_name).is_none() {
        return path.to_path_buf();
    }
    let Ok(dirs) = std::fs::read_dir(theme) else { return path.to_path_buf() };
    let mut sized: Vec<(u32, PathBuf)> = Vec::new();
    let mut scalable = None;
    for d in dirs.flatten() {
        let dir_name = d.file_name();
        let Some(dir_name) = dir_name.to_str() else { continue };
        for ext in ["png", "svg"] {
            let file = d.path().join(ctx_name).join(name).with_extension(ext);
            if !file.is_file() {
                continue;
            }
            if dir_name == "scalable" {
                if ext == "svg" {
                    scalable = Some(file);
                }
            } else if let Some(s) = dir_size(dir_name) {
                sized.push((s, file));
            }
        }
    }
    sized.sort_by_key(|(s, f)| (*s, f.extension().is_some_and(|e| e == "png")));
    if let Some((_, f)) = sized.iter().find(|(s, _)| *s == n) {
        return f.clone();
    }
    if let Some(f) = scalable {
        return f;
    }
    if let Some((_, f)) = sized.iter().find(|(s, _)| *s >= 2 * n) {
        return f.clone();
    }
    sized.pop().map_or_else(|| path.to_path_buf(), |(_, f)| f)
}

/// `"48x48"` → 48 (not the `@2` variants).
fn dir_size(name: &str) -> Option<u32> {
    let (w, h) = name.split_once('x')?;
    let w: u32 = w.parse().ok()?;
    (h.parse::<u32>().ok()? == w && w > 0).then_some(w)
}

/// Width and height from a PNG, JPEG, GIF or WebP header.
fn raster_size(b: &[u8]) -> Option<(u32, u32)> {
    let be32 = |i: usize| Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?));
    let le16 = |i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as u32);
    let le24 = |i: usize| Some(le16(i)? | (*b.get(i + 2)? as u32) << 16);
    let size = if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        (be32(16)?, be32(20)?)
    } else if b.starts_with(b"GIF8") {
        (le16(6)?, le16(8)?)
    } else if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        match b.get(12..16)? {
            b"VP8 " => (le16(26)? & 0x3fff, le16(28)? & 0x3fff),
            b"VP8L" => {
                let v = u32::from_le_bytes(b.get(21..25)?.try_into().ok()?);
                ((v & 0x3fff) + 1, ((v >> 14) & 0x3fff) + 1)
            }
            b"VP8X" => (le24(24)? + 1, le24(27)? + 1),
            _ => return None,
        }
    } else if b.starts_with(&[0xff, 0xd8]) {
        // walk the segments to a start-of-frame
        let mut i = 2;
        loop {
            if *b.get(i)? != 0xff {
                return None;
            }
            let marker = *b.get(i + 1)?;
            let len = u16::from_be_bytes(b.get(i + 2..i + 4)?.try_into().ok()?) as usize;
            if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
                let h = u16::from_be_bytes(b.get(i + 5..i + 7)?.try_into().ok()?) as u32;
                let w = u16::from_be_bytes(b.get(i + 7..i + 9)?.try_into().ok()?) as u32;
                break (w, h);
            }
            i += 2 + len;
        }
    } else {
        return None;
    };
    (size.0 > 0 && size.1 > 0 && size.0 <= 8192 && size.1 <= 8192).then_some(size)
}

// ── resampling ──────────────────────────────────────────────────────────────

/// Lanczos-3: the sharpest of the usual windowed filters without visible ringing on icons.
fn kernel(x: f32) -> f32 {
    let x = x.abs();
    if x < 1e-6 {
        1.0
    } else if x < LOBES {
        let px = std::f32::consts::PI * x;
        LOBES * px.sin() * (px / LOBES).sin() / (px * px)
    } else {
        0.0
    }
}

const LOBES: f32 = 3.0;

/// Per output index: first source index and normalised weights.
fn weights(src: usize, dst: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = src as f32 / dst as f32;
    let support = LOBES * scale.max(1.0);
    (0..dst)
        .map(|i| {
            let c = (i as f32 + 0.5) * scale - 0.5;
            let lo = ((c - support).floor() as isize).max(0) as usize;
            let hi = ((c + support).ceil() as isize).min(src as isize - 1).max(0) as usize;
            let mut w: Vec<f32> = (lo..=hi).map(|j| kernel((j as f32 - c) / scale.max(1.0))).collect();
            let sum: f32 = w.iter().sum();
            if sum.abs() > 1e-6 {
                w.iter_mut().for_each(|v| *v /= sum);
            }
            (lo, w)
        })
        .collect()
}

/// Straight BGRA `sw`×`sh` → premultiplied, filtered, back to straight RGBA `dw`×`dh`.
fn resample(src: &[u8], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u8> {
    let pre: Vec<[f32; 4]> = src
        .chunks_exact(4)
        .map(|p| {
            let a = p[3] as f32 / 255.0;
            [p[2] as f32 / 255.0 * a, p[1] as f32 / 255.0 * a, p[0] as f32 / 255.0 * a, a]
        })
        .collect();
    let (wx, wy) = (weights(sw, dw), weights(sh, dh));
    // horizontal pass: sh rows of dw
    let mut tmp = vec![[0.0f32; 4]; dw * sh];
    for y in 0..sh {
        for (x, (lo, w)) in wx.iter().enumerate() {
            let mut acc = [0.0f32; 4];
            for (k, wk) in w.iter().enumerate() {
                let p = pre[y * sw + lo + k];
                for c in 0..4 {
                    acc[c] += p[c] * wk;
                }
            }
            tmp[y * dw + x] = acc;
        }
    }
    let mut out = vec![0u8; dw * dh * 4];
    for (y, (lo, w)) in wy.iter().enumerate() {
        for x in 0..dw {
            let mut acc = [0.0f32; 4];
            for (k, wk) in w.iter().enumerate() {
                let p = tmp[(lo + k) * dw + x];
                for c in 0..4 {
                    acc[c] += p[c] * wk;
                }
            }
            let a = acc[3].clamp(0.0, 1.0);
            let o = &mut out[(y * dw + x) * 4..][..4];
            if a > 0.0 {
                for c in 0..3 {
                    o[c] = ((acc[c].clamp(0.0, a) / a) * 255.0).round() as u8;
                }
            }
            o[3] = (a * 255.0).round() as u8;
        }
    }
    out
}

// ── encoding (a stored-deflate PNG and base64: enough to hand pixels back to resvg) ──

fn encode_png(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    let mut raw = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    for row in rgba.chunks_exact(w as usize * 4) {
        raw.push(0); // filter: none
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let len = b.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(b);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8 bit RGBA
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn crc32(data: &[u8]) -> u32 {
    static TABLE: LazyLock<[u32; 256]> = LazyLock::new(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *e = c;
        }
        t
    });
    !data.iter().fold(!0u32, |c, &b| TABLE[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8))
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65_521;
        b %= 65_521;
    }
    b << 16 | a
}

fn base64(data: &[u8], out: &mut String) {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for c in data.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(A[(v >> 18) as usize & 63] as char);
        out.push(A[(v >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { A[(v >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { A[v as usize & 63] as char } else { '=' });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dev aid: `ASHD_THEME_ICON_DUMP=<file.png> cargo test -p ashd-ui --lib theme_icon_dump -- --ignored`
    /// writes `<file>.<n>.ppm` (over dark grey) for n = 20 and 40 into `$ASHD_THEME_ICON_OUT`.
    #[test]
    #[ignore]
    fn theme_icon_dump() {
        let Some(file) = std::env::var_os("ASHD_THEME_ICON_DUMP") else { return };
        let r = SvgRenderer::new(Arc::new(crate::Assets));
        for n in [20u32, 40] {
            let img = render(&r, Path::new(&file), n).unwrap();
            let s = img.size(0);
            let (w, h) = (s.width.0 as usize, s.height.0 as usize);
            let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
            for p in img.as_bytes(0).unwrap().chunks_exact(4) {
                let a = p[3] as f32 / 255.0;
                for c in [p[2], p[1], p[0]] {
                    out.push((c as f32 * a + 40.0 * (1.0 - a)).round() as u8);
                }
            }
            let mut dst = std::path::PathBuf::from(&file).file_name().unwrap().to_owned();
            dst.push(format!(".{n}.ppm"));
            let dir = std::env::var_os("ASHD_THEME_ICON_OUT").map_or_else(std::env::temp_dir, Into::into);
            std::fs::write(dir.join(dst), out).unwrap();
        }
    }

    #[test]
    fn checksums() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
        let mut s = String::new();
        base64(b"Man is", &mut s);
        assert_eq!(s, "TWFuIGlz");
        s.clear();
        base64(b"Ma", &mut s);
        assert_eq!(s, "TWE=");
    }

    #[test]
    fn png_header_sizes() {
        let png = encode_png(&[255; 3 * 2 * 4], 3, 2);
        assert_eq!(raster_size(&png), Some((3, 2)));
        assert_eq!(raster_size(b"GIF89a\x05\x00\x07\x00"), Some((5, 7)));
        assert_eq!(raster_size(b"nope"), None);
    }

    #[test]
    fn resample_keeps_flat_colour_and_alpha() {
        let src: Vec<u8> = (0..64 * 64).flat_map(|_| [10, 20, 200, 255]).collect();
        let out = resample(&src, 64, 64, 20, 20);
        assert!(out.chunks_exact(4).all(|p| p == [200, 20, 10, 255]), "{:?}", &out[..8]);
        // a transparent border does not darken an opaque centre's colour
        let src: Vec<u8> = (0..32 * 32)
            .flat_map(|i| if (8..24).contains(&(i % 32)) && (8..24).contains(&(i / 32)) { [0, 0, 255, 255] } else { [0, 0, 0, 0] })
            .collect();
        let out = resample(&src, 32, 32, 10, 10);
        for p in out.chunks_exact(4).filter(|p| p[3] > 16) {
            assert!(p[0] > 240 && p[1] < 8 && p[2] < 8, "{p:?}");
        }
    }

    #[test]
    fn fit_keeps_aspect() {
        assert_eq!(fit(64, 64, 20), (20, 20));
        assert_eq!(fit(64, 32, 20), (20, 10));
        assert_eq!(fit(30, 60, 20), (10, 20));
    }

    #[test]
    fn variants_follow_the_theme_layout() {
        let dir = std::env::temp_dir().join(format!("ashd-ui-variants-{}", std::process::id()));
        let theme = dir.join("hicolor");
        for (d, ext) in [("16x16", "png"), ("24x24", "png"), ("64x64", "png"), ("128x128", "png"), ("48x48@2", "png")] {
            let p = theme.join(d).join("apps");
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join(format!("app.{ext}")), b"x").unwrap();
        }
        let given = theme.join("64x64/apps/app.png");
        assert_eq!(best_variant(&given, 24), theme.join("24x24/apps/app.png"));
        assert_eq!(best_variant(&given, 20), theme.join("64x64/apps/app.png"));
        assert_eq!(best_variant(&given, 40), theme.join("128x128/apps/app.png"));
        assert_eq!(best_variant(&given, 12), theme.join("24x24/apps/app.png"));
        assert_eq!(best_variant(&given, 300), theme.join("128x128/apps/app.png"));
        let p = theme.join("scalable/apps");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("app.svg"), b"<svg/>").unwrap();
        assert_eq!(best_variant(&given, 20), theme.join("scalable/apps/app.svg"));
        assert_eq!(best_variant(&given, 16), theme.join("16x16/apps/app.png"));
        // not a theme path: as given
        let loose = dir.join("app.png");
        assert_eq!(best_variant(&loose, 20), loose);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
