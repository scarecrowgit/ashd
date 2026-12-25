//! The column map of a strip: one bar per column, as wide as the column is on the screen, and the
//! part of the strip the working area shows. The logic only, taken over from the strip header
//! (`panels/strip_header`, gone with Lumen) with its tests; the bar's end group draws it.
//!
//! Inputs: `ashd_niri` gives the columns (`NiriState::strip(ws)`: index, windows, width, focused)
//! and the live view (`common::live_views` in `ashd-panel-canvas-hud`, `LiveViews::strip(ws)`:
//! `view_offset`, `working_area_width`, `column_xs`). `view_offset` is in workspace view
//! coordinates whose x = 0 is the output's left edge, so the working area starts at
//! `view_offset + rail width`.

/// Column map: bar height 10, 3 apart (desk-05 l.349).
pub const BAR_H: f32 = 10.0;
pub const BAR_GAP: f32 = 3.0;
/// Bar width of a column exactly as wide as the working area (desk-05: 927 of 1492 =
/// 62% → 66px).
pub const MAP_FULL: f32 = 106.0;
const BAR_MIN: f32 = 6.0;
/// Clear room between the bars and the inside of the viewport frame, top and bottom (and, with
/// a view edge one layout gap outside a column, left and right: see [`FRAME_PAD`]).
const MARKER_OUT: f32 = 2.0;
/// The frame's line.
const FRAME_LINE: f32 = 1.0;
/// Room the map reserves left and right of the bars for the frame: [`MARKER_OUT`] of clear
/// space plus the line, which is the gap between two bars. A view edge sits one layout gap
/// outside the first / last column when that column is fully visible, and a layout gap maps
/// to one [`BAR_GAP`] everywhere, so the frame of a fully visible first or last column ends
/// exactly [`FRAME_PAD`] outside the bar, and is never drawn further out.
pub const FRAME_PAD: f32 = MARKER_OUT + FRAME_LINE;

#[derive(Clone, Debug, PartialEq)]
pub struct HeaderColumn {
    pub index: usize,
    pub first_window: u64,
    pub tiles: usize,
    pub width: f64,
    pub focused: bool,
}

/// Bar widths for `columns` (px), scaled down to fit `max_total` with their gaps.
pub fn bar_widths(columns: &[HeaderColumn], working_w: f64, max_total: f32) -> Vec<f32> {
    let ww = if working_w > 1.0 { working_w } else { 1.0 };
    let mut w: Vec<f32> = columns.iter().map(|c| ((c.width / ww) as f32 * MAP_FULL).max(BAR_MIN)).collect();
    let gaps = BAR_GAP * columns.len().saturating_sub(1) as f32;
    let total: f32 = w.iter().sum::<f32>() + gaps;
    if total > max_total && max_total > gaps {
        let k = (max_total - gaps) / (total - gaps);
        for x in &mut w {
            *x = (*x * k).max(2.0);
        }
    }
    w
}

/// The strip as the map draws it: the columns' strip x and widths, their bars on the map,
/// and the layout gap niri keeps between columns and between the end columns and the edges of
/// the working area.
#[derive(Clone, Copy, Debug)]
pub struct MapGeometry<'a> {
    pub lefts: &'a [f64],
    pub widths: &'a [f64],
    pub bars: &'a [f32],
    pub edge_gap: f64,
}

impl MapGeometry<'_> {
    fn len(&self) -> usize {
        self.lefts.len().min(self.widths.len()).min(self.bars.len())
    }

    /// Width of the bars with their gaps.
    pub fn width(&self) -> f32 {
        let n = self.len();
        self.bars[..n].iter().sum::<f32>() + BAR_GAP * n.saturating_sub(1) as f32
    }
}

/// Map a strip x (logical px, strip coordinates) onto the column map, piecewise linear:
/// inside a column proportionally to its bar, across a gap between two columns proportionally
/// to the [`BAR_GAP`], and beyond the ends as if a further gap (`edge_gap`) followed: niri
/// keeps one layout gap between the first / last column and the working area's edge, so a
/// view edge there maps like any other gap, to [`BAR_GAP`] outside the bar. (At the column's
/// own scale the same 12 px would be a fraction of a pixel, and a frame around a fully visible
/// column would sit asymmetrically: tight at the end, a whole gap wide where the next column
/// begins.) Past `edge_gap` the same scale goes on.
pub fn strip_to_map(x: f64, geo: &MapGeometry) -> f32 {
    let n = geo.len();
    if n == 0 {
        return 0.0;
    }
    let (lefts, widths, bars) = (geo.lefts, geo.widths, geo.bars);
    let mut bar_left = Vec::with_capacity(n);
    let mut acc = 0.0f32;
    for b in &bars[..n] {
        bar_left.push(acc);
        acc += b + BAR_GAP;
    }
    let scale = |i: usize| if widths[i] > 0.0 { bars[i] as f64 / widths[i] } else { 0.0 };
    // map px per strip px beyond the ends
    let edge = |i: usize| if geo.edge_gap > 0.0 { f64::from(BAR_GAP) / geo.edge_gap } else { scale(i) };
    if x < lefts[0] {
        return bar_left[0] + ((x - lefts[0]) * edge(0)) as f32;
    }
    for i in 0..n {
        let (l, r) = (lefts[i], lefts[i] + widths[i]);
        if x <= r {
            return bar_left[i] + ((x - l).max(0.0) * scale(i)) as f32;
        }
        if i + 1 < n && x < lefts[i + 1] {
            let gap = lefts[i + 1] - r;
            let f = if gap > 0.0 { ((x - r) / gap) as f32 } else { 0.0 };
            return bar_left[i] + bars[i] + f * BAR_GAP;
        }
    }
    let last = n - 1;
    bar_left[last] + bars[last] + ((x - lefts[last] - widths[last]) * edge(last)) as f32
}

/// The viewport frame on the map: the strip interval `[view_left, view_left + view_w]` the
/// working area shows, as the frame's outer edges `(left, right)` in map px (bars start at 0).
/// A fully visible column lies inside with the same room on both sides, a partly visible
/// one is cut at the matching share of its bar, and the frame never leaves
/// `[-FRAME_PAD, width + FRAME_PAD]` (a view scrolled past an end, or wider than the strip).
pub fn viewport_to_map(view_left: f64, view_w: f64, geo: &MapGeometry) -> (f32, f32) {
    let (lo, hi) = (-FRAME_PAD, geo.width() + FRAME_PAD);
    let a = strip_to_map(view_left, geo).clamp(lo, hi);
    let b = strip_to_map(view_left + view_w, geo).clamp(a, hi);
    // never thinner than its two lines, and still inside the box
    let b = b.max(a + 2.0 * FRAME_LINE);
    if b > hi { (hi - 2.0 * FRAME_LINE, hi) } else { (a, b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(index: usize, width: f64, focused: bool) -> HeaderColumn {
        HeaderColumn { index, first_window: index as u64, tiles: 1, width, focused }
    }

    #[test]
    fn bars_follow_the_mockup_scale() {
        // desk-05: widths 442 624 927 624 442 in a 1492 working area → 31/44/66/44/31.
        let cols: Vec<_> = [442.0, 624.0, 927.0, 624.0, 442.0].iter().enumerate().map(|(i, w)| col(i + 1, *w, i == 2)).collect();
        let bars = bar_widths(&cols, 1492.0, 1000.0);
        assert_eq!(bars.iter().map(|b| b.round() as i32).collect::<Vec<_>>(), vec![31, 44, 66, 44, 31]);
        // Too many columns: scaled down to the cap, gaps kept.
        let many: Vec<_> = (1..=40).map(|i| col(i, 1492.0, false)).collect();
        let bars = bar_widths(&many, 1492.0, 400.0);
        let total: f32 = bars.iter().sum::<f32>() + BAR_GAP * 39.0;
        assert!((total - 400.0).abs() < 1.0, "{total}");
    }

    /// 1920 px output, rail 64, layout gap 12: the working area is 1856 wide and starts at 64.
    const AREA_LEFT: f64 = 64.0;
    const WORKING_W: f64 = 1856.0;
    const GAP: f64 = 12.0;

    /// A strip of columns `widths` wide with the layout gap between them, their bars scaled
    /// like the panel does, and the frame for a view scrolled to `view_offset` (workspace view
    /// coordinates, as niri reports them). Returns (bars' left edges, bars, frame).
    fn frame_for(widths: &[f64], view_offset: f64) -> (Vec<f32>, Vec<f32>, (f32, f32)) {
        let mut lefts = Vec::new();
        let mut x = 0.0;
        for w in widths {
            lefts.push(x);
            x += w + GAP;
        }
        let cols: Vec<_> = widths.iter().enumerate().map(|(i, w)| col(i + 1, *w, false)).collect();
        let bars = bar_widths(&cols, WORKING_W, 10_000.0);
        let geo = MapGeometry { lefts: &lefts, widths, bars: &bars, edge_gap: GAP };
        let frame = viewport_to_map(view_offset + AREA_LEFT, WORKING_W, &geo);
        let mut bar_lefts = Vec::new();
        let mut acc = 0.0;
        for b in &bars {
            bar_lefts.push(acc);
            acc += b + BAR_GAP;
        }
        (bar_lefts, bars, frame)
    }

    fn assert_close(a: f32, b: f32, what: &str) {
        assert!((a - b).abs() < 0.01, "{what}: {a} vs {b}");
    }

    #[test]
    fn strip_coordinates_map_piecewise() {
        let lefts = [0.0, 454.0, 1090.0];
        let widths = [442.0, 624.0, 927.0];
        let bars = [31.0, 44.0, 66.0];
        let geo = MapGeometry { lefts: &lefts, widths: &widths, bars: &bars, edge_gap: 12.0 };
        assert_eq!(strip_to_map(0.0, &geo), 0.0);
        assert_close(strip_to_map(442.0, &geo), 31.0, "end of column 1");
        // Middle of the gap between columns 1 and 2 -> middle of the 3px gap.
        assert_close(strip_to_map(448.0, &geo), 32.5, "mid gap");
        assert_close(strip_to_map(454.0, &geo), 34.0, "start of column 2");
        // End of the last column, and one layout gap beyond each end -> one bar gap.
        let end = 31.0 + 3.0 + 44.0 + 3.0 + 66.0;
        assert_close(strip_to_map(2017.0, &geo), end, "end of the strip");
        assert_close(strip_to_map(2029.0, &geo), end + BAR_GAP, "one gap past the end");
        assert_close(strip_to_map(-12.0, &geo), -BAR_GAP, "one gap before the start");
        assert_close(geo.width(), end, "width");
        assert_eq!(strip_to_map(5.0, &MapGeometry { lefts: &[], widths: &[], bars: &[], edge_gap: 12.0 }), 0.0);
        // Without a known gap the end column's own scale goes on.
        let flat = MapGeometry { edge_gap: 0.0, ..geo };
        assert_close(strip_to_map(-100.0, &flat), -100.0 * 31.0 / 442.0, "end column scale");
    }

    #[test]
    fn one_full_width_column_is_framed_with_equal_room() {
        // the column is the working area less one gap each side; niri scrolls it to -(64 + 12)
        let w = [WORKING_W - 2.0 * GAP];
        let (_, bars, (a, b)) = frame_for(&w, -(AREA_LEFT + GAP));
        assert_close(bars[0], 1832.0 / 1856.0 * MAP_FULL, "bar");
        assert_close(a, -FRAME_PAD, "left");
        assert_close(b, bars[0] + FRAME_PAD, "right");
        assert_close(0.0 - a, b - bars[0], "same room left and right");
    }

    #[test]
    fn first_column_focused_with_neighbours_beyond_the_edge() {
        // the user's screen: 4 columns, the first one fills the working area, the second
        // begins exactly where the view ends
        let w = [1832.0, 898.0, 898.0, 898.0];
        let (lefts, bars, (a, b)) = frame_for(&w, -(AREA_LEFT + GAP));
        assert_close(a, -FRAME_PAD, "left");
        assert_close(b, bars[0] + FRAME_PAD, "right");
        assert_close(0.0 - a, b - bars[0], "same room left and right");
        // the frame ends where the next bar begins, it does not run into it
        assert!(b <= lefts[1] + 0.001, "{b} vs {}", lefts[1]);
    }

    #[test]
    fn last_column_focused_is_framed_symmetrically() {
        // a full-width last column, niri scrolls it to the right edge of the working area (one gap in)
        let w = [900.0, 900.0, 900.0, 1832.0];
        let strip_end = w.iter().sum::<f64>() + 3.0 * GAP;
        let vo = strip_end + GAP - WORKING_W - AREA_LEFT;
        let (lefts, bars, (a, b)) = frame_for(&w, vo);
        let (l, r) = (lefts[3], lefts[3] + bars[3]);
        assert_close(b, r + FRAME_PAD, "one frame pad past the last bar");
        assert_close(a, l - FRAME_PAD, "and one before its start");
        assert_close(l - a, b - r, "same room left and right");
        assert_close(b, bars.iter().sum::<f32>() + 3.0 * BAR_GAP + FRAME_PAD, "the end of the box");
        // a narrower last column: its right side is the same, the left reaches into the one before
        let w = [900.0, 900.0, 900.0, 600.0];
        let strip_end = w.iter().sum::<f64>() + 3.0 * GAP;
        let (lefts, bars, (a, b)) = frame_for(&w, strip_end + GAP - WORKING_W - AREA_LEFT);
        assert_close(b, lefts[3] + bars[3] + FRAME_PAD, "right of a narrow last column");
        assert!(a < lefts[3] - FRAME_PAD, "{a}: the neighbour to the left is cut, not the focused column");
    }

    #[test]
    fn a_narrow_focused_column_in_the_middle_cuts_its_neighbours_proportionally() {
        let w = [1500.0, 1500.0, 300.0, 1500.0, 1500.0];
        let col3 = 1500.0 + GAP + 1500.0 + GAP;
        let vo = col3 + 150.0 - (AREA_LEFT + WORKING_W / 2.0);
        let (lefts, bars, (a, b)) = frame_for(&w, vo);
        assert!(a < lefts[2] && b > lefts[2] + bars[2], "the focused bar is inside the frame");
        // the left edge is inside column 2: the share of it that is cut off
        let cut = (vo + AREA_LEFT) - (1500.0 + GAP);
        assert_close(a, lefts[1] + (cut / 1500.0) as f32 * bars[1], "left edge cuts column 2");
        assert!(a > lefts[1] && a < lefts[1] + bars[1]);
        // the right edge is inside column 4: the share of it that shows
        let shown = (vo + AREA_LEFT + WORKING_W) - (col3 + 300.0 + GAP);
        assert_close(b, lefts[3] + (shown / 1500.0) as f32 * bars[3], "right edge cuts column 4");
        assert!(b > lefts[3] && b < lefts[3] + bars[3]);
    }

    #[test]
    fn a_view_scrolled_past_either_end_stays_inside_the_map() {
        let w = [1832.0, 898.0, 898.0, 898.0];
        let total = w.iter().sum::<f64>() + 3.0 * GAP;
        for vo in [-5000.0, -300.0, total, total + 3000.0, 1e9, -1e9] {
            let (_, bars, (a, b)) = frame_for(&w, vo);
            let width = bars.iter().sum::<f32>() + 3.0 * BAR_GAP;
            assert!(a >= -FRAME_PAD - 0.001 && b <= width + FRAME_PAD + 0.001, "vo {vo}: {a}..{b}");
            assert!(b - a >= 2.0 * FRAME_LINE - 0.001, "vo {vo}: a frame is at least its two lines wide");
        }
        // overscrolled to the left (the rubber band): the frame hugs the start, to the right: the end
        let (_, _, (a, _)) = frame_for(&w, -5000.0);
        assert_close(a, -FRAME_PAD, "left end");
        let (_, bars, (_, b)) = frame_for(&w, total + 3000.0);
        assert_close(b, bars.iter().sum::<f32>() + 3.0 * BAR_GAP + FRAME_PAD, "right end");
        // a strip narrower than the view: the whole map
        let (_, bars, (a, b)) = frame_for(&[300.0, 300.0], -(AREA_LEFT + 700.0));
        assert_close(a, -FRAME_PAD, "narrow strip left");
        assert_close(b, bars.iter().sum::<f32>() + BAR_GAP + FRAME_PAD, "narrow strip right");
    }
}
