//! The gate: one line to type on and one line of words under it, the same on the lock and
//! the login (`.gate` in `ashd.css`). No box and no frame; the line itself says what is going
//! on: grey while empty, white under text, dim while shut, a band sliding along it while
//! something runs, the rainbow once it is open.

use std::time::Instant;

use ashd_gfx::{Painter, Sweep};
use ashd_tokens::Rgba;
use zeroize::Zeroizing;

use crate::{
    Spot,
    draw::{Ctx, Palette},
    foot::Icons,
    layout as L,
    motion::{BAND, Motion, SHIMMER, mix},
};

/// What stands in the field.
pub(crate) enum Typed {
    /// A secret: only its length.
    Dots(usize),
    /// The answer to a question greetd wants shown.
    Clear(Zeroizing<String>),
}

impl Typed {
    fn is_empty(&self) -> bool {
        match self {
            Typed::Dots(n) => *n == 0,
            Typed::Clear(s) => s.is_empty(),
        }
    }
}

/// The words under the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Say {
    pub text: String,
    /// Light runs through it: something is being done.
    pub working: bool,
}

impl Say {
    pub fn plain(text: impl Into<String>) -> Self {
        Self { text: text.into(), working: false }
    }
    pub fn working(text: impl Into<String>) -> Self {
        Self { text: text.into(), working: true }
    }
}

pub(crate) struct Gate {
    pub placeholder: String,
    pub typed: Typed,
    pub selected: bool,
    pub caret: bool,
    pub caps: bool,
    /// Short name of the keyboard layout.
    pub layout: Option<String>,
    /// The arrow button.
    pub submit: bool,
    /// Nothing is accepted for a while.
    pub shut: bool,
    pub busy: bool,
    /// Since when the way is free.
    pub open: Option<Instant>,
    pub say: Option<Say>,
}

impl Gate {
    /// Something in it moves by itself.
    pub fn working(&self) -> bool {
        self.busy || self.say.as_ref().is_some_and(|s| s.working)
    }

    pub fn line_color(&self, c: &Palette) -> Rgba {
        if self.open.is_some() {
            c.strong.with_alpha(0.0)
        } else if self.shut {
            c.line
        } else if self.typed.is_empty() {
            c.line_3
        } else {
            c.strong
        }
    }

    /// Draw with the box's top left at `at`; returns what can be clicked.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        m: &Motion,
        shake: f64,
        p: &mut Painter<'_>,
        cx: &mut Ctx<'_>,
        c: &Palette,
        at: (f64, f64),
        screen: (f64, f64),
        now: Instant,
    ) -> Vec<(Spot, [f64; 4])> {
        let shown = m.gate_in(now);
        let (x, y) = (at.0 + shake, at.1 + L::RISE * f64::from(1.0 - shown));
        p.with_alpha(shown, screen.0, screen.1, |p| {
            self.row(m, p, cx, c, (x, y), now);
            self.line(m, p, c, (x, y), screen, now);
            if let Some(say) = &self.say {
                let l = cx.fit(&say.text, &cx.sans(L::TEXT, c.muted), L::COL_W);
                let ty = y + L::ROW_H + L::SAY_GAP + L::TEXT_DROP;
                match m.turn(SHIMMER, now).filter(|_| say.working) {
                    Some(turn) => {
                        let w = l.width();
                        let x0 = x + w * (2.0 * turn - 1.0);
                        let stops = [(0.0, c.subtle), (0.3, c.subtle), (0.5, c.strong), (0.7, c.subtle), (1.0, c.subtle)];
                        p.text_gradient(&l, x, ty, &Sweep { x0, x1: x0 + 2.0 * w, stops: &stops, repeat: true });
                    }
                    None => p.text(&l, x, ty),
                }
            }
        });

        let mut hits = Vec::with_capacity(3);
        if self.submit {
            hits.push((Spot::Submit, submit_rect(at)));
        }
        hits.push((Spot::Field, [at.0, at.1, L::COL_W, L::ROW_H]));
        if self.say.is_some() {
            hits.push((Spot::Say, [at.0, at.1 + L::ROW_H, L::COL_W, 2.0 * L::SAY_GAP + L::TEXT_H]));
        }
        hits
    }

    /// Text on the left; layout code, Caps Lock and the arrow on the right.
    fn row(&self, m: &Motion, p: &mut Painter<'_>, cx: &mut Ctx<'_>, c: &Palette, (x, y): (f64, f64), now: Instant) {
        let cy = y + (L::ROW_H - 1.0) / 2.0;
        let mut right = x + L::COL_W;
        if self.submit {
            let [bx, by, w, h] = submit_rect((x, y));
            let lit = m.hover(Spot::Submit, now);
            p.fill_round_rect(bx, by, w, h, L::submit_radius(), mix(c.accent, c.accent_hover, lit));
            let pad = (L::SUBMIT - L::SUBMIT_ICON) / 2.0;
            p.icon(&Icons::get().arrow, bx + pad + L::SUBMIT_NUDGE * f64::from(lit), by + pad, L::SUBMIT_ICON, c.on_accent);
            right = bx - L::ROW_GAP;
        }
        if let Some(name) = &self.layout {
            let l = cx.layout(&name.to_uppercase(), &cx.mono(c.subtle));
            right -= L::TAG_PAD + l.width();
            p.text(&l, right, cy - l.height() / 2.0);
            right -= L::ROW_GAP;
        }
        if self.caps {
            let l = cx.layout("Caps Lock is on", &cx.sans(13.0, c.strong).line_height(1.45));
            right -= L::TAG_PAD + l.width();
            p.text(&l, right, cy - l.height() / 2.0);
            right -= L::ROW_GAP;
        }

        let room = right - x;
        let (mut caret_x, mut caret_h) = (x, f64::from(L::ASK_SIZE));
        if self.typed.is_empty() {
            // an open gate has nothing more to ask
            if self.open.is_none() {
                let l = cx.fit(&self.placeholder, &cx.sans(L::ASK_SIZE, c.subtle), room);
                p.text(&l, x, cy - l.height() / 2.0);
            }
        } else {
            let l = match &self.typed {
                Typed::Dots(n) => {
                    caret_h = f64::from(L::DOT_SIZE);
                    cx.layout(&"•".repeat(*n), &cx.sans(L::DOT_SIZE, c.strong).tracking_em(L::DOT_TRACKING_EM))
                }
                Typed::Clear(s) => cx.layout(s, &cx.sans(L::ASK_SIZE, c.strong)),
            };
            // what does not fit shows its end, where the caret is
            let w = l.width();
            let tx = x - (w + 2.0 - room).max(0.0);
            if self.selected {
                p.fill_rect(x, cy - caret_h / 2.0, w.min(room), caret_h, c.line_2);
            }
            p.clipped(x, y, room, L::ROW_H - 1.0, |p| p.text(&l, tx, cy - l.height() / 2.0));
            caret_x = tx + w;
        }
        if self.caret {
            p.vline(caret_x, cy - caret_h / 2.0, caret_h, 1.0, c.strong);
        }
    }

    fn line(&self, m: &Motion, p: &mut Painter<'_>, c: &Palette, (x, y): (f64, f64), screen: (f64, f64), now: Instant) {
        let ly = y + L::ROW_H - 1.0;
        p.hline(x, ly, L::COL_W, 1.0, m.line(now));
        if self.busy {
            // twice as wide as the line, tiled; at rest in the middle of its way
            let x0 = x + L::COL_W * m.turn(BAND, now).map_or(0.0, |t| 2.0 * t - 1.0);
            let [a, b, d, e, f] = c.spectrum;
            let colors = [a.with_alpha(0.0), a, b, d, e, f, f.with_alpha(0.0)];
            let stops: [(f32, Rgba); 7] = std::array::from_fn(|i| (i as f32 / 6.0, colors[i]));
            p.fill_rect_gradient(x, ly, L::COL_W, 1.0, &Sweep { x0, x1: x0 + 2.0 * L::COL_W, stops: &stops, repeat: true });
        }
        if let Some(since) = self.open {
            let t = m.open_in(since, now);
            p.with_alpha(t, screen.0, screen.1, |p| {
                let stops = c.spectrum_stops();
                let oy = ly - 1.0 + L::RISE * f64::from(1.0 - t);
                p.fill_rect_gradient(x, oy, L::COL_W, 2.0, &Sweep { x0: x, x1: x + L::COL_W, stops: &stops, repeat: false });
            });
        }
    }
}

/// 40×40 at the end of the row whose box starts at `at`.
fn submit_rect(at: (f64, f64)) -> [f64; 4] {
    let y = at.1 + (L::ROW_H - 1.0 - L::SUBMIT) / 2.0;
    [at.0 + L::COL_W - L::SUBMIT, y, L::SUBMIT, L::SUBMIT]
}
