//! Rail geometry measured on the desktop board (line numbers of `docs/design/pages/desk-05-*.html`).
//! The rail width comes from the theme (`t.rail_w`).

use ashd_tokens::metrics::{self, classic};

/// Gap between workspace buttons (desk-05 l.21 `gap: 6px`).
pub const BUTTON_GAP: f32 = classic::RAIL_BUTTON_GAP;
/// First button top (l.21 `top: 64px`).
pub const BUTTONS_TOP: f32 = classic::RAIL_BUTTONS_TOP;
/// Header: mono 12/500 (l.20).
pub const HEADER_SIZE: f32 = 12.0;

// ── the button (desk-05 l.22–32): 64 × 56 ──
/// Gap number ↔ dots inside a button (l.22 `gap: 6px`).
pub const BUTTON_INNER_GAP: f32 = 6.0;
/// Workspace number: mono 15 (l.23).
pub const NUMBER_SIZE: f32 = 15.0;
/// Window-count dots: 3×3, gap 3 (l.24–25); at most this many are drawn.
pub const DOT: f32 = 3.0;
pub const DOT_GAP: f32 = 3.0;
pub const MAX_DOTS: usize = 8;
/// Active marker: 2px bar at the left edge, inset 10 top/bottom (l.32).
pub const ACTIVE_BAR_W: f32 = 2.0;
pub const ACTIVE_BAR_INSET: f32 = 10.0;

// ── fullscreen entry: a compact row under its origin desk ──
/// Height of the entry of a fullscreen workspace: much smaller than a desk button, so it
/// reads as belonging to the desk above it.
pub const FS_H: f32 = 34.0;
/// The app icon of the fullscreen window.
pub const FS_ICON: f32 = 16.0;
/// Connector (a 1 px elbow in `line`, `accent` while active) from the desk above to the icon:
/// x of its vertical stem inside the rail, and the length of the horizontal foot.
pub const FS_STEM_X: f32 = 14.0;
pub const FS_FOOT: f32 = 8.0;
/// The active marker of a fullscreen entry is inset this much top and bottom (a desk's is
/// [`ACTIVE_BAR_INSET`]).
pub const FS_BAR_INSET: f32 = 7.0;

/// "New workspace" button: 36×36 dashed, 14 from the bottom, 14px plus.
pub const NEW_BUTTON: f32 = 36.0;
pub const NEW_BUTTON_BOTTOM: f32 = 14.0;
pub const NEW_ICON: f32 = 14.0;

/// Flyout (l.79–80): wrapper at `left: rail_w; padding-left: 16px`, card 268 wide, padding 12,
/// gap 10, top = button top − 4.
pub const FLYOUT_OFFSET_X: f32 = 16.0;
pub const FLYOUT_OFFSET_Y: f32 = -4.0;
pub const FLYOUT_W: f32 = classic::RAIL_FLYOUT_W;
pub const FLYOUT_PAD: f32 = 12.0;
pub const FLYOUT_GAP: f32 = 10.0;
/// Flyout meta label ("scroll · 6 cols") and row index: mono 10 (l.83, l.100).
pub const FLYOUT_META_SIZE: f32 = 10.0;
/// Column-proportion strip: 26 high segments, gap 3 (l.85–86).
pub const STRIP_H: f32 = 26.0;
pub const STRIP_GAP: f32 = 3.0;
/// Window rows: 30 high, padding 0 10, gap 10, 14px glyph, list gap 1 (l.91–93).
pub const ROW_GAP: f32 = 1.0;
pub const ROW_ICON: f32 = metrics::icon_size::DENSE;
/// Action buttons: 28 high, gap 6, sans 11.5, separated by a top border + 10 padding (l.111–112).
pub const ACTION_H: f32 = 28.0;
pub const ACTION_GAP: f32 = 6.0;
pub const ACTION_TEXT: f32 = 11.5;
/// Flyout rows drawn before the list is cut (keeps the card on screen).
pub const MAX_ROWS: usize = 12;

/// Rail-local y of workspace button `index` when every entry is a desk.
#[cfg(test)]
fn button_top(index: usize) -> f32 {
    BUTTONS_TOP + index as f32 * (classic::RAIL_BUTTON + BUTTON_GAP)
}

/// Height of an entry: a desk button, or the compact fullscreen entry.
pub fn entry_h(fullscreen: bool) -> f32 {
    if fullscreen { FS_H } else { classic::RAIL_BUTTON }
}

/// Rail-local `(top, height)` of every entry; `fullscreen[i]` says entry `i` is a fullscreen
/// workspace's.
pub fn entry_boxes(fullscreen: &[bool]) -> Vec<(f32, f32)> {
    let mut y = BUTTONS_TOP;
    fullscreen
        .iter()
        .map(|&fs| {
            let h = entry_h(fs);
            let top = y;
            y += h + BUTTON_GAP;
            (top, h)
        })
        .collect()
}

/// Height of the flyout card of a fullscreen workspace: title, one window row, one action.
pub fn flyout_height_fullscreen() -> f32 {
    2.0 * FLYOUT_PAD + metrics::type_scale::TITLE.1 + FLYOUT_GAP + metrics::ROW_H + FLYOUT_GAP + 1.0 + FLYOUT_GAP + ACTION_H + 2.0
}

/// Height of a flyout card with `rows` window rows (for keeping it on screen).
pub fn flyout_height(rows: usize) -> f32 {
    let list = if rows == 0 { metrics::ROW_H } else { rows as f32 * metrics::ROW_H + (rows - 1) as f32 * ROW_GAP };
    2.0 * FLYOUT_PAD
        + metrics::type_scale::TITLE.1
        + FLYOUT_GAP
        + STRIP_H
        + FLYOUT_GAP
        + list
        + FLYOUT_GAP
        + 1.0
        + FLYOUT_GAP
        + ACTION_H
        + 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flyout_tops_match_the_board() {
        // desk-05: 60, 122, 184, 246, 308.
        let tops: Vec<f32> = (0..5).map(|i| button_top(i) + FLYOUT_OFFSET_Y).collect();
        assert_eq!(tops, vec![60.0, 122.0, 184.0, 246.0, 308.0]);
    }

    #[test]
    fn desks_keep_their_board_positions_and_a_fullscreen_entry_is_compact() {
        // no fullscreen entry: exactly the measured positions
        let boxes = entry_boxes(&[false; 4]);
        assert_eq!(boxes.iter().map(|b| b.0).collect::<Vec<_>>(), (0..4).map(button_top).collect::<Vec<_>>());
        // one in the middle pushes what follows by its own height + gap, nothing else
        let with = entry_boxes(&[false, true, false]);
        assert_eq!(with[0], boxes[0]);
        assert_eq!(with[1], (button_top(1), FS_H));
        assert_eq!(with[2].0, button_top(1) + FS_H + BUTTON_GAP);
        const { assert!(FS_H < classic::RAIL_BUTTON * 0.75) }; // visually subordinate
    }

    #[test]
    fn sizes_match_the_board() {
        assert_eq!((FLYOUT_OFFSET_X, FLYOUT_W, classic::RAIL_BUTTON), (16.0, 268.0, 56.0));
    }
}
