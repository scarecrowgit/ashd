//! Where a popup stands (kit/mock/RULES.md "Sizes"): 12 px above the bar, at x 76 or 12 px from
//! the right edge, or centred over the control it belongs to; always on the screen. Every popup
//! uses this one instead of working it out from its anchor.
//!
//! ```ignore
//! let place = self.ctx.shell.popup_place(Spot::Left, metrics::popup::SETTINGS_W, cx);
//! div().size_full().child(place.put(kit::popup(cx).child(..)))
//! ```

use gpui::{App, Bounds, Pixels, Size, Styled, point, px, size};
use ashd_tokens::metrics::popup;

use crate::{ModalAnchor, ShellHandle, edges::{self, Sight}};

/// Where a popup stands along x.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    /// x 76: quick settings, notifications, calendar, media, toasts.
    Left,
    /// 12 px from the right edge: the session menu.
    Right,
    /// Centred over this control (output-local px): the dock's peek, list, menu and tooltip.
    Over(ModalAnchor),
    /// The middle of the output, standing on the bar's gap: the OSD.
    Middle,
}

/// A place worked out for one output: the popup hangs on its bottom edge and grows upwards.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub left: Pixels,
    /// Distance from the bottom of the output.
    pub bottom: Pixels,
    pub width: Pixels,
    /// What fits between the popup's bottom edge and 12 px under the top of the output.
    pub max_height: Pixels,
}

impl Place {
    /// For a popup of `width` on an output of size `output` whose bar is `bar_h` high.
    pub fn new(spot: Spot, width: f32, output: Size<Pixels>, bar_h: Pixels) -> Self {
        let (gap, w, h) = (popup::GAP, f32::from(output.width), f32::from(output.height));
        let bar = f32::from(bar_h);
        let (left, bottom) = match spot {
            Spot::Left => (popup::LEFT, bar + gap),
            Spot::Right => (w - popup::RIGHT - width, bar + gap),
            Spot::Middle => ((w - width) / 2., bar + gap),
            // 12 px over the bar as well, whatever the button's own height.
            Spot::Over(b) => (f32::from(b.center().x) - width / 2., bar + gap),
        };
        // A popup wider than the output keeps its left edge.
        let left = left.min(w - gap - width).max(gap).round();
        Self { left: px(left), bottom: px(bottom), width: px(width), max_height: px((h - bottom - gap).max(0.)) }
    }

    /// This place with that much of the bar and the rail in sight (over a fullscreen window they
    /// are hidden): the 12 px are then to the edges of the screen. What stands over a control of
    /// the bar stays with it.
    pub fn seen(mut self, spot: Spot, sight: Sight, bar_h: Pixels) -> Self {
        let down = bar_h * (1. - sight.bar);
        match spot {
            Spot::Over(_) => return self,
            Spot::Left => self.left -= px((popup::LEFT - popup::GAP) * (1. - sight.rail)),
            Spot::Right | Spot::Middle => {}
        }
        self.bottom -= down;
        self.max_height += down;
        self
    }

    /// The same place, `up` px higher (a card under it, see [`crate::corner`]).
    pub fn raised(mut self, up: Pixels) -> Self {
        self.bottom += up;
        self.max_height = (self.max_height - up).max(px(0.));
        self
    }

    /// Put `el` there: absolute, `left`, `bottom`, `w` and `max_h`.
    pub fn put<E: Styled>(self, el: E) -> E {
        el.absolute().left(self.left).bottom(self.bottom).w(self.width).max_h(self.max_height)
    }

    /// The box of a popup `height` high at this place, output-local px (hit tests, probes).
    pub fn bounds(&self, output: Size<Pixels>, height: Pixels) -> Bounds<Pixels> {
        Bounds::new(point(self.left, output.height - self.bottom - height), size(self.width, height))
    }
}

impl ShellHandle {
    /// [`Place`] for a modal popup, on the display the modal is shown on.
    pub fn popup_place(&self, spot: Spot, width: f32, cx: &App) -> Place {
        let output = self.modal_display(cx).map(|d| d.size()).unwrap_or(size(px(1920.), px(1080.)));
        Place::new(spot, width, output, ashd_ui::theme(cx).bar_h)
    }

    /// [`Place`] for something in the passive overlay of `display` (the capture's card, the OSD, a
    /// tooltip), where it stands now: over a fullscreen window in the corner, next to the bar and
    /// the rail when they come in ([`edges`]). The overlay is drawn again while that moves.
    pub fn passive_place(&self, display: gpui::DisplayId, spot: Spot, width: f32, cx: &App) -> Place {
        self.rest_place(display, spot, width, cx).seen(spot, edges::sight(display, cx), ashd_ui::theme(cx).bar_h)
    }

    /// [`Self::passive_place`] next to the bar and the rail whether they are in sight or not: for
    /// [`edges::glide`].
    pub fn rest_place(&self, display: gpui::DisplayId, spot: Spot, width: f32, cx: &App) -> Place {
        let output = self.display(display, cx).map(|d| d.size()).unwrap_or(size(px(1920.), px(1080.)));
        Place::new(spot, width, output, ashd_ui::theme(cx).bar_h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: Size<Pixels> = Size { width: px(1920.), height: px(1080.) };
    const SURFACE: Size<Pixels> = Size { width: px(1664.), height: px(1109.) };

    #[test]
    fn popups_stand_where_the_mock_puts_them() {
        // Main.dc.html: `.s-up` left 76 / right 12, bottom 64
        let p = Place::new(Spot::Left, 400., FULL, px(52.));
        assert_eq!((p.left, p.bottom, p.max_height), (px(76.), px(64.), px(1004.)));
        assert_eq!(Place::new(Spot::Right, 260., FULL, px(52.)).left, px(1648.));
        assert_eq!(Place::new(Spot::Right, 260., SURFACE, px(52.)).left, px(1392.));
        // Osd: centred, bottom bar + 12
        assert_eq!(Place::new(Spot::Middle, 300., FULL, px(52.)).left, px(810.));
        assert_eq!(p.bounds(FULL, px(548.)).top(), px(468.));
    }

    /// The corner in the four states: both panels, neither, only the bar, only the rail.
    #[test]
    fn the_corner_over_a_fullscreen_window() {
        let bar = px(52.);
        let at = |spot, width, b, r| {
            let p = Place::new(spot, width, FULL, bar).seen(spot, Sight { bar: b, rail: r }, bar);
            (f32::from(p.left), f32::from(p.bottom), f32::from(p.max_height))
        };
        assert_eq!(at(Spot::Left, 380., 1., 1.), (76., 64., 1004.));
        assert_eq!(at(Spot::Left, 380., 0., 0.), (12., 12., 1056.), "12 px from both edges of the screen");
        assert_eq!(at(Spot::Left, 380., 1., 0.), (12., 64., 1004.));
        assert_eq!(at(Spot::Left, 380., 0., 1.), (76., 12., 1056.));
        // the OSD only knows the bar
        assert_eq!(at(Spot::Middle, 300., 1., 1.), (810., 64., 1004.));
        assert_eq!(at(Spot::Middle, 300., 0., 0.), (810., 12., 1056.));
        // a tooltip of the revealed bar stays with its button
        let button = Spot::Over(Bounds::new(point(px(939.), px(1029.)), size(px(42.), px(51.))));
        assert_eq!(at(button, 240., 0., 0.), at(button, 240., 1., 1.));
    }

    #[test]
    fn over_a_button_centred_and_kept_on_screen() {
        let button = |x: f32| Bounds::new(point(px(x), px(1029.)), size(px(42.), px(51.)));
        assert_eq!(Place::new(Spot::Over(button(939.)), 240., FULL, px(52.)).left, px(840.));
        assert_eq!(Place::new(Spot::Over(button(0.)), 240., FULL, px(52.)).left, px(12.));
        assert_eq!(Place::new(Spot::Over(button(1900.)), 240., FULL, px(52.)).left, px(1668.));
        // wider than the output: the left edge stays
        assert_eq!(Place::new(Spot::Over(button(900.)), 3000., SURFACE, px(52.)).left, px(12.));
    }
}
