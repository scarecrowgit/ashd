//! The old lock's right column: a card with what is playing. It only shows; there is nothing
//! to press on it. No card while nothing plays or is paused.

use std::time::{Duration, Instant};

use ashd_gfx::Painter;
use ashd_tokens::tokens;

use super::{Ctx, Icons, layout as L};
use crate::{LockUi, media::Art};

/// `m:ss` / `h:mm:ss`.
fn clock(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

// det-07: padding 14, cover 52 (1 px line border), gap 12, title sans 13/500, subtitle 11
// muted (column gap 2), bar 3 px 12 below, times 11 muted 6 below.
const PAD: f64 = 14.0;
const COVER: f64 = 52.0;
const ROW_GAP: f64 = 12.0;
const TITLE: f32 = 13.0;
const SUB: f32 = 11.0;
const COL_GAP: f64 = 2.0;
const BAR_H: f64 = 3.0;
const BAR_TOP: f64 = 12.0;
const TIMES_TOP: f64 = 6.0;
const GLYPH: f64 = 20.0;

/// `s` cut with an ellipsis to fit `max` logical px.
fn fit(cx: &mut Ctx<'_>, s: &str, style: &ashd_gfx::TextStyle, max: f64) -> ashd_gfx::TextLayout {
    let full = cx.layout(s, style);
    if full.width() <= max {
        return full;
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let t: String = chars[..mid].iter().collect::<String>().trim_end().to_string() + "…";
        if cx.layout(&t, style).width() <= max { lo = mid } else { hi = mid - 1 }
    }
    let t: String = chars[..lo].iter().collect::<String>().trim_end().to_string() + "…";
    cx.layout(&t, style)
}

pub(super) fn card(ui: &LockUi, p: &mut Painter<'_>, cx: &mut Ctx<'_>, dw: f64, dh: f64, radius: f64, now: Instant) {
    let Some(m) = &ui.media else { return };
    let c = tokens(ui.theme).colors;
    let times_style = cx.sans(SUB, c.fg_muted);
    let times_h = cx.layout("0:00", &times_style).height();
    let inner_w = L::SIDE_W - 2.0 - 2.0 * PAD;
    let h = 2.0 + 2.0 * PAD + COVER + BAR_TOP + BAR_H + TIMES_TOP + times_h;
    let (x, y) = (dw - L::SIDE_RIGHT - L::SIDE_W, dh - L::SIDE_BOTTOM - h);
    p.fill_round_rect(x, y, L::SIDE_W, h, radius, c.surface);
    p.border(x, y, L::SIDE_W, h, 1.0, radius, c.line);

    // cover
    let (ix, iy) = (x + 1.0 + PAD, y + 1.0 + PAD);
    let card = m.card.as_ref();
    match card.and_then(|c| c.art.as_ref()) {
        Some(Art(img)) => p.image(img, ix + 1.0, iy + 1.0, COVER - 2.0, COVER - 2.0),
        None => p.icon(&Icons::get().music, ix + (COVER - GLYPH) / 2.0, iy + (COVER - GLYPH) / 2.0, GLYPH, c.fg_muted),
    }
    p.border(ix, iy, COVER, COVER, 1.0, radius, c.line);

    // title + subtitle, centred on the cover
    let tx = ix + COVER + ROW_GAP;
    let text_w = inner_w - COVER - ROW_GAP;
    let title = if m.title.is_empty() { "Unknown track" } else { m.title.as_str() };
    let title = fit(cx, title, &cx.sans(TITLE, c.fg).weight(500.0), text_w);
    let subtitle = m.subtitle();
    let sub = (!subtitle.is_empty()).then(|| fit(cx, &subtitle, &cx.sans(SUB, c.fg_muted), text_w));
    let col_h = title.height() + sub.as_ref().map_or(0.0, |s| COL_GAP + s.height());
    let ty = iy + (COVER - col_h) / 2.0;
    p.text(&title, tx, ty);
    if let Some(s) = &sub {
        p.text(s, tx, ty + title.height() + COL_GAP);
    }

    // progress
    let by = iy + COVER + BAR_TOP;
    p.fill_rect(ix, by, inner_w, BAR_H, c.line);
    let pos = m.position_at(now);
    if let (Some(pos), Some(len)) = (pos, card.and_then(|c| c.length).filter(|l| !l.is_zero())) {
        let f = (pos.as_secs_f64() / len.as_secs_f64()).clamp(0.0, 1.0);
        if f > 0.0 {
            p.fill_rect(ix, by, inner_w * f, BAR_H, c.accent);
        }
    }
    let ty = by + BAR_H + TIMES_TOP;
    if let Some(pos) = pos {
        p.text(&cx.layout(&clock(pos), &times_style), ix, ty);
    }
    if let Some(len) = card.and_then(|c| c.length) {
        let l = cx.layout(&clock(len), &times_style);
        p.text(&l, ix + inner_w - l.width(), ty);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(clock(Duration::from_secs(134)), "2:14");
        assert_eq!(clock(Duration::from_secs(3725)), "1:02:05");
    }
}
