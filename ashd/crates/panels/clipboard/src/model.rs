//! Pure panel logic: filters, search, and the text of rows and meta lines.

use nucleo_matcher::{
    Config, Matcher, Utf32Str,
    pattern::{CaseMatching, Normalization, Pattern},
};
use ashd_svc_clipboard::{Entry, Kind};

/// Rows the list shows at once (board Clipboard: 366 px body, 8 px padding, rows of 40).
pub const MAX_VISIBLE: usize = 8;

/// The tabs of the header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    /// Everything that is not an image (text, links, paths, colours, code).
    Text,
    Images,
    Pinned,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::All, Filter::Text, Filter::Images, Filter::Pinned];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Text => "Text",
            Filter::Images => "Images",
            Filter::Pinned => "Pinned",
        }
    }

    pub fn next(self) -> Filter {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Filter {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|f| *f == self).unwrap_or(0)
    }

    pub fn accepts(self, e: &Entry) -> bool {
        match self {
            Filter::All => true,
            Filter::Text => e.kind != Kind::Image,
            Filter::Images => e.kind == Kind::Image,
            Filter::Pinned => e.pinned,
        }
    }
}

/// What the search matches against: the text preview (first 1 KB), or a descriptive line
/// for images (so "png" or "1920" find screenshots).
fn haystack(e: &Entry) -> String {
    let head: String = e.preview.chars().take(1024).collect();
    match e.image.as_ref() {
        Some(img) => format!("image {} {}x{}", e.mime, img.width, img.height),
        None => head,
    }
}

pub fn matcher() -> Matcher {
    Matcher::new(Config::DEFAULT)
}

/// Indices (into `entries`) of the rows to show: the filter first, then — when `query` is
/// not blank — a fuzzy match, best score first (recency breaks ties; no query keeps the
/// history order).
pub fn visible(entries: &[Entry], filter: Filter, query: &str, matcher: &mut Matcher) -> Vec<usize> {
    let candidates = entries.iter().enumerate().filter(|(_, e)| filter.accepts(e)).map(|(i, _)| i);
    let query = query.trim();
    if query.is_empty() {
        return candidates.collect();
    }
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let mut buf = Vec::new();
    let mut scored: Vec<(usize, u32)> = candidates
        .filter_map(|i| {
            let hay = haystack(&entries[i]);
            pattern.score(Utf32Str::new(&hay, &mut buf), matcher).map(|s| (i, s))
        })
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    scored.into_iter().map(|(i, _)| i).collect()
}

/// `now`, `5 min`, `3 h`, `2 d`, `6 w` (the row's age).
pub fn age_label(now_ms: u64, then_ms: u64) -> String {
    let s = now_ms.saturating_sub(then_ms) / 1000;
    match s {
        0..=59 => "now".into(),
        60..=3599 => format!("{} min", s / 60),
        3600..=86_399 => format!("{} h", s / 3600),
        86_400..=604_799 => format!("{} d", s / 86_400),
        _ => format!("{} w", s / 604_800),
    }
}

/// `38B`, `412K`, `1.4M`: sizes as the boards write them.
pub fn human_size(bytes: u64) -> String {
    const K: f64 = 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes}B")
    } else if b < K * K {
        format!("{:.0}K", b / K)
    } else {
        format!("{:.1}M", b / (K * K))
    }
}

/// The sentence under the preview: what is recorded about the entry and nothing more (the
/// program it came from is not). `Text, 36 characters`, `Text, 5 lines`, `Link`, `PNG, 214K`,
/// `Colour, rgb 91 157 255, hsl 216 100% 68%`.
pub fn meta_line(e: &Entry) -> String {
    match (e.kind, e.colour) {
        (Kind::Colour, Some(c)) => {
            let alpha = if c.a == 255 { String::new() } else { format!(", {:.0}% opaque", f32::from(c.a) / 2.55) };
            let hsl: String = c.hsl().chars().filter(|c| !matches!(c, '(' | ')' | ',')).collect();
            format!("Colour, rgb {} {} {}, hsl {}{alpha}", c.r, c.g, c.b, hsl.trim_start_matches("hsl"))
        }
        (Kind::Image, _) => {
            let format = e.mime.rsplit('/').next().unwrap_or("image");
            let format = format.split('+').next().unwrap_or(format).trim_start_matches("x-").to_uppercase();
            format!("{format}, {}", human_size(e.size))
        }
        (Kind::Link, _) => "Link".into(),
        (Kind::Path, _) if e.lines <= 1 => "Path".into(),
        (Kind::Path, _) => format!("Paths, {} lines", e.lines),
        _ if e.lines > 1 => format!("Text, {} lines", e.lines),
        _ if e.truncated => format!("Text, {}", human_size(e.size)),
        _ => match e.preview.chars().count() {
            1 => "Text, 1 character".into(),
            n => format!("Text, {n} characters"),
        },
    }
}

/// The row text: the first line of text, or the size of an image.
pub fn row_text(e: &Entry) -> String {
    match (&e.image, e.kind) {
        (Some(i), _) if i.width > 0 => format!("Image, {} × {}", i.width, i.height),
        (_, Kind::Image) => "Image".into(),
        _ => {
            let line = e.first_line();
            if line.is_empty() { "(blank)".into() } else { line }
        }
    }
}

/// Prose is set in sans, everything a machine reads in mono.
pub fn is_mono(kind: Kind) -> bool {
    !matches!(kind, Kind::Text | Kind::Image)
}

/// Title and sentence in place of the list.
pub fn empty_text(filter: Filter, query: &str, nothing_at_all: bool) -> (&'static str, String) {
    let query = query.trim();
    if nothing_at_all {
        return ("Nothing copied yet", "Text, links, colours and images you copy show up here.".into());
    }
    if !query.is_empty() {
        return ("No match", format!("Nothing you copied contains “{query}”."));
    }
    match filter {
        Filter::Pinned => ("Nothing is pinned", "Pin an entry with Alt+P and it stays here.".into()),
        Filter::Images => ("No images", "Images you copy show up here.".into()),
        Filter::All | Filter::Text => ("No text", "Text, links and colours you copy show up here.".into()),
    }
}

/// 1–9 → row offset in the visible window; anything else `None`.
pub fn quick_pick(ch: &str) -> Option<usize> {
    let mut chars = ch.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    c.to_digit(10).filter(|d| (1..=9).contains(d)).map(|d| d as usize - 1)
}

/// Keep the selected row inside the window of `shown` rows starting at `scroll`.
pub fn scroll_into_view(scroll: usize, selected: usize, len: usize, shown: usize) -> usize {
    let mut s = scroll;
    if selected < s {
        s = selected;
    } else if selected >= s + shown {
        s = selected + 1 - shown;
    }
    s.min(len.saturating_sub(shown))
}

/// The largest size of an `iw`×`ih` image that fits `bw`×`bh` without upscaling.
pub fn fit(iw: u32, ih: u32, bw: f32, bh: f32) -> (f32, f32) {
    if iw == 0 || ih == 0 {
        return (bw, bh);
    }
    let scale = (bw / iw as f32).min(bh / ih as f32).min(1.0);
    ((iw as f32 * scale).max(1.0), (ih as f32 * scale).max(1.0))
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
    fn filters() {
        let e = sample();
        let mut m = matcher();
        assert_eq!(visible(&e, Filter::All, "", &mut m), [0, 1, 2, 3]);
        assert_eq!(visible(&e, Filter::Text, "", &mut m), [0, 1, 2]);
        assert_eq!(visible(&e, Filter::Images, "", &mut m), [3]);
        assert_eq!(visible(&e, Filter::Pinned, "", &mut m), [1]);
        assert_eq!(Filter::All.next(), Filter::Text);
        assert_eq!(Filter::All.prev(), Filter::Pinned);
        assert_eq!(Filter::Pinned.next(), Filter::All);
    }

    #[test]
    fn search_is_fuzzy_ranked_and_filtered() {
        let e = sample();
        let mut m = matcher();
        assert_eq!(visible(&e, Filter::All, "niri", &mut m).len(), 2);
        assert_eq!(visible(&e, Filter::All, "  ", &mut m), [0, 1, 2, 3]);
        assert_eq!(visible(&e, Filter::All, "pcw", &mut m), [1]);
        assert_eq!(visible(&e, Filter::All, "zzzz", &mut m), Vec::<usize>::new());
        // kind / mime words match images
        assert_eq!(visible(&e, Filter::All, "png", &mut m), [3]);
        // the filter applies before the query
        assert_eq!(visible(&e, Filter::Images, "niri", &mut m), Vec::<usize>::new());
        // exact-ish beats scattered
        let e = vec![entry(1, Kind::Text, "a long thing with n i r i spread"), entry(2, Kind::Text, "niri")];
        assert_eq!(visible(&e, Filter::All, "niri", &mut m)[0], 1);
    }

    #[test]
    fn labels() {
        assert_eq!(age_label(1_000_000, 1_000_000 - 30_000), "now");
        assert_eq!(age_label(1_000_000, 1_000_000 - 120_000), "2 min");
        assert_eq!(age_label(10_000_000, 10_000_000 - 3_600_000 * 2), "2 h");
        assert_eq!(age_label(1_000_000_000, 1_000_000_000 - 86_400_000 * 3), "3 d");
        assert_eq!(age_label(10_000_000_000, 10_000_000_000 - 604_800_000 * 2), "2 w");
        assert_eq!(age_label(5, 10), "now");
        assert_eq!(human_size(38), "38B");
        assert_eq!(human_size(412 * 1024), "412K");
        assert_eq!(human_size(1_468_006), "1.4M");
    }

    /// Boards Clipboard and SystemPanels, without what is not recorded ("from kitty").
    #[test]
    fn meta_and_rows() {
        let e = sample();
        assert_eq!(meta_line(&e[3]), "PNG, 412K");
        assert_eq!(row_text(&e[3]), "Image, 1920 × 1080");
        assert_eq!(row_text(&e[0]), "niri msg action focus-column-right");
        assert_eq!(meta_line(&e[0]), "Text, 34 characters");
        assert_eq!(meta_line(&e[2]), "Link");
        assert_eq!(meta_line(&entry(9, Kind::Code, "a\nb\nc")), "Text, 3 lines");
        assert_eq!(meta_line(&entry(9, Kind::Text, "é")), "Text, 1 character");
        let long = Entry { truncated: true, size: 100 * 1024, ..entry(9, Kind::Text, "aaaa") };
        assert_eq!(meta_line(&long), "Text, 100K", "the characters of a cut preview are not all of them");
        let svg = Entry { mime: "image/svg+xml".into(), ..entry(9, Kind::Image, "") };
        assert_eq!(meta_line(&svg), "SVG, 0B");
        let blue = Entry { colour: Some(Colour { r: 0x5b, g: 0x9d, b: 0xff, a: 255 }), ..entry(9, Kind::Colour, "#5B9DFF") };
        assert_eq!(meta_line(&blue), "Colour, rgb 91 157 255, hsl 216 100% 68%");
        assert_eq!(row_text(&entry(9, Kind::Text, "  \n  ")), "(blank)");
        assert_eq!(row_text(&entry(9, Kind::Text, "\n  two   words \nnext")), "two words");
        assert!(is_mono(Kind::Link) && is_mono(Kind::Colour) && !is_mono(Kind::Text));
    }

    #[test]
    fn an_empty_list_says_why() {
        assert_eq!(empty_text(Filter::Pinned, "", false).0, "Nothing is pinned");
        assert_eq!(empty_text(Filter::Images, "", false).0, "No images");
        assert_eq!(empty_text(Filter::Pinned, "", true).0, "Nothing copied yet");
        assert_eq!(empty_text(Filter::All, " q ", false).1, "Nothing you copied contains “q”.");
    }

    #[test]
    fn quick_picks_and_scrolling() {
        assert_eq!(quick_pick("1"), Some(0));
        assert_eq!(quick_pick("9"), Some(8));
        assert_eq!(quick_pick("0"), None);
        assert_eq!(quick_pick("12"), None);
        assert_eq!(quick_pick("a"), None);
        assert_eq!(quick_pick(""), None);
        assert_eq!(scroll_into_view(0, 3, 50, MAX_VISIBLE), 0);
        assert_eq!(scroll_into_view(0, 8, 50, MAX_VISIBLE), 1);
        assert_eq!(scroll_into_view(20, 5, 50, MAX_VISIBLE), 5);
        assert_eq!(scroll_into_view(40, 49, 50, MAX_VISIBLE), 42);
        assert_eq!(scroll_into_view(9, 0, 5, MAX_VISIBLE), 0);
    }

    #[test]
    fn the_old_list_is_two_rows_longer() {
        assert_eq!(scroll_into_view(0, 9, 50, 10), 0);
        assert_eq!(scroll_into_view(0, 10, 50, 10), 1);
        assert_eq!(scroll_into_view(40, 49, 50, 10), 40);
    }

    #[test]
    fn fitting() {
        assert_eq!(fit(1920, 1080, 286.0, 160.0), (284.44446, 160.0));
        assert_eq!(fit(64, 32, 286.0, 160.0), (64.0, 32.0));
        assert_eq!(fit(0, 0, 286.0, 160.0), (286.0, 160.0));
        let (w, h) = fit(100, 4000, 286.0, 160.0);
        assert!((h - 160.0).abs() < 0.01 && w < 5.0);
    }
}
