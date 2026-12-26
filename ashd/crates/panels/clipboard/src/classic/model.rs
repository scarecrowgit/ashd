//! What the rows, chips and meta lines of the old clipboard manager say.

use ashd_svc_clipboard::{Entry, Kind};

use crate::model::Filter;

/// Rows the list shows at once (380 px body − 12 px padding at 36 px per row).
pub const MAX_VISIBLE: usize = 10;

/// Chip counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub all: usize,
    pub text: usize,
    pub images: usize,
    pub pinned: usize,
}

impl Counts {
    pub fn of(&self, f: Filter) -> usize {
        match f {
            Filter::All => self.all,
            Filter::Text => self.text,
            Filter::Images => self.images,
            Filter::Pinned => self.pinned,
        }
    }
}

pub fn counts(entries: &[Entry]) -> Counts {
    let mut c = Counts { all: entries.len(), ..Counts::default() };
    for e in entries {
        if e.kind == Kind::Image {
            c.images += 1;
        } else {
            c.text += 1;
        }
        c.pinned += usize::from(e.pinned);
    }
    c
}

/// `now` / `5m` / `3h` / `2d` / `6w` (the row's age column).
pub fn age_label(now_ms: u64, then_ms: u64) -> String {
    let s = now_ms.saturating_sub(then_ms) / 1000;
    match s {
        0..=59 => "now".into(),
        60..=3599 => format!("{}m", s / 60),
        3600..=86_399 => format!("{}h", s / 3600),
        86_400..=604_799 => format!("{}d", s / 86_400),
        _ => format!("{}w", s / 604_800),
    }
}

/// `412 KB`, `1.4 MB`, `38 B`.
pub fn human_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{:.1} MB", b / (KB * KB))
    }
}

/// The meta line above the preview: `image/png · 1920×1080 · 412 KB`.
pub fn meta_line(e: &Entry) -> String {
    let mut parts = vec![e.mime.clone()];
    if let Some(img) = &e.image
        && img.width > 0
    {
        parts.push(format!("{}×{}", img.width, img.height));
    }
    parts.push(human_size(e.size));
    if e.kind != Kind::Image && e.lines > 1 {
        parts.push(format!("{} lines", e.lines));
    }
    parts.join(" · ")
}

/// The row text: the first line of text, or the meta line for images.
pub fn row_text(e: &Entry) -> String {
    if e.kind == Kind::Image {
        return meta_line(e);
    }
    let line = e.first_line();
    if line.is_empty() { "(blank)".into() } else { line }
}

#[cfg(test)]
mod tests {
    use ashd_svc_clipboard::{Colour, ImageInfo};

    use super::*;

    fn entry(id: u64, kind: Kind, preview: &str) -> Entry {
        Entry {
            id,
            kind,
            mime: if kind == Kind::Image { "image/png".into() } else { "text/plain".into() },
            alt_mimes: vec![],
            preview: preview.into(),
            truncated: false,
            lines: preview.lines().count().max(1) as u32,
            size: preview.len() as u64,
            copied_at: 0,
            pinned: false,
            colour: (kind == Kind::Colour).then_some(Colour { r: 1, g: 2, b: 3, a: 255 }),
            image: (kind == Kind::Image).then(|| ImageInfo { width: 1920, height: 1080, path: "/x.png".into(), thumb: None }),
        }
    }

    fn sample() -> Vec<Entry> {
        let mut pinned = entry(2, Kind::Text, "preset-column-widths");
        pinned.pinned = true;
        let mut img = entry(4, Kind::Image, "");
        img.size = 412 * 1024;
        vec![entry(1, Kind::Text, "niri msg action focus-column-right"), pinned, entry(3, Kind::Link, "https://github.com/YaLTeR/niri"), img]
    }

    #[test]
    fn counting() {
        let e = sample();
        assert_eq!(counts(&e), Counts { all: 4, text: 3, images: 1, pinned: 1 });
        assert_eq!(Counts { all: 9, text: 3, images: 4, pinned: 2 }.of(Filter::Images), 4);
    }

    #[test]
    fn labels() {
        assert_eq!(age_label(1_000_000, 1_000_000 - 30_000), "now");
        assert_eq!(age_label(1_000_000, 1_000_000 - 120_000), "2m");
        assert_eq!(age_label(10_000_000, 10_000_000 - 3_600_000 * 2), "2h");
        assert_eq!(age_label(1_000_000_000, 1_000_000_000 - 86_400_000 * 3), "3d");
        assert_eq!(age_label(10_000_000_000, 10_000_000_000 - 604_800_000 * 2), "2w");
        assert_eq!(age_label(5, 10), "now");
        assert_eq!(human_size(38), "38 B");
        assert_eq!(human_size(412 * 1024), "412 KB");
        assert_eq!(human_size(1_468_006), "1.4 MB");
    }

    #[test]
    fn meta_and_rows() {
        let e = sample();
        assert_eq!(meta_line(&e[3]), "image/png · 1920×1080 · 412 KB");
        assert_eq!(row_text(&e[3]), "image/png · 1920×1080 · 412 KB");
        assert_eq!(row_text(&e[0]), "niri msg action focus-column-right");
        assert_eq!(meta_line(&entry(9, Kind::Code, "a\nb\nc")), "text/plain · 5 B · 3 lines");
        assert_eq!(row_text(&entry(9, Kind::Text, "  \n  ")), "(blank)");
        assert_eq!(row_text(&entry(9, Kind::Text, "\n  two   words \nnext")), "two words");
    }
}
