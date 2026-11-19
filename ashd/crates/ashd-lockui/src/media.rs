//! det-07 right column: the media card (what is playing). The binary fills [`Media`] from
//! MPRIS; this module only draws it. No card while nothing plays or is paused.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use ashd_gfx::{Painter, vello::peniko};
use ashd_tokens::tokens;

use crate::{LockUi, draw::Ctx, layout as L};

/// The track on the lock screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Media {
    pub title: String,
    /// `artist · album` (either may be missing).
    pub subtitle: String,
    pub position: Option<Duration>,
    pub length: Option<Duration>,
    pub playing: bool,
    /// When `position` was read: while playing, the bar runs on from there.
    pub read_at: Option<Instant>,
    /// The cover (decoded by the binary), else the music glyph.
    pub art: Option<Art>,
}

/// Decoded cover pixels: straight-alpha RGBA8, row-major.
#[derive(Clone, Debug, PartialEq)]
pub struct Art(peniko::ImageData);

impl Art {
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
            return None;
        }
        Some(Self(peniko::ImageData {
            data: peniko::Blob::new(Arc::new(rgba)),
            format: peniko::ImageFormat::Rgba8,
            alpha_type: peniko::ImageAlphaType::Alpha,
            width,
            height,
        }))
    }
}

impl Media {
    /// The position now (`now` past `read_at` while playing), at most the length.
    pub fn position_at(&self, now: Instant) -> Option<Duration> {
        let pos = self.position?;
        let run = match (self.playing, self.read_at) {
            (true, Some(at)) => now.saturating_duration_since(at),
            _ => Duration::ZERO,
        };
        let p = pos + run;
        Some(self.length.map_or(p, |l| p.min(l)))
    }
}

/// `m:ss` / `h:mm:ss`.
pub fn clock(d: Duration) -> String {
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

pub(crate) fn card(ui: &LockUi, p: &mut Painter<'_>, cx: &mut Ctx<'_>, dw: f64, dh: f64, radius: f64, now: Instant) {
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
    match &m.art {
        Some(Art(img)) => p.image(img, ix + 1.0, iy + 1.0, COVER - 2.0, COVER - 2.0),
        None => p.icon(&ui.icons().music, ix + (COVER - GLYPH) / 2.0, iy + (COVER - GLYPH) / 2.0, GLYPH, c.fg_muted),
    }
    p.border(ix, iy, COVER, COVER, 1.0, radius, c.line);

    // title + subtitle, centred on the cover
    let tx = ix + COVER + ROW_GAP;
    let text_w = inner_w - COVER - ROW_GAP;
    let title = if m.title.is_empty() { "Unknown track" } else { m.title.as_str() };
    let title = fit(cx, title, &cx.sans(TITLE, c.fg).weight(500.0), text_w);
    let sub = (!m.subtitle.is_empty()).then(|| fit(cx, &m.subtitle, &cx.sans(SUB, c.fg_muted), text_w));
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
    if let (Some(pos), Some(len)) = (pos, m.length.filter(|l| !l.is_zero())) {
        let f = (pos.as_secs_f64() / len.as_secs_f64()).clamp(0.0, 1.0);
        if f > 0.0 {
            p.fill_rect(ix, by, inner_w * f, BAR_H, c.accent);
        }
    }
    let ty = by + BAR_H + TIMES_TOP;
    if let Some(pos) = pos {
        p.text(&cx.layout(&clock(pos), &times_style), ix, ty);
    }
    if let Some(len) = m.length {
        let l = cx.layout(&clock(len), &times_style);
        p.text(&l, ix + inner_w - l.width(), ty);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_runs_while_playing_and_stops_at_the_end() {
        let t0 = Instant::now();
        let mut m = Media {
            position: Some(Duration::from_secs(10)),
            length: Some(Duration::from_secs(12)),
            playing: true,
            read_at: Some(t0),
            ..Media::default()
        };
        assert_eq!(m.position_at(t0 + Duration::from_secs(1)), Some(Duration::from_secs(11)));
        assert_eq!(m.position_at(t0 + Duration::from_secs(9)), Some(Duration::from_secs(12)), "clamped to the length");
        m.playing = false;
        assert_eq!(m.position_at(t0 + Duration::from_secs(5)), Some(Duration::from_secs(10)), "paused: stands still");
        assert_eq!(clock(Duration::from_secs(134)), "2:14");
        assert_eq!(clock(Duration::from_secs(3725)), "1:02:05");
        assert!(Art::from_rgba(2, 2, vec![0; 16]).is_some());
        assert!(Art::from_rgba(2, 2, vec![0; 15]).is_none());
    }
}
