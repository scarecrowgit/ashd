//! Geometry and timing of the search surface, the canvas map and the edge hints: the numbers of
//! the boards Overview and CanvasMap (1920×1080, rail 64, bar 52), in output-local px.

/// The search line of both: x from the left edge of the output, y, the space on its right, height
/// with its hairline.
pub const ASK_LEFT: f32 = 96.0;
pub const ASK_TOP: f32 = 32.0;
pub const ASK_RIGHT: f32 = 32.0;
pub const ASK_H: f32 = 52.0;
pub const CARET_H: f32 = 26.0;
/// The key hints: their top is this far above the bar.
pub const HINTS_UP: f32 = 44.0;
/// Between a toast and the hints that stepped aside for it.
pub const HINTS_GAP: f32 = 20.0;
/// The matches under the overview's field (without the captions of an overview in rows).
pub const RESULTS_TOP: f32 = ASK_TOP + ASK_H + 8.0;
pub const RESULTS_W: f32 = 420.0;
pub const RESULTS_MAX: usize = 6;

/// Canvas map: the plane stands between the search line and the hints (y 112 to 66 above the bar)
/// and ends this far left of the views.
pub const PLANE_TOP: f32 = 112.0;
pub const PLANE_BOTTOM: f32 = 66.0;
pub const PLANE_GAP: f32 = 32.0;
/// Room for what stands outside the windows: the frame of a group (16) and its name (24 above).
pub const GROUP_PAD: f32 = 16.0;
pub const GROUP_NAME_UP: f32 = 24.0;
/// The view is never drawn wider than this share of the plane: a canvas with one window on it is
/// still a map.
pub const VIEW_SHARE: f32 = 0.5;
/// The views: x 1400 at 1920. A narrower output takes the width from the space on their right.
pub const VIEWS_TOP: f32 = 176.0;
pub const VIEWS_W: f32 = 264.0;
pub const VIEWS_RIGHT: f32 = 256.0;
pub const VIEWS_RIGHT_MIN: f32 = 32.0;
pub const VIEW_ROW_H: f32 = 44.0;
/// The plate of a row under the pointer reaches this far out of it on both sides.
pub const PLATE_OUT: f32 = 12.0;
/// The dots of the plane.
pub const DOT_STEP: f32 = 16.0;
pub const DOT: f32 = 2.0;
/// A tile shows its glyph and title from this size, the glyph alone from that.
pub const TILE_TITLE: (f32, f32) = (64.0, 34.0);
pub const TILE_GLYPH: (f32, f32) = (22.0, 22.0);
/// The mark of a pinned window stands in the lower corner of a tile from this size.
pub const TILE_PIN: (f32, f32) = (40.0, 56.0);
/// The jump trail shows the last N jumps.
pub const TRAIL_LEN: usize = 8;
/// Toast lifetime.
pub const TOAST_MS: u64 = 2600;

/// Edge hints: chip height, distance from the main area's edge, gap between stacked chips.
pub const HINT_H: f32 = 28.0;
pub const HINT_MARGIN: f32 = 14.0;
pub const HINT_STACK_GAP: f32 = 6.0;

/// The left edge of the views on an output `w` wide.
pub fn views_left(w: f32) -> f32 {
    let right = (VIEWS_RIGHT - (1920.0 - w).max(0.0)).max(VIEWS_RIGHT_MIN);
    w - right - VIEWS_W
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Board CanvasMap, and the Surface (1664 wide).
    #[test]
    fn the_views_keep_their_width() {
        assert_eq!(views_left(1920.0), 1400.0);
        assert_eq!(views_left(1664.0), 1368.0);
        assert_eq!(views_left(2560.0), 2040.0);
    }
}
