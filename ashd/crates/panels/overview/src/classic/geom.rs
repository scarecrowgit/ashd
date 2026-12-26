//! Geometry of the search card and the canvas map of the Classic design (reference px at 1920×1080).

/// The search surface: distance from the top edge, the field, the results under it.
pub const SURFACE_TOP: f32 = 20.0;
pub const SEARCH_W: f32 = 420.0;
pub const SEARCH_H: f32 = ashd_tokens::metrics::INPUT_H;
pub const RESULTS_MAX: usize = 6;
pub const RESULT_H: f32 = ashd_tokens::metrics::ROW_H;
pub const CARET_H: f32 = 16.0;
/// niri's labels over the workspaces of its overview ("02  code  ·  4"): how far from the left they
/// start at most, as a share of the output (its smallest zoom is 0.3), and the advance of their font.
const LABEL_LEFT: f32 = (1.0 - 0.3) / 2.0;
const LABEL_ADVANCE: f32 = 7.8;
/// Least distance between a label and the card.
const LABEL_GAP: f32 = 12.0;

/// Characters of niri's label of a workspace with this name and count of windows.
pub fn label_chars(name: Option<&str>, windows: usize) -> usize {
    let name = name.filter(|n| !n.is_empty()).map_or(0, |n| n.chars().count() + 2);
    let count = if windows == 0 { "empty".len() } else { windows.to_string().len() };
    "02".len() + name + "  ·  ".chars().count() + count
}

/// The left edge of the search card on an output `w` wide: in the middle, or right of a label of
/// `label` characters that reaches so far.
pub fn card_left(w: f32, label: usize) -> f32 {
    let middle = (w - SEARCH_W) / 2.0;
    let clear = w * LABEL_LEFT + label as f32 * LABEL_ADVANCE + LABEL_GAP;
    middle.max(clear.min(w - SEARCH_W - SURFACE_TOP)).round()
}

/// Canvas map: header bar and its side padding.
pub const HEADER_H: f32 = 58.0;
pub const PAD_X: f32 = 20.0;
pub const ACTION_H: f32 = 32.0;
/// Its left column and the map's padding.
pub const MAP_ASIDE_W: f32 = 330.0;
pub const MAP_PAD_TOP: f32 = 34.0;
pub const MAP_PAD_X: f32 = 24.0;
pub const MAP_FOOT_H: f32 = 40.0;
/// Dots of the plane background.
pub const DOT_STEP_MAP: f32 = 20.0;
/// Glyph of a window without a picture yet.
pub const GLYPH_MIN: f32 = 8.0;
pub const GLYPH_MAX: f32 = 32.0;
/// Window badge (glyph) size range.
pub const BADGE_MIN: f32 = 16.0;
pub const BADGE_MAX: f32 = 22.0;
/// Window pictures are scaled to fit this box (logical px; times the device scale).
pub const SHOT_MAX_W: f32 = 560.0;
pub const SHOT_MAX_H: f32 = 360.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_does_not_cover_a_label() {
        assert_eq!(label_chars(None, 2), "01  ·  2".chars().count());
        assert_eq!(label_chars(Some("code"), 14), "02  code  ·  14".chars().count());
        assert_eq!(label_chars(Some("mail"), 0), "02  mail  ·  empty".chars().count());
        // the owner's place: the middle, 420 wide
        assert_eq!(card_left(1920.0, label_chars(None, 2)), 750.0);
        assert_eq!(card_left(1664.0, label_chars(Some("code"), 3)), 704.0);
        let left = card_left(1920.0, label_chars(Some("projects"), 2));
        assert!(left > 809.0 && left < 840.0, "the label ends at 809: {left}");
        assert_eq!(card_left(1920.0, 200), 1920.0 - 440.0, "never off the output");
    }
}
