//! Rail geometry (kit/mock Rail.png, `ashd.css` "Rail"): the prism's cell, then a cell per
//! workspace, without gaps. The hover card is not on a board: it takes the popup's sizes.

use ashd_tokens::metrics::{bar, control, popup};

/// The prism: 22 px in a cell 72 high; the workspaces start under it.
pub const PRISM_ICON: f32 = 22.0;
pub const CELLS_TOP: f32 = bar::PRISM_H;
pub const CELL_H: f32 = bar::WORKSPACE_H;
/// The tick of the current entry, centred on it.
pub const TICK_H: f32 = bar::RAIL_TICK_H;

/// Height of the entry of a fullscreen workspace: less than a desk's cell, so it reads as
/// belonging to the desk above it.
pub const FS_H: f32 = 34.0;
/// The app glyph of the fullscreen window.
pub const FS_ICON: f32 = 16.0;
/// Connector (a 1 px elbow) from the desk above to the glyph: x of its stem inside the rail, how
/// far it reaches up into the desk's cell, the length of its foot.
pub const FS_STEM_X: f32 = 14.0;
pub const FS_STEM_UP: f32 = 6.0;
pub const FS_FOOT: f32 = 8.0;

/// The hover card: 16 right of the rail (the bridge the pointer crosses), its top 4 above the
/// entry's.
pub const FLYOUT_OFFSET_X: f32 = 16.0;
pub const FLYOUT_OFFSET_Y: f32 = -4.0;
pub const FLYOUT_W: f32 = 268.0;
/// Side padding of its text; the rows' plates reach further out, their text stands under it.
pub const FLYOUT_PAD: f32 = popup::PAD;
pub const FLYOUT_LIST_PAD: f32 = 8.0;
pub const FLYOUT_PAD_Y: f32 = 14.0;
pub const FLYOUT_GAP: f32 = 10.0;
pub const FLYOUT_TITLE_H: f32 = 20.0;
/// The columns of a strip as cells of the bar's map; a canvas gets a map that needs more height.
pub const STRIP_H: f32 = 12.0;
pub const STRIP_GAP: f32 = 3.0;
pub const CANVAS_MAP_H: f32 = 48.0;
pub const ACTION_GAP: f32 = 6.0;
/// Rows drawn before the list is cut (keeps the card on screen).
pub const MAX_ROWS: usize = 12;

/// Pixels of smooth (touchpad) scrolling that count as one workspace step. GPUI's
/// Wayland backend scales axis values ×3, so this is ~80 raw axis units: one deliberate
/// swipe = one workspace. Mouse wheels arrive as `Lines` (one step per notch).
pub const SCROLL_STEP_PX: f32 = 240.0;

/// Height of an entry: a desk's cell, or the compact fullscreen entry.
pub fn entry_h(fullscreen: bool) -> f32 {
    if fullscreen { FS_H } else { CELL_H }
}

/// `(top, height)` of every entry, from the top of the first; `fullscreen[i]` says entry `i` is a
/// fullscreen workspace's.
pub fn entry_boxes(fullscreen: impl IntoIterator<Item = bool>) -> Vec<(f32, f32)> {
    let mut y = 0.0;
    fullscreen
        .into_iter()
        .map(|fs| {
            let (top, h) = (y, entry_h(fs));
            y += h;
            (top, h)
        })
        .collect()
}

/// Room for the entries on a rail `height` high: down to the bar, also where the surface goes on
/// under it to the bottom of the output (`output_h`).
pub fn entries_room(height: f32, output_h: Option<f32>, bar_h: f32) -> f32 {
    let above_bar = output_h.map_or(height, |h| h - bar_h);
    (height.min(above_bar) - CELLS_TOP).max(0.0)
}

/// How far the entries are scrolled up so that all of the `active` box shows in `room` px, starting
/// from `scrolled`: nothing moves while it shows, and there is never an empty end.
pub fn keep_visible(scrolled: f32, active: Option<(f32, f32)>, total: f32, room: f32) -> f32 {
    let mut at = scrolled;
    if let Some((top, h)) = active {
        at = at.max(top + h - room).min(top);
    }
    at.min(total - room).max(0.0)
}

/// What the hover card shows, as far as its height depends on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Card {
    /// Title, one window, "Leave fullscreen".
    Fullscreen,
    /// Title, columns or canvas map, windows, actions.
    Desk { rows: usize, canvas: bool },
}

/// Height of the card (for keeping it above the bar).
pub fn flyout_height(card: Card) -> f32 {
    let (rows, preview) = match card {
        Card::Fullscreen => (1, 0.0),
        Card::Desk { rows, canvas } => (rows.max(1), FLYOUT_GAP + if canvas { CANVAS_MAP_H } else { STRIP_H }),
    };
    let border = 2.0;
    border
        + FLYOUT_PAD_Y
        + FLYOUT_TITLE_H
        + preview
        + FLYOUT_GAP
        + rows as f32 * control::ITEM_H
        + FLYOUT_GAP
        + 1.0
        + FLYOUT_PAD_Y
        + control::BUTTON_SM_H
        + FLYOUT_PAD_Y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_stand_where_the_board_has_them() {
        // Rail.png: the digits of 1..6 are centred on y 94, 138, 182, 226, 270, 314
        let mid = |(top, h): (f32, f32)| CELLS_TOP + top + h / 2.0;
        assert_eq!(entry_boxes([false; 6]).into_iter().map(mid).collect::<Vec<_>>(), vec![94.0, 138.0, 182.0, 226.0, 270.0, 314.0]);
    }

    #[test]
    fn a_fullscreen_entry_is_compact_and_pushes_the_rest_by_its_height() {
        let boxes = entry_boxes([false, true, false]);
        assert_eq!(boxes, vec![(0.0, 44.0), (44.0, 34.0), (78.0, 44.0)]);
        // subordinate, and the tick fits
        const { assert!(TICK_H < FS_H && FS_H < CELL_H * 0.8) };
    }

    #[test]
    fn the_current_workspace_stays_in_sight() {
        // Main: 1028 px of rail, 21 cells
        let room = 1028.0 - CELLS_TOP;
        let total = |n: usize| n as f32 * CELL_H;
        let cell = |n: usize| Some(((n - 1) as f32 * CELL_H, CELL_H));
        assert_eq!(keep_visible(0.0, cell(6), total(6), room), 0.0);
        assert_eq!(keep_visible(0.0, cell(21), total(21), room), 0.0);
        // the last of 25: scrolled to the end; back at 20 nothing moves, at 1 it is the start
        let end = total(25) - room;
        assert_eq!(keep_visible(0.0, cell(25), total(25), room), end);
        assert_eq!(keep_visible(end, cell(20), total(25), room), end);
        assert_eq!(keep_visible(end, cell(1), total(25), room), 0.0);
        // workspaces went away: no empty end
        assert_eq!(keep_visible(end, cell(5), total(6), room), 0.0);
        assert_eq!(keep_visible(end, None, total(25), room), end);
    }

    #[test]
    fn entries_end_above_the_bar_however_far_the_surface_reaches() {
        assert_eq!(entries_room(1028.0, Some(1080.0), 52.0), 956.0);
        assert_eq!(entries_room(1080.0, Some(1080.0), 52.0), 956.0);
        assert_eq!(entries_room(1028.0, None, 52.0), 956.0);
        assert_eq!(entries_room(0.0, Some(1080.0), 52.0), 0.0, "before the first configure");
    }

    #[test]
    fn the_fullest_card_fits_above_the_bar() {
        // on the lower of the two screens
        let h = flyout_height(Card::Desk { rows: MAX_ROWS, canvas: true });
        assert!(h < 1080.0 - 52.0 - 2.0 * popup::GAP, "{h}");
        assert!(flyout_height(Card::Fullscreen) < flyout_height(Card::Desk { rows: 1, canvas: false }));
        assert_eq!(flyout_height(Card::Desk { rows: 0, canvas: false }), flyout_height(Card::Desk { rows: 1, canvas: false }));
    }
}
