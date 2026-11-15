//! What the bar's tray shows, read from a screenshot: `shot-check` restarts the shell with
//! `ASHD_BAR_FIXTURE=<readouts>,tray=N[,passive=M]` (fake tray items, see `ashd-panel-bar`'s
//! `fixture`), takes a picture of the bottom bar and counts the glyphs between the keyboard
//! layout chip and the bell: icons, and the overflow chevron if one is drawn. The expectations
//! are the bar's own design: with N Active items there are N icons and no chevron; the chevron
//! appears only with Passive items; icons are 24 px boxes 2 px apart, the first one a row gap
//! after the chip, the bell a row gap after the last one, nothing touching.
//!
//! The scan works on columns: a column is *ink* when any pixel of the bar's middle band is not
//! the bar's fill colour (and not the block's own 1 px separators, which are `line` coloured
//! and shorter than the band's margin); ink columns less than [`MERGE`] px apart form one run
//! (a glyph, a text, the chip's frame).

use image::RgbaImage;

use crate::check::Rect;

/// Ink columns closer than this belong to one glyph.
const MERGE: i32 = 3;
/// Half-height of the band that is scanned, around the bar's middle: inside the 24 px tray
/// boxes and the 26 px bell, clear of the 1 px borders and of the 22 px separators' ends.
const BAND: i32 = 8;
/// Tray boxes: 24 px, 2 px apart; the bell 26 px; the design gap between the items of the row
/// (`ashd-panel-bar` `geom::TRAY_BOX`, `TRAY_GAP`, `BELL`, `GAP`).
const BOX: i32 = 24;
const PITCH: i32 = 26;
const CHEVRON_BOX: i32 = 16;
const ROW_GAP: i32 = 12;
/// A tray glyph is at least this wide; the chevron's is narrower.
const ICON_MIN_W: i32 = 10;

/// A run of ink columns, `x1` exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub x0: i32,
    pub x1: i32,
}

impl Run {
    pub fn width(&self) -> i32 {
        self.x1 - self.x0
    }

    pub fn centre(&self) -> i32 {
        (self.x0 + self.x1) / 2
    }
}

/// The tray as drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayRead {
    pub chip: Run,
    pub icons: Vec<Run>,
    pub chevron: Option<Run>,
    pub bell: Run,
}

/// Runs of ink columns in `x_from..x_to` within the band around `y_mid`.
pub fn runs(img: &RgbaImage, x_from: i32, x_to: i32, y_mid: i32, fill: [u8; 3]) -> Vec<Run> {
    let ink = |x: i32| {
        (y_mid - BAND..=y_mid + BAND).any(|y| {
            x >= 0
                && y >= 0
                && (x as u32) < img.width()
                && (y as u32) < img.height()
                && img.get_pixel(x as u32, y as u32).0[..3] != fill
        })
    };
    let mut out: Vec<Run> = Vec::new();
    for x in x_from..x_to {
        if !ink(x) {
            continue;
        }
        match out.last_mut() {
            Some(r) if x - r.x1 < MERGE => r.x1 = x + 1,
            _ => out.push(Run { x0: x, x1: x + 1 }),
        }
    }
    out
}

/// Read the tray of the status block of `bar` that ends at `status_edge` (the block's right
/// border). The bell is the last run, the chip the rightmost run whose first column is
/// `accent` (its frame); what lies between is the tray.
pub fn read(img: &RgbaImage, bar: Rect, status_edge: i32, fill: [u8; 3], accent: [u8; 3]) -> Option<TrayRead> {
    let y_mid = bar.y + bar.h / 2;
    let all = runs(img, bar.x, status_edge, y_mid, fill);
    let bell = *all.last()?;
    let first_col_accent = |r: &Run| {
        (y_mid - BAND..=y_mid + BAND).any(|y| img.get_pixel(r.x0 as u32, y as u32).0[..3] == accent)
    };
    let ci = all.iter().rposition(|r| r.x1 <= bell.x0 && first_col_accent(r))?;
    let between = &all[ci + 1..all.len() - 1];
    let (icons, narrow): (Vec<Run>, Vec<Run>) = between.iter().partition(|r| r.width() >= ICON_MIN_W);
    Some(TrayRead { chip: all[ci], icons, chevron: narrow.first().copied(), bell })
}

/// The probes for a bar showing `expected` Active icons (and a chevron iff `chevron`).
pub fn check(read: Option<&TrayRead>, expected: usize, chevron: bool) -> Vec<(String, bool, String, String)> {
    let mut out = Vec::new();
    let mut push = |name: &str, ok: bool, want: String, got: String| out.push((name.to_string(), ok, want, got));
    let Some(r) = read else {
        push("tray: chip and bell found", false, "both".into(), "not found".into());
        return out;
    };
    push("tray: icons shown", r.icons.len() == expected, expected.to_string(), r.icons.len().to_string());
    push("tray: overflow chevron", r.chevron.is_some() == chevron, if chevron { "drawn" } else { "none" }.into(), r.chevron.map_or("none".to_string(), |c| format!("at x={}", c.x0)));
    if let Some(first) = r.icons.first() {
        // the first box starts a row gap after the chip's frame (the glyph is centred in its box)
        let gap = first.centre() - BOX / 2 - r.chip.x1;
        push("tray: gap chip -> first icon", (gap - ROW_GAP).abs() <= 2, format!("{ROW_GAP} +-2"), gap.to_string());
    }
    for pair in r.icons.windows(2) {
        let pitch = pair[1].centre() - pair[0].centre();
        push("tray: icon pitch", (pitch - PITCH).abs() <= 1, PITCH.to_string(), pitch.to_string());
    }
    // the bell follows the last tray item at the row gap: its glyph is centred in a 26 px box
    let before = r.chevron.map(|c| c.centre() + CHEVRON_BOX / 2).into_iter().chain(r.icons.last().map(|i| i.centre() + BOX / 2)).max();
    if let Some(end) = before {
        // (the bell's glyph sits a few px inside its box: the gap is the row gap plus that)
        let gap = r.bell.x0 - end;
        push("tray: gap last item -> bell (>= the row gap, nothing touches)", (ROW_GAP - 2..=ROW_GAP + 8).contains(&gap), format!("{ROW_GAP}..{}", ROW_GAP + 8), gap.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    const BELL: i32 = 26;
    const FILL: [u8; 3] = [0x1A, 0x1A, 0x18];
    const ACCENT: [u8; 3] = [0xE0, 0xA0, 0x50];
    const INK: [u8; 3] = [0x80, 0x80, 0x78];

    fn bar() -> (RgbaImage, Rect) {
        let bar = Rect { x: 0, y: 100, w: 400, h: 46 };
        (RgbaImage::from_pixel(400, 200, Rgba([FILL[0], FILL[1], FILL[2], 255])), bar)
    }

    fn block(img: &mut RgbaImage, x0: i32, w: i32, color: [u8; 3]) {
        for x in x0..x0 + w {
            for y in 115..131 {
                img.put_pixel(x as u32, y as u32, Rgba([color[0], color[1], color[2], 255]));
            }
        }
    }

    /// chip at 100..129 (accent frame at its first column), `n` 12 px glyphs in 24 px boxes 2 px
    /// apart starting a row gap later, then the chevron (a 16 px box) iff `chevron`, the bell
    /// glyph in its box a row gap after the last item.
    fn draw(n: i32, chevron: bool) -> (RgbaImage, Rect, i32) {
        let (mut img, bar) = bar();
        block(&mut img, 100, 29, INK);
        block(&mut img, 100, 1, ACCENT);
        let start = 129 + ROW_GAP;
        for i in 0..n {
            block(&mut img, start + i * PITCH + 6, 12, INK);
        }
        let mut end = if n > 0 { start + n * PITCH - 2 } else { 129 };
        if chevron {
            let left = if n > 0 { end + 2 } else { start };
            block(&mut img, left + 4, 8, INK);
            end = left + 16;
        }
        let bell_box = end + ROW_GAP;
        block(&mut img, bell_box + 6, 14, INK);
        (img, bar, bell_box + BELL + ROW_GAP)
    }

    #[test]
    fn counts_icons_and_the_chevron() {
        for (n, chev) in [(4, false), (1, false), (3, true), (0, true)] {
            let (img, bar, edge) = draw(n, chev);
            let r = read(&img, bar, edge, FILL, ACCENT).expect("read");
            assert_eq!(r.icons.len() as i32, n, "{n} {chev}");
            assert_eq!(r.chevron.is_some(), chev, "{n} {chev}");
            let failed: Vec<_> = check(Some(&r), n as usize, chev).into_iter().filter(|c| !c.1).collect();
            assert!(failed.is_empty(), "{n} {chev}: {failed:?}");
        }
    }

    #[test]
    fn wrong_counts_and_touching_items_fail() {
        let (img, bar, edge) = draw(4, false);
        let r = read(&img, bar, edge, FILL, ACCENT).unwrap();
        assert!(check(Some(&r), 3, false).iter().any(|c| !c.1 && c.0.contains("icons shown")));
        assert!(check(Some(&r), 4, true).iter().any(|c| !c.1 && c.0.contains("chevron")));
        // the bell pushed against the last icon
        let (mut img, bar, edge) = draw(4, false);
        for x in 129 + ROW_GAP + 4 * PITCH - 2..129 + ROW_GAP + 4 * PITCH + ROW_GAP {
            for y in 115..131 {
                img.put_pixel(x as u32, y as u32, Rgba([INK[0], INK[1], INK[2], 255]));
            }
        }
        let r = read(&img, bar, edge, FILL, ACCENT).unwrap();
        assert!(check(Some(&r), 4, false).iter().any(|c| !c.1), "{r:?}");
        assert!(check(None, 4, false).iter().any(|c| !c.1));
    }
}
