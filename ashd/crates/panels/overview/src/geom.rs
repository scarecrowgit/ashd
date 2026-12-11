//! Geometry and timing of the overview board ("Overview — where every window is", Ash
//! reference px at 1920×1080). Panel-specific: nothing else in the shell lays these out.

/// Header bar (title, search, filters, canvas-map button).
pub const HEADER_H: f32 = 58.0;
pub const PAD_X: f32 = 20.0;
/// The search field.
pub const SEARCH_W: f32 = 420.0;
pub const SEARCH_H: f32 = 34.0;
/// Right column (results, detail, keys) of the overview.
pub const ASIDE_W: f32 = 420.0;
/// The workspace label column of a row and the gap after it.
pub const LABEL_W: f32 = 150.0;
pub const ROW_GAP: f32 = 18.0;
pub const ROW_PAD_Y: f32 = 12.0;
/// Output heading above its rows.
pub const OUTPUT_HEAD_H: f32 = 28.0;
/// Strip: px for the widest output's width (`L.MW`), and the strip height (`L.RH`).
/// Taller than the board's 84 px: the tiles show live window pictures, not schematics.
pub const STRIP_W: f32 = 380.0;
pub const STRIP_H: f32 = 132.0;
/// Gap between tiles of a strip (and the bracket overhang above / below).
pub const TILE_GAP: f32 = 4.0;
pub const BRACKET_OVER: f32 = 5.0;
/// Canvas row: minimap height (`L.MMH`) and its width range, group cards.
pub const MINI_H: f32 = 150.0;
pub const MINI_W_MIN: f32 = 150.0;
pub const MINI_W_MAX: f32 = 360.0;
pub const GROUP_CARD_W: f32 = 230.0;
pub const GROUP_CARD_H: f32 = 77.0;
/// Dots of the plane background (canvas minimap / map).
pub const DOT_STEP_MINI: f32 = 12.0;
pub const DOT_STEP_MAP: f32 = 20.0;
/// The empty workspace's drop box.
pub const EMPTY_W: f32 = 380.0;
pub const EMPTY_H: f32 = 30.0;
/// Search results list.
pub const RESULTS_MAX_H: f32 = 300.0;
/// Detail: glyph box and the label column.
pub const DETAIL_GLYPH: f32 = 44.0;
pub const DETAIL_LABEL_W: f32 = 92.0;
pub const ACTION_H: f32 = 32.0;
/// Canvas map: left column and the map's padding.
pub const MAP_ASIDE_W: f32 = 330.0;
pub const MAP_PAD_TOP: f32 = 34.0;
pub const MAP_PAD_X: f32 = 24.0;
pub const MAP_FOOT_H: f32 = 40.0;
/// Window badge (glyph) size range.
pub const BADGE_MIN: f32 = 16.0;
pub const BADGE_MAX: f32 = 22.0;
/// The jump trail shows the last N jumps.
pub const TRAIL_LEN: usize = 8;
/// Toast lifetime.
pub const TOAST_MS: u64 = 2600;
/// Edge hints: chip height, distance from the main area's edge, gap between stacked chips.
pub const HINT_H: f32 = 28.0;
pub const HINT_MARGIN: f32 = 14.0;
pub const HINT_STACK_GAP: f32 = 6.0;
/// Window pictures are scaled to fit this box (logical px; times the device scale).
pub const SHOT_MAX_W: f32 = 560.0;
pub const SHOT_MAX_H: f32 = 360.0;
