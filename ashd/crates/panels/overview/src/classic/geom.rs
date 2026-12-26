//! Geometry of the search card and the canvas map of the Classic design (reference px at 1920×1080).

/// The search surface: distance from the top edge, the field, the results under it.
pub const SURFACE_TOP: f32 = 20.0;
pub const SEARCH_W: f32 = 420.0;
pub const SEARCH_H: f32 = ashd_tokens::metrics::INPUT_H;
pub const RESULTS_MAX: usize = 6;
pub const RESULT_H: f32 = ashd_tokens::metrics::ROW_H;
pub const CARET_H: f32 = 16.0;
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
