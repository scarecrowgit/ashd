//! The small desktop on a theme's card (Themes.dc.html, `T` and the `svg`): 190×108 units, two
//! windows with text, the bar with its marks, in the colours of that theme whatever the shell
//! wears. Lumen shows the lit top of the focused window (the board's white line to it is not used),
//! Ash its accent frame.

use gpui::{Bounds, Corners, Edges, Hsla, IntoElement, Pixels, Styled as _, Window, canvas, fill, point, px, size};
use ashd_tokens::metrics::radius;
use ashd_ui::{Theme, alpha};

pub const W: f32 = 190.;
pub const H: f32 = 108.;

/// Strokes, half their width longer at both ends: x, y, length.
type Strokes = &'static [(f32, f32, f32)];
const TEXT: Strokes = &[(86., 18., 38.), (86., 26., 52.), (94., 34., 40.), (94., 42., 58.), (86., 58., 30.)];
const DIM: Strokes = &[(20., 18., 30.), (20., 26., 22.), (20., 34., 36.), (86., 50., 46.), (94., 66., 44.)];
const DOTS: Strokes = &[(10., 103., 16.), (78., 103., 0.), (88., 103., 0.), (98., 103., 0.), (108., 103., 0.), (172., 103., 10.)];
/// Lumen: the lit top of the focused window. Ash: two accents in its text.
const LIT_TOP: Strokes = &[(78.5, 6.5, 103.5)];
const ACCENTS: Strokes = &[(86., 34., 2.), (86., 42., 2.)];

/// What the picture is painted with.
struct Inks {
    bg: Hsla,
    surface: Hsla,
    line: Hsla,
    /// Frame of the focused window.
    edge: Hsla,
    text: Hsla,
    muted: Hsla,
    light: Hsla,
    prism: bool,
}

impl Inks {
    fn of(t: &Theme) -> Self {
        let prism = t.prism.is_some();
        Self {
            bg: t.bg,
            surface: t.surface,
            line: t.frame,
            edge: if prism { t.frame } else { t.accent },
            text: t.fg,
            muted: if prism { t.subtle } else { t.fg_muted },
            light: t.accent,
            prism,
        }
    }
}

/// The picture for `t`, `width` px wide.
pub fn picture(t: &Theme, width: f32) -> impl IntoElement + use<> {
    let inks = Inks::of(t);
    canvas(|_, _, _| {}, move |b, _, window, _| paint(b, &inks, window)).w(px(width)).h(px(width * H / W)).flex_none()
}

fn paint(b: Bounds<Pixels>, inks: &Inks, window: &mut Window) {
    let k = f32::from(b.size.width) / W;
    let at = |x: f32, y: f32, w: f32, h: f32| {
        Bounds::new(point(b.left() + px(x * k), b.top() + px(y * k)), size(px(w * k), px(h * k)))
    };
    let r = px(radius::by([4., 3., 2.]));
    window.paint_quad(fill(b, inks.bg).corner_radii(r));
    // A stroke of an outline lies half on each side of it.
    let mut frame = |x: f32, y: f32, w: f32, h: f32, line: Hsla| {
        window.paint_quad(fill(at(x - 0.5, y - 0.5, w + 1., h + 1.), inks.surface).border_widths(px(k)).border_color(line));
    };
    frame(14., 6., 58., 86., inks.line);
    frame(78., 6., 104., 86., inks.edge);
    window.paint_quad(
        fill(at(0., 97.5, W, H - 97.5), inks.surface)
            .corner_radii(Corners { bottom_left: r, bottom_right: r, ..Default::default() })
            .border_widths(Edges { top: px(k), ..Default::default() })
            .border_color(inks.line),
    );
    // The dots of the dock stay round, a line ends as the level says.
    let ends = |w: f32, len: f32| if len == 0. { w / 2. } else { radius::node(w) };
    let mut strokes = |list: Strokes, w: f32, color: Hsla| {
        for (x, y, len) in list {
            window.paint_quad(fill(at(x - w / 2., y - w / 2., len + w, w), color).corner_radii(px(ends(w, *len) * k)));
        }
    };
    strokes(TEXT, 1.5, alpha(inks.text, 0.8));
    strokes(DIM, 1.5, alpha(inks.muted, 0.7));
    strokes(DOTS, 3., inks.muted);
    if inks.prism {
        strokes(LIT_TOP, 1.5, inks.light);
    } else {
        strokes(ACCENTS, 1.5, inks.light);
    }
}

#[cfg(test)]
mod tests {
    use ashd_tokens::ThemeName;

    use super::*;

    #[test]
    fn colours_of_the_board() {
        // Themes.dc.html, `T`: line, muted text, accent of the two themes
        let hex = |c: Hsla| u32::from(gpui::Rgba::from(c)) >> 8;
        let of = |n| Inks::of(&Theme::get(n));
        let (l, a) = (of(ThemeName::Lumen), of(ThemeName::Ash));
        assert_eq!([l.bg, l.surface, l.line, l.edge, l.text, l.muted, l.light].map(hex), [0x0A0A0A, 0x111111, 0x2E2E2E, 0x2E2E2E, 0xEDEDED, 0x808080, 0xFFFFFF]);
        assert_eq!([a.bg, a.surface, a.line, a.edge, a.text, a.muted, a.light].map(hex), [0x111110, 0x161615, 0x2A2A27, 0xE0A458, 0xDAD7CF, 0x96938B, 0xE0A458]);
        assert!(l.prism && !a.prism);
    }

    #[test]
    fn strokes_stay_inside_the_picture() {
        for (x, y, len) in [TEXT, DIM, DOTS, LIT_TOP, ACCENTS].into_iter().flatten() {
            assert!(*x >= 1.5 && x + len <= W - 1.5 && *y >= 1.5 && *y <= H - 1.5);
        }
    }
}
