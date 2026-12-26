//! Geometry of the boards `Lock*` and `Login*` (`Lock.dc.html`, `.s-lock` in `ashd.css`),
//! 1920×1080, CSS px. `x` of the column and every `y` of it are taken from the middle of the
//! screen, the top and foot rows from its edges; [`fit_height`] scales the whole.

use ashd_tokens::metrics::radius;

/// Design board.
pub const BOARD_W: f64 = 1920.0;
pub const BOARD_H: f64 = 1080.0;

/// The column: 480 wide, its left edge at 722 of 1920 (2 px right of centred, as drawn).
pub const COL_W: f64 = 480.0;
pub const COL_LEFT: f64 = 722.0 - BOARD_W / 2.0;

/// A `y` of the board on a screen `dh` high.
pub fn from_middle(board_y: f64, dh: f64) -> f64 {
    board_y - BOARD_H / 2.0 + dh / 2.0
}

/// Lock: clock 706,268 (208 px, 500, line 1, −.055em), date 722,486 (18/24), hint 722,638.
pub const CLOCK_DX: f64 = 706.0 - 722.0;
pub const CLOCK_Y: f64 = 268.0;
pub const CLOCK_SIZE: f32 = 208.0;
pub const CLOCK_TRACKING_EM: f32 = -0.055;
pub const DATE_Y: f64 = 486.0;
pub const DATE_SIZE: f32 = 18.0;
pub const DATE_LINE: f32 = 24.0 / 18.0;
pub const HINT_Y: f64 = 638.0;

/// The gate (`gate.rs`): `--y` 648 on the lock, 556 on the login, the box starts 28 above.
pub const LOCK_GATE_Y: f64 = 648.0 - 28.0;
pub const LOGIN_GATE_Y: f64 = 556.0 - 28.0;
/// The word row, its 1 px bottom line included.
pub const ROW_H: f64 = 56.0;
pub const ROW_GAP: f64 = 14.0;
pub const ASK_SIZE: f32 = 18.0;
pub const DOT_SIZE: f32 = 24.0;
pub const DOT_TRACKING_EM: f32 = 0.16;
pub const SUBMIT: f64 = 40.0;
pub fn submit_radius() -> f64 {
    radius::control().into()
}
pub const SUBMIT_ICON: f64 = 18.0;
/// How far the arrow moves under the pointer.
pub const SUBMIT_NUDGE: f64 = 2.0;
/// `padding-right` of the layout code and the Caps Lock note.
pub const TAG_PAD: f64 = 8.0;
pub const SAY_GAP: f64 = 14.0;
/// The gate and the open line come in from 8 px below.
pub const RISE: f64 = 8.0;

/// Text of the rows: 14/21.
pub const TEXT: f32 = 14.0;
pub const TEXT_LINE: f32 = 1.5;
pub const TEXT_H: f64 = 21.0;
/// parley sets these lines (and the 18/24 date) 1 px higher in their box than the browser
/// that drew the boards.
pub const TEXT_DROP: f64 = 1.0;

/// Top and foot rows: 40 from the sides, 32 from the edge.
pub const EDGE_X: f64 = 40.0;
pub const EDGE_Y: f64 = 32.0;
pub const TOP_GAP: f64 = 24.0;
pub const FOOT_GAP: f64 = 28.0;
pub const FOOT_ICON: f64 = 16.0;
pub const FOOT_ICON_GAP: f64 = 9.0;
/// The track starts 14 px closer to its button.
pub const TRACK_GAP: f64 = FOOT_GAP - 14.0;
pub const TRACK_MAX: f64 = 360.0;
pub const BATTERY_ICON: f64 = 18.0;
pub const BATTERY_GAP: f64 = 8.0;
/// Height of the clickable box around a 21 px line of text, and what it adds at the sides.
pub const HIT_H: f64 = 32.0;
pub const HIT_PAD: f64 = 8.0;

/// Login name: box 716,440 488×64, 1 px of it the underline, 40 px 500 −.03em, padding 0 4.
pub const NAME_DX: f64 = 716.0 - 722.0;
pub const NAME_Y: f64 = 440.0;
pub const NAME_W: f64 = 488.0;
pub const NAME_H: f64 = 64.0;
pub const NAME_PAD: f64 = 4.0;
pub const NAME_SIZE: f32 = 40.0;
pub const NAME_TRACKING_EM: f32 = -0.03;

/// Rules board, "White card: it needs you now": a popup's corners, padding 16 18.
pub fn card_radius() -> f64 {
    radius::popup().into()
}
pub const CARD_PAD_X: f64 = 18.0;
pub const CARD_PAD_Y: f64 = 16.0;

pub const MIN_FIT: f64 = 0.75;

/// Board px → logical px for a screen of `size`. The column in the middle needs little width,
/// so the height decides (the Surface, 1504×1003, gets 0.93) unless the screen is very
/// narrow.
pub fn fit_height(size: (f64, f64)) -> f64 {
    (size.1 / BOARD_H).min(size.0 / 800.0).clamp(MIN_FIT, 3.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_height_ignores_the_width_of_normal_screens() {
        assert_eq!(fit_height((1920.0, 1080.0)), 1.0);
        assert_eq!(fit_height((1504.0, 1003.0)), 1003.0 / 1080.0);
        assert_eq!(fit_height((1664.0, 1109.0)), 1109.0 / 1080.0);
        assert_eq!(fit_height((3440.0, 1440.0)), 1440.0 / 1080.0);
        assert_eq!(fit_height((1080.0, 1920.0)), 1080.0 / 800.0, "portrait");
        assert_eq!(fit_height((640.0, 360.0)), MIN_FIT);
    }

    #[test]
    fn the_column_stands_where_the_boards_have_it() {
        assert_eq!(BOARD_W / 2.0 + COL_LEFT, 722.0);
        assert_eq!(from_middle(LOCK_GATE_Y, BOARD_H) + ROW_H, 676.0, "LockAsk: the line is the px row 675");
        assert_eq!(from_middle(LOGIN_GATE_Y, BOARD_H) + ROW_H, 584.0, "Login: 583");
    }
}
