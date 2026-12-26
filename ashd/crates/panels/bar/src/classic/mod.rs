//! The face of the Classic design (`ashd_ui::Design::Classic`), from `08ac11d`: the bottom row of
//! desk-05 (`top 1034, 1920 × 46`), the dock in the middle is `ashd-panel-dock`.
//!
//! - [`status`] (at most `STATUS_W` 560, hugging its content): clock + date, cpu/mem meters (a
//!   flip slot that alternates with Bluetooth device batteries while an audio device is connected
//!   or a device is pinned: [`flip`], [`btface`]), the network + volume control (with the battery,
//!   if any), keyboard layout chip, the now-playing control (only while a player is active), bell.
//!   Controls show the "open" look (surface-2 + 2px accent underline) while their popup is open.
//! - [`end`]: workspace label ("02 code scroll"), Scroll | Canvas, session button.

mod btface;
mod end;
mod flip;
mod geom;
mod nowplaying;
mod status;

use gpui::{Div, Hsla, ParentElement as _, SharedString, Styled as _, div, px};
use ashd_ui::Theme;

pub(crate) use end::ClassicEnd;
pub(crate) use status::ClassicStatus;

/// The "my popup is open" look: surface-2 background + 2px accent underline, fading in and
/// out (120 ms) with the popup. A layer under the control's content: add it as the *first
/// child* of a control that has an element id.
pub(super) fn open_layer(open: bool, t: &Theme) -> ashd_ui::Follow<Div> {
    let (s2, accent, radius) = (t.surface_2, t.accent, t.radius_control);
    ashd_ui::follow(
        "open-look",
        if open { 1.0 } else { 0.0 },
        ashd_ui::presence::Timing::new(ashd_ui::anim::motion::timing::SWAP, ashd_ui::anim::EASE_STANDARD),
        move |p| {
            let clear = gpui::transparent_black();
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .rounded(radius)
                .bg(ashd_ui::mix(clear, s2, p))
                .child(
                    div().absolute().left_0().right_0().bottom_0().h(px(geom::UNDERLINE_H)).bg(ashd_ui::mix(clear, accent, p)),
                )
        },
    )
    .fade()
}

/// Hover fill of a bar control (not while its own popup is open: the open layer has it).
pub(super) fn hover_layer(t: &Theme) -> ashd_ui::HoverWash {
    ashd_ui::hover_wash(t.surface_2, None, t.radius_control)
}

/// Mono label text (labels, values) at `size`: caps, or as written in themes without
/// label caps.
pub(super) fn caps(text: impl Into<SharedString>, size: f32, color: Hsla, t: &Theme) -> Div {
    let text: SharedString = text.into();
    div()
        .flex_none()
        .font_family(t.font_mono.clone())
        .text_size(px(size))
        .line_height(px((size * 1.3).round()))
        .text_color(color)
        .child(t.label_text(&text))
}

/// A numeric readout: mono text right-aligned in a slot as wide as its widest value
/// (`chars` characters), so digits appearing or disappearing move nothing.
pub(super) fn slot(text: impl Into<SharedString>, chars: usize, size: f32, color: Hsla, t: &Theme) -> Div {
    caps(text, size, color, t).min_w(px(geom::slot_w(chars, size))).flex().justify_end()
}

/// 1×22 vertical separator.
pub(super) fn sep(t: &Theme) -> Div {
    div().flex_none().w(px(1.)).h(px(geom::SEP_H)).bg(t.line)
}
