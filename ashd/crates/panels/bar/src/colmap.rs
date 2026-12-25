//! The column map (kit/mock Bar.png): a cell per column of the strip, as wide as the column is on
//! the screen; the focused one filled, the ones on the screen with a brighter border.
//!
//! Inputs: the columns of `NiriState::strip(ws)` and the live view of the strip
//! (`NiriHandle::subscribe_views`). `view_offset` is in workspace view coordinates whose x = 0
//! is the output's left edge, so the working area starts at `view_offset + rail width`.

/// A cell: 12 high, 3 apart.
pub const CELL_H: f32 = 12.0;
pub const CELL_GAP: f32 = 3.0;
/// Width of the cell of a column exactly as wide as the working area (the board: 1856 / 17.5).
pub const MAP_FULL: f32 = 106.0;
const CELL_MIN: f32 = 6.0;
/// The least a cell can be: its two borders.
const CELL_FLOOR: f32 = 2.0;
/// A column counts as on the screen when more of it than this shows.
const SEEN_MIN: f64 = 40.0;

#[derive(Clone, Debug, PartialEq)]
pub struct HeaderColumn {
    pub first_window: u64,
    pub width: f64,
    pub focused: bool,
    pub seen: bool,
}

/// Cell widths for `columns` (px), scaled down to fit `max_total` with their gaps. Empty when
/// even the narrowest cells would not fit: the count alone says it then.
pub fn bar_widths(columns: &[HeaderColumn], working_w: f64, max_total: f32) -> Vec<f32> {
    let n = columns.len() as f32;
    let gaps = CELL_GAP * (n - 1.0).max(0.0);
    if gaps + n * CELL_FLOOR > max_total {
        return Vec::new();
    }
    let ww = working_w.max(1.0);
    let mut w: Vec<f32> = columns.iter().map(|c| ((c.width / ww) as f32 * MAP_FULL).max(CELL_MIN)).collect();
    let total: f32 = w.iter().sum();
    if total + gaps > max_total {
        let k = (max_total - gaps) / total;
        for x in &mut w {
            *x = (*x * k).max(CELL_FLOOR);
        }
    }
    w
}

/// Is the column `width` wide at strip x `x` on the screen, with the working area showing
/// `view_w` from `view_left` on?
pub fn column_seen(x: f64, width: f64, view_left: f64, view_w: f64) -> bool {
    let shown = (x + width).min(view_left + view_w) - x.max(view_left);
    // (a column narrower than twice that is seen when half of it is)
    shown > SEEN_MIN.min(width / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cols(widths: &[f64]) -> Vec<HeaderColumn> {
        widths.iter().map(|w| HeaderColumn { first_window: 1, width: *w, focused: false, seen: false }).collect()
    }

    #[test]
    fn cells_follow_the_mockup_scale() {
        // Bar.png: 26, 52 and 34 px for columns of 448, 910 and 595 on 1856
        let cells = bar_widths(&cols(&[448.0, 910.0, 595.0]), 1856.0, 1000.0);
        assert_eq!(cells.iter().map(|b| b.round() as i32).collect::<Vec<_>>(), vec![26, 52, 34]);
        let cells = bar_widths(&cols(&[442.0, 624.0, 927.0, 624.0, 442.0]), 1492.0, 1000.0);
        assert_eq!(cells.iter().map(|b| b.round() as i32).collect::<Vec<_>>(), vec![31, 44, 66, 44, 31]);
        // Too many columns: scaled down to the cap, gaps kept.
        let cells = bar_widths(&cols(&[1492.0; 40]), 1492.0, 400.0);
        let total: f32 = cells.iter().sum::<f32>() + CELL_GAP * 39.0;
        assert!((total - 400.0).abs() < 1.0, "{total}");
        // More than there are pixels for: no map.
        assert!(bar_widths(&cols(&[1492.0; 100]), 1492.0, 400.0).is_empty());
        assert!(bar_widths(&[], 1492.0, 400.0).is_empty());
    }

    /// 1920 px output, rail 64, layout gap 12: the working area is 1856 wide and starts at 64.
    const AREA_LEFT: f64 = 64.0;
    const WORKING_W: f64 = 1856.0;
    const GAP: f64 = 12.0;

    /// Which columns of a strip of `widths` show with the view scrolled to `view_offset`
    /// (workspace view coordinates, as niri reports them).
    fn seen(widths: &[f64], view_offset: f64) -> Vec<bool> {
        let mut x = 0.0;
        widths
            .iter()
            .map(|w| {
                let s = column_seen(x, *w, view_offset + AREA_LEFT, WORKING_W);
                x += w + GAP;
                s
            })
            .collect()
    }

    #[test]
    fn one_full_width_column_is_seen() {
        assert_eq!(seen(&[WORKING_W - 2.0 * GAP], -(AREA_LEFT + GAP)), [true]);
    }

    #[test]
    fn first_column_focused_with_neighbours_beyond_the_edge() {
        // the second column begins exactly where the view ends
        assert_eq!(seen(&[1832.0, 898.0, 898.0, 898.0], -(AREA_LEFT + GAP)), [true, false, false, false]);
    }

    #[test]
    fn last_column_focused() {
        let end = |w: &[f64]| w.iter().sum::<f64>() + 3.0 * GAP + GAP - WORKING_W - AREA_LEFT;
        let w = [900.0, 900.0, 900.0, 1832.0];
        assert_eq!(seen(&w, end(&w)), [false, false, false, true]);
        // a narrower last column: 320 px of the second show too
        let w = [900.0, 900.0, 900.0, 600.0];
        assert_eq!(seen(&w, end(&w)), [false, true, true, true]);
    }

    #[test]
    fn a_narrow_focused_column_in_the_middle_shows_its_cut_neighbours() {
        let w = [1500.0, 1500.0, 300.0, 1500.0, 1500.0];
        let col3 = 2.0 * (1500.0 + GAP);
        assert_eq!(seen(&w, col3 + 150.0 - (AREA_LEFT + WORKING_W / 2.0)), [false, true, true, true, false]);
    }

    #[test]
    fn a_view_scrolled_past_either_end_shows_what_is_there() {
        let w = [1832.0, 898.0, 898.0, 898.0];
        let total = w.iter().sum::<f64>() + 3.0 * GAP;
        assert_eq!(seen(&w, -300.0 - AREA_LEFT), [true, false, false, false]);
        for vo in [-5000.0, total, 1e9, -1e9] {
            assert_eq!(seen(&w, vo), [false; 4], "{vo}");
        }
        // a strip narrower than the view: all of it
        assert_eq!(seen(&[300.0, 300.0], -(AREA_LEFT + 700.0)), [true, true]);
    }

    #[test]
    fn a_sliver_does_not_count() {
        assert!(!column_seen(0.0, 900.0, 860.0, 1856.0), "40 px");
        assert!(column_seen(0.0, 900.0, 859.0, 1856.0), "41 px");
        assert!(column_seen(0.0, 60.0, 25.0, 1856.0), "more than half of a narrow one");
    }
}
