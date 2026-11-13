//! Rail geometry measured on desk-05 (Ash) and sys-04 "Rail and dock" (line numbers of
//! `docs/design/pages/desk-05-ash-soft-graphite-amber.html`). Theme-dependent sizes
//! (rail width) come from the theme; these do not change between themes.

use rice_tokens::metrics;

/// Workspace button height (desk-05 l.22: `width: 64px; height: 56px`; width = rail width).
pub const BUTTON_H: f32 = 56.0;
/// Gap between workspace buttons (l.21 `gap: 6px`).
pub const BUTTON_GAP: f32 = metrics::RAIL_BUTTON_GAP;
/// First button top (l.21 `top: 64px`).
pub const BUTTONS_TOP: f32 = metrics::RAIL_BUTTONS_TOP;
/// Gap number ↔ dots inside a button (l.22 `gap: 6px`).
pub const BUTTON_INNER_GAP: f32 = 6.0;
/// Workspace number: mono 15 (l.23), header: mono 12/500 (l.20).
pub const NUMBER_SIZE: f32 = 15.0;
pub const HEADER_SIZE: f32 = 12.0;
/// Window-count dots: 3×3, gap 3 (l.24–25); at most this many are drawn.
pub const DOT: f32 = 3.0;
pub const DOT_GAP: f32 = 3.0;
pub const MAX_DOTS: usize = 8;
/// Active marker: 2px bar at the left edge, inset 10 top/bottom (l.32).
pub const ACTIVE_BAR_W: f32 = 2.0;
pub const ACTIVE_BAR_INSET: f32 = 10.0;
/// "New workspace" button: 36×36 dashed, 14 from the bottom, 14px plus (l.335–336).
pub const NEW_BUTTON: f32 = 36.0;
pub const NEW_BUTTON_BOTTOM: f32 = 14.0;
pub const NEW_ICON: f32 = 14.0;

/// Flyout (l.79–80): wrapper at `left: rail_w; padding-left: 16px`, card 268 wide,
/// padding 12, gap 10, top = button top − 4.
pub const FLYOUT_OFFSET_X: f32 = 16.0;
pub const FLYOUT_OFFSET_Y: f32 = -4.0;
pub const FLYOUT_W: f32 = 268.0;
pub const FLYOUT_PAD: f32 = 12.0;
pub const FLYOUT_GAP: f32 = 10.0;
/// Flyout meta label ("scroll · 6 cols") and row index: mono 10 caps (l.83, l.100).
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
/// Pixels of smooth (touchpad) scrolling that count as one workspace step. GPUI's
/// Wayland backend scales axis values ×3, so this is ~80 raw axis units: one deliberate
/// swipe = one workspace. Mouse wheels arrive as `Lines` (one step per notch).
pub const SCROLL_STEP_PX: f32 = 240.0;
/// Flyout rows drawn before the list is cut (keeps the card on screen).
pub const MAX_ROWS: usize = 12;

/// Rail-local y of workspace button `index`.
pub fn button_top(index: usize) -> f32 {
    BUTTONS_TOP + index as f32 * (BUTTON_H + BUTTON_GAP)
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
    fn matches_desk_05() {
        // Flyout tops in desk-05: 60, 122, 184, 246, 308.
        let tops: Vec<f32> = (0..5).map(|i| button_top(i) + FLYOUT_OFFSET_Y).collect();
        assert_eq!(tops, vec![60.0, 122.0, 184.0, 246.0, 308.0]);
    }
}
