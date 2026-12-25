//! The clocks of what moves on both screens: the gate coming in, the colour of its line, the
//! loops of the band and the shimmer, hover. [`Motion::sync`] compares every frame with the
//! one before, so the state machine only says what is, never what changed.
//!
//! With reduced motion everything is in place at once and the loops stand still.

use std::time::{Duration, Instant};

use ashd_gfx::anim::Tween;
use ashd_tokens::{Rgba, motion::Bezier};

use crate::Spot;

/// The curve for moving (Rules board).
pub(crate) const EASE_OUT: Bezier = Bezier(0.22, 1.0, 0.36, 1.0);
const GATE_MS: u64 = 180;
const HOVER_MS: u64 = 180;
const LINE_MS: u64 = 280;
/// The open line's entrance.
pub(crate) const OPEN_MS: u64 = 260;
/// Loops: the band on the line and the light in a text.
pub(crate) const BAND: f64 = 1.6;
pub(crate) const SHIMMER: f64 = 1.8;

/// Straight mix of two colours, alpha included.
pub(crate) fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let ch = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Rgba { r: ch(a.r, b.r), g: ch(a.g, b.g), b: ch(a.b, b.b), a: ch(a.a, b.a) }
}

#[derive(Clone, Copy, Debug)]
struct LineFade {
    from: Rgba,
    to: Rgba,
    since: Option<Instant>,
}

#[derive(Clone, Copy, Debug)]
struct Hover {
    spot: Spot,
    from: f32,
    on: bool,
    since: Instant,
}

#[derive(Debug, Default)]
pub(crate) struct Motion {
    pub reduce: bool,
    gate: Option<Instant>,
    line: Option<LineFade>,
    busy: Option<Instant>,
    hover: Vec<Hover>,
}

impl Motion {
    /// What this frame shows: the gate with its line colour and whether something runs, or no
    /// gate.
    pub fn sync(&mut self, gate: Option<(Rgba, bool)>, now: Instant) {
        self.hover.retain(|h| h.on || h.since + Duration::from_millis(HOVER_MS) > now);
        let Some((line, busy)) = gate else {
            (self.gate, self.line, self.busy) = (None, None, None);
            return;
        };
        self.gate.get_or_insert(now);
        match self.line {
            None => self.line = Some(LineFade { from: line, to: line, since: None }),
            Some(l) if l.to != line => self.line = Some(LineFade { from: self.line(now), to: line, since: Some(now) }),
            Some(_) => {}
        }
        if !busy {
            self.busy = None;
        } else {
            self.busy.get_or_insert(now);
        }
    }

    fn progress(&self, since: Instant, ms: u64, now: Instant) -> f32 {
        if self.reduce { 1.0 } else { Tween::new(since, ms, EASE_OUT).value(now) }
    }

    /// The gate's entrance, 0..=1.
    pub fn gate_in(&self, now: Instant) -> f32 {
        self.gate.map_or(1.0, |at| self.progress(at, GATE_MS, now))
    }

    /// Entrance of the line that opened at `since`.
    pub fn open_in(&self, since: Instant, now: Instant) -> f32 {
        self.progress(since, OPEN_MS, now)
    }

    pub fn line(&self, now: Instant) -> Rgba {
        self.line.map_or(Rgba::default(), |l| l.since.map_or(l.to, |at| mix(l.from, l.to, self.progress(at, LINE_MS, now))))
    }

    /// Where a loop of `period` seconds is, 0..1; `None`: it stands still.
    pub fn turn(&self, period: f64, now: Instant) -> Option<f64> {
        if self.reduce {
            return None;
        }
        self.busy.map(|at| (now.saturating_duration_since(at).as_secs_f64() / period).fract())
    }

    /// The pointer went from one spot to another (or to none).
    pub fn set_hover(&mut self, spot: Option<Spot>, now: Instant) {
        for i in 0..self.hover.len() {
            let h = self.hover[i];
            let on = Some(h.spot) == spot;
            if h.on != on {
                self.hover[i] = Hover { from: self.hover(h.spot, now), on, since: now, ..h };
            }
        }
        if let Some(spot) = spot
            && !self.hover.iter().any(|h| h.spot == spot)
        {
            self.hover.push(Hover { spot, from: 0.0, on: true, since: now });
        }
    }

    /// How lit a spot is, 0..=1.
    pub fn hover(&self, spot: Spot, now: Instant) -> f32 {
        self.hover.iter().find(|h| h.spot == spot).map_or(0.0, |h| {
            let to = if h.on { 1.0 } else { 0.0 };
            h.from + (to - h.from) * self.progress(h.since, HOVER_MS, now)
        })
    }

    fn ends(&self) -> impl Iterator<Item = Instant> + '_ {
        let end = |at: Instant, ms| at + Duration::from_millis(ms);
        [self.gate.map(|at| end(at, GATE_MS)), self.line.and_then(|l| l.since).map(|at| end(at, LINE_MS))]
            .into_iter()
            .flatten()
            .chain(self.hover.iter().map(move |h| end(h.since, HOVER_MS)))
    }

    pub fn animating(&self, now: Instant) -> bool {
        !self.reduce && (self.busy.is_some() || self.ends().any(|t| t > now))
    }

    /// The next end of a transition: the frame at rest is drawn then.
    pub fn next_wakeup(&self, now: Instant) -> Option<Instant> {
        self.ends().filter(|t| *t > now).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Button;

    const A: Rgba = Rgba::rgb(0x5A5A5A);
    const B: Rgba = Rgba::rgb(0xFFFFFF);

    #[test]
    fn the_gate_comes_in_and_its_line_changes_colour() {
        let t0 = Instant::now();
        let ms = |v| t0 + Duration::from_millis(v);
        let mut m = Motion::default();
        m.sync(None, t0);
        assert!(!m.animating(t0));
        m.sync(Some((A, false)), t0);
        assert_eq!(m.gate_in(t0), 0.0);
        assert_eq!(m.line(t0), A, "the first colour does not fade in");
        assert!(m.animating(ms(100)) && !m.animating(ms(180)));
        assert_eq!(m.next_wakeup(ms(100)), Some(ms(180)));
        m.sync(Some((B, false)), ms(1000));
        assert_eq!(m.line(ms(1000)), A);
        assert!(m.animating(ms(1100)));
        assert_eq!(m.line(ms(1280)), B);
        assert!(!m.animating(ms(1280)), "at rest: no frames");
    }

    #[test]
    fn loops_run_only_while_busy() {
        let t0 = Instant::now();
        let mut m = Motion::default();
        m.sync(Some((A, true)), t0);
        assert!(m.animating(t0 + Duration::from_secs(9)));
        assert!((m.turn(BAND, t0 + Duration::from_millis(2000)).unwrap() - 0.25).abs() < 1e-6);
        m.sync(Some((A, false)), t0 + Duration::from_secs(9));
        assert!(!m.animating(t0 + Duration::from_secs(9)));
        assert_eq!(m.turn(BAND, t0), None);
    }

    #[test]
    fn reduced_motion_is_in_place_at_once() {
        let t0 = Instant::now();
        let mut m = Motion { reduce: true, ..Motion::default() };
        m.sync(Some((A, true)), t0);
        m.sync(Some((B, true)), t0);
        m.set_hover(Some(Spot::Submit), t0);
        assert_eq!((m.gate_in(t0), m.line(t0), m.hover(Spot::Submit, t0)), (1.0, B, 1.0));
        assert_eq!(m.turn(SHIMMER, t0), None);
        assert!(!m.animating(t0));
    }

    #[test]
    fn hover_fades_both_ways() {
        let t0 = Instant::now();
        let ms = |v| t0 + Duration::from_millis(v);
        let mut m = Motion::default();
        let (a, b) = (Spot::Button(Button::Reboot), Spot::Submit);
        m.set_hover(Some(a), t0);
        assert_eq!(m.hover(a, ms(180)), 1.0);
        m.set_hover(Some(b), ms(200));
        assert_eq!((m.hover(a, ms(200)), m.hover(b, ms(200))), (1.0, 0.0));
        assert_eq!((m.hover(a, ms(380)), m.hover(b, ms(380))), (0.0, 1.0));
        m.set_hover(None, ms(400));
        m.sync(None, ms(600));
        assert!(!m.animating(ms(600)));
        assert!(m.hover.is_empty());
    }
}
