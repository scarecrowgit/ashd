//! Layout constants in logical px, measured on the Ash reference board
//! (`docs/design/pages/desk-05-ash-soft-graphite-amber.html`, 1920×1080) and the details
//! pages. Theme-dependent sizes (rail width, dock height, gap) are in
//! [`crate::Shape`]; use these consts for the Ash defaults and for everything that does
//! not change between themes.
//!
//! Owner: kit. Other agents may ADD constants (list them in the final report); never
//! change an existing value without checking the design page it cites.

// ── frame surfaces (layer-shell) ──────────────────────────────────────────────

/// Left rail width (Ash `num` rail). Anchored top|bottom|left, exclusive zone = width.
pub const RAIL_W: f32 = 64.0;

/// Bottom bar height (Ash `bar` dock). Anchored left|right|bottom, exclusive zone = height.
pub const BAR_H: f32 = 52.0;

/// Gap between strip columns (desk-05 `gap 12`); also niri's `layout { gaps }`.
pub const STRIP_GAP: f32 = 12.0;

/// Right scratchpad panel. Anchored top|bottom|right, exclusive zone = width while shown.
pub const SCRATCH_W: f32 = 340.0;

// ── overlays (drawn inside the full-output overlay surfaces) ──────────────────

/// Calendar and media popups (det-11 l.26 / l.217: `width: 340px`).
pub const CALENDAR_W: f32 = 340.0;
pub const MEDIA_W: f32 = 340.0;
/// Toasts stack above the status bar, left-aligned with it.
pub const TOAST_W: f32 = 380.0;
pub const TOAST_GAP: f32 = 8.0;
/// OSD: bottom-centre above the dock.
pub const OSD_W: f32 = 260.0;
pub const OSD_H: f32 = 48.0;

// ── type scale (TOKENS.md §3): (size, line height) ────────────────────────────

pub mod type_scale {
    pub const DISPLAY: (f32, f32) = (28.0, 34.0);
    pub const TITLE: (f32, f32) = (15.0, 20.0);
    pub const BODY: (f32, f32) = (13.0, 20.0);
    pub const UI: (f32, f32) = (12.5, 16.0);
    pub const LABEL: (f32, f32) = (10.5, 14.0);
    pub const CODE: (f32, f32) = (12.0, 19.0);
    pub const NUMERIC: (f32, f32) = (16.0, 18.0);
}

// ── Lumen (kit/mock/RULES.md): the measures shared by the panels. New names; the ones above
// are what the panels used before and go when the last of them has moved. ────────────────────

/// How strict the small elements of the Lumen design are: their corners ([`radius`]) and their
/// icons (`assets/icons`). 0 is the mock as drawn (corners 14 / 10 / 8 / 5, round line ends), 1 is
/// tighter, 2 is as strict as the square windows. The owner chose 2 on 2026-12-26 "for now", so it
/// stays a switch: `ASHD_STRICT=0|1|2`, read once at start; anything else is 2.
///
/// The Classic design has its own numbers and drawings and must never ask for it.
pub mod strict {
    use std::sync::OnceLock;

    pub const DEFAULT: usize = 2;

    pub fn level() -> usize {
        static LEVEL: OnceLock<usize> = OnceLock::new();
        *LEVEL.get_or_init(|| parse(std::env::var("ASHD_STRICT").ok().as_deref()))
    }

    pub(super) fn parse(var: Option<&str>) -> usize {
        match var.map(str::trim) {
            Some("0") => 0,
            Some("1") => 1,
            _ => DEFAULT,
        }
    }
}

/// Corner radii of the Lumen design, px, at the present [`strict::level`]. Windows, rail, bar and
/// scratchpad are square at every level. Round at every level: points of light and marks of a few
/// px (dock, thread of the launcher, events, recording), the radio mark beside the square tick box.
pub mod radius {
    /// The value for the present level.
    pub fn by(levels: [f32; 3]) -> f32 {
        levels[super::strict::level()]
    }
    /// Popups, dialogs, toasts, the OSD.
    pub fn popup() -> f32 {
        by([14.0, 8.0, 4.0])
    }
    /// Buttons, fields, inner cards.
    pub fn control() -> f32 {
        by([10.0, 6.0, 2.0])
    }
    /// Rows, small buttons, tips.
    pub fn row() -> f32 {
        by([8.0, 4.0, 2.0])
    }
    /// Keycaps, footer buttons, thumbnails.
    pub fn key() -> f32 {
        by(KEY)
    }
    /// [`key`] at every level; niri draws keycaps too (`render`).
    pub(crate) const KEY: [f32; 3] = [5.0, 3.0, 0.0];
    /// A segment inside a segmented pick.
    pub fn segment() -> f32 {
        by([7.0, 3.0, 0.0])
    }
    /// A tick box.
    pub fn check() -> f32 {
        by([4.0, 2.0, 0.0])
    }
    /// The switch: its track and its knob.
    pub fn toggle() -> f32 {
        by([10.0, 4.0, 0.0])
    }
    pub fn knob() -> f32 {
        by([8.0, 2.0, 0.0])
    }
    /// A button or a day `d` px large that the mock draws as a circle.
    pub fn round(d: f32) -> f32 {
        by([d / 2.0, control(), control()])
    }
    /// What one drags, `d` px large: the node of a slider, the handles of a selection.
    pub fn node(d: f32) -> f32 {
        by([d / 2.0, d / 2.0, 0.0])
    }
}

/// Type scale, `(size, line height)`; `ashd_ui::kit::{display, title, …}` apply it.
pub mod text {
    pub const DISPLAY: (f32, f32) = (40.0, 44.0);
    pub const TITLE: (f32, f32) = (26.0, 31.0);
    pub const HEADING: (f32, f32) = (18.0, 23.5);
    /// Toast title, launcher row, the bar's clock.
    pub const LEAD: (f32, f32) = (15.0, 21.0);
    pub const BODY: (f32, f32) = (14.0, 20.0);
    pub const SMALL: (f32, f32) = (13.0, 18.0);
    /// Mono text: commands, paths, code.
    pub const MONO: (f32, f32) = (13.0, 20.0);
    /// Mono figures: times, sizes, percentages.
    pub const NUM: (f32, f32) = (12.0, 16.0);
    /// Mono capitals over a group; also keycaps (with an 18 px line).
    pub const LABEL: (f32, f32) = (11.0, 15.5);
}

/// Where popups stand and how wide they are.
pub mod popup {
    /// Left edge (just right of the rail and one gap).
    pub const LEFT: f32 = 76.0;
    /// Distance from the right edge (session menu).
    pub const RIGHT: f32 = 12.0;
    /// Above the bar, above a button, between a popup and the screen edge.
    pub const GAP: f32 = 12.0;
    pub const LAUNCHER_W: f32 = 680.0;
    pub const LAUNCHER_TOP: f32 = 212.0;
    pub const SETTINGS_W: f32 = 400.0;
    pub const NOTIFICATIONS_W: f32 = 400.0;
    pub const CALENDAR_W: f32 = 340.0;
    pub const MEDIA_W: f32 = 340.0;
    pub const SESSION_W: f32 = 260.0;
    pub const CLIPBOARD_W: f32 = 860.0;
    pub const CLIPBOARD_BODY_H: f32 = 366.0;
    pub const CHEATSHEET_W: f32 = 1240.0;
    /// Two theme cards (the board draws five in 1180).
    pub const THEMES_W: f32 = 640.0;
    /// Password and battery dialogs.
    pub const DIALOG_W: f32 = 440.0;
    pub const DOCK_LIST_W: f32 = 340.0;
    /// Header of a popup, at least.
    pub const HEAD_H: f32 = 56.0;
    /// Side padding of popup content.
    pub const PAD: f32 = 20.0;
    /// Between two stacked toasts.
    pub const TOAST_GAP: f32 = 8.0;
    pub const TOAST_W: f32 = 380.0;
    pub const TOAST_LINE_W: f32 = 340.0;
    pub const TOAST_LINE_H: f32 = 48.0;
    pub const OSD_W: f32 = 300.0;
    pub const OSD_H: f32 = 56.0;
}

/// Rail, bar and dock.
pub mod bar {
    pub const PRISM_H: f32 = 72.0;
    pub const WORKSPACE_H: f32 = 44.0;
    pub const RAIL_TICK_H: f32 = 20.0;
    /// The time stands over the rail.
    pub const TIME_W: f32 = 64.0;
    /// Between the items of the status block.
    pub const STATUS_GAP: f32 = 24.0;
    pub const END_GAP: f32 = 20.0;
    pub const END_PAD: f32 = 8.0;
    pub const DOCK_BUTTON_W: f32 = 42.0;
    /// Height under the bar's top hairline: every button of the bar.
    pub const BUTTON_H: f32 = 51.0;
    /// Least room left and right of the dock.
    pub const DOCK_ROOM: f32 = 24.0;
}

/// Controls and rows.
pub mod control {
    pub const BUTTON_H: f32 = 40.0;
    pub const BUTTON_SM_H: f32 = 32.0;
    pub const FIELD_H: f32 = 40.0;
    pub const FIELD_SM_H: f32 = 34.0;
    pub const TOGGLE_W: f32 = 36.0;
    pub const TOGGLE_H: f32 = 20.0;
    pub const TOGGLE_KNOB: f32 = 16.0;
    pub const SETTING_H: f32 = 58.0;
    pub const ITEM_H: f32 = 40.0;
    pub const CHOICE_H: f32 = 44.0;
    pub const SLIDER_H: f32 = 44.0;
    pub const PICK_H: f32 = 30.0;
    /// A segment of a pick in a settings row. With 2 px inside the box and its 1 px line the pick is
    /// 31 high: 13 px to the hairline above and 13 to the one below (the owner, 2026-12-26: 30 stood
    /// too close to them).
    pub const PICK_ROW_H: f32 = 25.0;
    pub const FACT_H: f32 = 28.0;
    pub const CLOSE: f32 = 28.0;
    pub const TABS_H: f32 = 48.0;
}

/// The lit frame, the lit edge and the light line.
pub mod light {
    /// Ring: 1.5 px, half a pixel outside the border box, over the 1 px border.
    pub const RING_W: f32 = 1.5;
    pub const RING_OUT: f32 = 0.5;
    /// Its opacity at the top and at the bottom.
    pub const RING_TOP: f32 = 0.80;
    pub const RING_BOTTOM: f32 = 0.28;
    /// Glow: CSS `blur(18px)` (a standard deviation) at 30 %.
    pub const GLOW_BLUR: f32 = 18.0;
    pub const GLOW_OPACITY: f32 = 0.30;
    /// Room the glow needs outside the box before it is gone.
    pub const GLOW_REACH: f32 = 54.0;
    /// The white edge fades out over this height.
    pub const EDGE_FALL: f32 = 90.0;
    pub const TICK_W: f32 = 2.0;
    pub const TICK_H: f32 = 18.0;
    pub const LINE_H: f32 = 2.0;
    /// Node of a value line (OSD); of a slider.
    pub const NODE: f32 = 10.0;
    pub const SLIDER_NODE: f32 = 12.0;
    /// Shares of a whole: height, gap.
    pub const SHARES_H: f32 = 6.0;
    pub const SHARES_GAP: f32 = 3.0;
}

/// What the Classic design measures and Lumen does not: word for word from before Lumen (`08ac11d`),
/// boards `docs/design/pages/desk-05*` and the details pages. The constants above that Classic
/// uses as well (`RAIL_W`, `BAR_H`, `SCRATCH_W`, `CALENDAR_W`, `TOAST_W`, `OSD_W`, `OSD_H` ...) have
/// the same value in both. Never change a value here for Lumen's sake.
pub mod classic {
    use super::BAR_H;

    /// Rail header cell (output name) height.
    pub const RAIL_HEADER_H: f32 = 52.0;
    /// First workspace button top offset inside the rail.
    pub const RAIL_BUTTONS_TOP: f32 = 64.0;
    /// Workspace button height of the `num` rail (desk-05 l.22: `width: 64px; height: 56px`;
    /// the width is the rail width) and the gap between buttons. The `thumb` (74) and `pill`
    /// (48) rails have their own heights (ashd-panel-rail `geom`).
    pub const RAIL_BUTTON: f32 = 56.0;
    pub const RAIL_BUTTON_GAP: f32 = 6.0;
    /// Rail hover flyout card width (desk-05 l.79: `width: 268px`), every theme.
    pub const RAIL_FLYOUT_W: f32 = 268.0;
    /// Status bar block at the bottom-left (clock, meters, network, volume, battery, layout, bell).
    pub const STATUS_W: f32 = 560.0;
    /// Dock centre x (desk-05: `left 822px; transform: translateX(-50%)`), from the left edge.
    pub const DOCK_CENTER_X: f32 = 822.0;
    /// Dock launcher button and app buttons.
    pub const DOCK_BUTTON: f32 = 36.0;
    /// Bottom-right group (workspace label + Scroll|Canvas segmented control) right inset.
    pub const BAR_END_INSET: f32 = 14.0;
    /// The strip header row inside the main area (desk-05 `top 10px; height 24px`).
    pub const STRIP_HEADER_TOP: f32 = 10.0;
    pub const STRIP_HEADER_H: f32 = 24.0;
    /// A window's focus ring as niri draws it (`focus-ring { gap 4; width 1 }` in the generated
    /// fragment): it sticks out of the window by `gap + width`.
    pub const WINDOW_RING_GAP: f32 = 4.0;
    pub const WINDOW_RING_W: f32 = 1.0;
    /// Height the shell's strip header reserves at the top of niri's working area (`struts { top }`)
    /// in the attached layout (Ash): header top + header height + the focus ring's reach (39). The
    /// mockup's 30 left the focused window's ring 3 px under the header's key chips (the windows
    /// start 8 px below them, the ring is 5 px outside the window); with the ring's reach included
    /// the chips clear the topmost ring by exactly the layout gap (12). Floating themes reserve
    /// more, see `render::niri_top_strut`.
    pub const STRIP_HEADER_STRUT: f32 = STRIP_HEADER_TOP + STRIP_HEADER_H + WINDOW_RING_GAP + WINDOW_RING_W;
    /// Popups that grow upward from the status bar: gap between bar top and popup bottom.
    pub const POPUP_GAP: f32 = 8.0;
    pub const QUICK_SETTINGS_W: f32 = 400.0;
    pub const NOTIFICATION_CENTER_W: f32 = 400.0;
    /// Launcher (centred).
    pub const LAUNCHER_W: f32 = 620.0;
    /// Launcher top offset from the top of the usable area.
    pub const LAUNCHER_TOP: f32 = 180.0;
    /// Compact toast of shell notices (det-12 network toasts: 340, padding 12 14).
    pub const TOAST_COMPACT_W: f32 = 340.0;
    pub const OSD_BOTTOM: f32 = BAR_H + 24.0;
    /// Clipboard picker panel (det-10 l.21: `width: 860px`; the 980×620 is the board around
    /// it). Height = header 50 + list/preview body 380 + footer 36.
    pub const CLIPBOARD_W: f32 = 860.0;
    pub const CLIPBOARD_H: f32 = 466.0;
    /// Session buttons (det-13): 40×40 with a 17px icon.
    pub const SESSION_BUTTON: f32 = 40.0;
    pub const SESSION_ICON: f32 = 17.0;
}

/// Icon sizes (TOKENS.md §8): 13–14 dense rows/buttons, 16 status/menus, 18 dock, 22 empty states.
pub mod icon_size {
    pub const DENSE: f32 = 14.0;
    pub const STATUS: f32 = 16.0;
    pub const DOCK: f32 = 18.0;
    pub const EMPTY: f32 = 22.0;
}

/// Standard control heights.
pub const CONTROL_H: f32 = 30.0;
pub const INPUT_H: f32 = 34.0;
pub const ROW_H: f32 = 30.0;

// ── component sizes (docs/design/pages/sys-04-components-ash.html) ────────────

/// Text button height; the small variant; the square icon button.
pub const BUTTON_H: f32 = 32.0;
pub const BUTTON_SM_H: f32 = 26.0;
pub const ICON_BUTTON: f32 = 32.0;
/// Toggle: 34×18 incl. 1px border, 12×12 knob, 2px inset.
pub const TOGGLE_W: f32 = 34.0;
pub const TOGGLE_H: f32 = 18.0;
pub const TOGGLE_KNOB: f32 = 12.0;
/// Checkbox / radio box.
pub const CHECK: f32 = 14.0;
/// Slider: 4px track, 2×14 thumb. Meter: 40×4.
pub const SLIDER_TRACK_H: f32 = 4.0;
pub const SLIDER_THUMB_W: f32 = 2.0;
pub const SLIDER_THUMB_H: f32 = 14.0;
pub const METER_W: f32 = 40.0;
pub const METER_H: f32 = 4.0;
/// Segmented control button height (inside a 2px padded, 1px bordered box).
pub const SEGMENT_H: f32 = 28.0;
/// Tab height (2px accent underline).
pub const TAB_H: f32 = 34.0;
pub const BADGE_H: f32 = 22.0;
pub const STATUS_DOT: f32 = 6.0;
/// Menu: 240 wide, 4px padding, 30px rows.
pub const MENU_W: f32 = 240.0;
pub const MENU_PAD: f32 = 4.0;
pub const MENU_ROW_H: f32 = 30.0;
/// Rich list row (icon, mono text, trailing label).
pub const RICH_ROW_H: f32 = 40.0;
/// Progress bar heights.
pub const PROGRESS_THIN: f32 = 2.0;
pub const PROGRESS_MID: f32 = 3.0;
pub const PROGRESS_THICK: f32 = 4.0;
/// Toast card width on the components page (notification toasts use [`TOAST_W`]).
pub const TOAST_CARD_W: f32 = 360.0;
/// Keyboard focus ring: 1px outline, 2px offset.
pub const FOCUS_RING_W: f32 = 1.0;
pub const FOCUS_RING_OFFSET: f32 = 2.0;

#[cfg(test)]
mod tests {
    #[test]
    fn strict_is_the_default_and_zero_is_the_mock() {
        use super::strict::parse;
        assert_eq!([None, Some(""), Some("2"), Some("7"), Some("yes")].map(parse), [2; 5]);
        assert_eq!([Some("0"), Some(" 1 ")].map(parse), [0, 1]);
    }
}
