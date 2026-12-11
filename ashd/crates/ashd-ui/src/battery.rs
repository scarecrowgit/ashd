//! The device battery glyph of the "Bluetooth and device batteries" board: a `w × h` body
//! with a 1 px outline and 1 px padding, a 2 px nub, the level as a fill and the percent in
//! mono next to it. Used by quick settings (22 × 10, earbuds 16 × 8), the status bar's flip
//! slot (20 × 9 / 18 × 9) and the connect OSD.
//!
//! | tone | outline | fill | text |
//! |---|---|---|---|
//! | normal | `fg-muted` | `fg` | `fg` |
//! | ≤ 20 % | `warn` | `warn` | `warn` |
//! | ≤ 10 % | `err` | `err` | `err` |
//! | charging | `fg-muted` | `accent` (slow pulse, optional) + bolt | `fg` |
//!
//! Charging never warns. The nub is always `fg-muted`.

use gpui::{
    Animation, AnimationExt as _, AnyElement, Div, FontWeight, Hsla, IntoElement, ParentElement as _, Styled as _, div,
    prelude::FluentBuilder as _, px,
};

use crate::{Icon, Theme, icon};

/// At or below this level the glyph turns `warn` (and a toast says so once).
pub const LOW: u8 = 20;
/// At or below this level the glyph turns `err`.
pub const CRITICAL: u8 = 10;
/// One cycle of the charging pulse (`charge 2.4s ease-in-out infinite`: 1 → .45 → 1).
pub const PULSE_MS: u64 = 2400;

/// The colour role of a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryTone {
    Normal,
    Low,
    Critical,
    Charging,
}

impl BatteryTone {
    pub fn of(level: u8, charging: bool) -> Self {
        match level {
            _ if charging => Self::Charging,
            l if l <= CRITICAL => Self::Critical,
            l if l <= LOW => Self::Low,
            _ => Self::Normal,
        }
    }

    /// (outline, fill, text) in `t`.
    pub fn colors(self, t: &Theme) -> (Hsla, Hsla, Hsla) {
        match self {
            Self::Normal => (t.fg_muted, t.fg, t.fg),
            Self::Low => (t.warn, t.warn, t.warn),
            Self::Critical => (t.err, t.err, t.err),
            Self::Charging => (t.fg_muted, t.accent, t.fg),
        }
    }

    /// The text colour alone (labels next to the glyph).
    pub fn text(self, t: &Theme) -> Hsla {
        self.colors(t).2
    }
}

/// Width of the fill inside a body `w` wide (1 px outline + 1 px padding each side): the
/// level's share, at least 2 px for any level above zero so 1 % is still visible.
pub fn fill_width(level: u8, w: f32) -> f32 {
    let inner = (w - 4.0).max(0.0);
    if level == 0 {
        return 0.0;
    }
    (inner * f32::from(level.min(100)) / 100.0).round().clamp(2.0f32.min(inner), inner)
}

/// Height of the nub for a body `h` high (10 → 5, 9 → 4, 8 → 4).
pub fn nub_height(h: f32) -> f32 {
    (h / 2.0).floor().max(2.0)
}

/// Total width of the glyph alone: body, 1 px gap, 2 px nub.
pub fn glyph_width(w: f32) -> f32 {
    w + 3.0
}

/// The glyph alone (no text). `pulse`: animate the charging fill (quick settings only — a
/// surface that must stay idle passes `false`; reduced motion never pulses).
pub fn battery_glyph(id: &'static str, level: u8, charging: bool, w: f32, h: f32, pulse: bool, t: &Theme) -> Div {
    let tone = BatteryTone::of(level, charging);
    let (outline, fill, _) = tone.colors(t);
    let fill_w = fill_width(level, w);
    let fill_el = div().h_full().w(px(fill_w)).bg(fill);
    let fill_el: AnyElement = if charging && pulse && !crate::anim::reduced_motion() {
        fill_el
            .with_animation(id, Animation::new(std::time::Duration::from_millis(PULSE_MS)).repeat(), |el, p| {
                // ease-in-out between 1 and .45 and back
                let x = 0.5 - 0.5 * (p * std::f32::consts::TAU).cos();
                el.opacity(1.0 - 0.55 * x)
            })
            .into_any_element()
    } else {
        fill_el.into_any_element()
    };
    // the bolt is as tall as the body (8 on 16 × 8, 10 on 22 × 10) and sits on its centre
    let bolt = h;
    let bolt_color = t.fg;
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .child(div().w(px(w)).h(px(h)).flex_none().border_1().border_color(outline).p(px(1.)).child(fill_el))
        .child(div().ml(px(1.)).w(px(2.)).h(px(nub_height(h))).flex_none().bg(t.fg_muted))
        .when(charging, move |d| {
            d.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(w))
                    .h(px(h))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(Icon::Bolt, bolt).text_color(bolt_color)),
            )
        })
}

/// The glyph and the percent (`82%`) right of it at `gap`, the text mono `size` / 500 in a
/// slot `text_w` wide (left-aligned: the glyph never moves).
#[allow(clippy::too_many_arguments)]
pub fn battery_level(id: &'static str, level: u8, charging: bool, w: f32, h: f32, pulse: bool, size: f32, text_w: f32, gap: f32, t: &Theme) -> Div {
    let color = BatteryTone::of(level, charging).text(t);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(gap))
        .child(battery_glyph(id, level, charging, w, h, pulse, t))
        .child(
            div()
                .flex_none()
                .min_w(px(text_w))
                .font_family(t.font_mono.clone())
                .text_size(px(size))
                .line_height(px((size * 1.3).round()))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(format!("{}%", level.min(100))),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones() {
        assert_eq!(BatteryTone::of(82, false), BatteryTone::Normal);
        assert_eq!(BatteryTone::of(21, false), BatteryTone::Normal);
        assert_eq!(BatteryTone::of(20, false), BatteryTone::Low);
        assert_eq!(BatteryTone::of(11, false), BatteryTone::Low);
        assert_eq!(BatteryTone::of(10, false), BatteryTone::Critical);
        assert_eq!(BatteryTone::of(0, false), BatteryTone::Critical);
        assert_eq!(BatteryTone::of(5, true), BatteryTone::Charging, "charging never warns");
    }

    #[test]
    fn fills_match_the_board() {
        // 22 wide: 82 % → 15, 58 % → 10, 46 % → 8, 18 % → 3, 9 % → 2
        assert_eq!([82, 58, 46, 18, 9].map(|l| fill_width(l, 22.0)), [15.0, 10.0, 8.0, 3.0, 2.0]);
        // 20 wide (bar): 82 % → 13; 18 wide: 64 % → 9, 9 % → 2; 16 wide: 64 / 61 / 30 → 8 / 7 / 4
        assert_eq!(fill_width(82, 20.0), 13.0);
        assert_eq!([64, 9].map(|l| fill_width(l, 18.0)), [9.0, 2.0]);
        assert_eq!([64, 61, 30].map(|l| fill_width(l, 16.0)), [8.0, 7.0, 4.0]);
        assert_eq!(fill_width(0, 22.0), 0.0);
        assert_eq!(fill_width(1, 22.0), 2.0);
        assert_eq!(fill_width(255, 22.0), 18.0);
        assert_eq!((nub_height(10.0), nub_height(9.0), nub_height(8.0)), (5.0, 4.0, 4.0));
        assert_eq!(glyph_width(22.0), 25.0);
    }
}
