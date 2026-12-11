//! The flip slot's clock (board "Status bar — flip slot"), plain data: which face is up,
//! when the next automatic flip is due, the hold after a click, the hover pause and the
//! roll between faces.
//!
//! - The second face exists only while [`Flip::set_available`] says so (a Bluetooth audio
//!   device is connected, or a pinned device is); without it the slot is the system face,
//!   nothing flips and nothing is clickable.
//! - Auto-flip every [`PERIOD`]; hovering pauses it (the period starts again on leave); a
//!   click or a wheel notch flips at once and holds that face for [`HOLD`].
//! - A flip is a vertical roll of [`roll_ms`] (the old face up and out, the new one from
//!   below); under reduced motion a short crossfade.
//!
//! Nothing here asks for frames: the bar wakes for [`Flip::next_wake`] (a flip or the end of
//! a hold) and draws the roll while [`Flip::roll`] says it runs. The progress line wakes
//! the bar once per pixel it grows ([`Flip::line_wake`], ~20 Hz on a 200 px slot), not
//! every frame.

use std::time::{Duration, Instant};

use ashd_ui::anim;

/// Auto-flip period.
pub const PERIOD: Duration = Duration::from_secs(10);
/// A click (or a wheel notch) keeps its face this long before auto-flip resumes.
pub const HOLD: Duration = Duration::from_secs(30);
/// The roll: 280 ms on the standard curve (`motion::timing::MODE_SWITCH`).
pub const ROLL_MS: u64 = ashd_tokens::motion::timing::MODE_SWITCH;
/// The faces fade over the first 200 ms of the roll (`opacity 200ms`).
pub const FADE_MS: u64 = 200;

/// Duration of a roll now (slow-motion scale applied; reduced motion: the 80 ms fade).
pub fn roll_ms() -> u64 {
    if anim::reduced_motion() { anim::duration_ms(ashd_tokens::motion::timing::REDUCED_FADE) } else { anim::duration_ms(ROLL_MS) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// CPU / MEM.
    System,
    /// Device batteries.
    Bluetooth,
}

impl Face {
    pub fn other(self) -> Self {
        match self {
            Self::System => Self::Bluetooth,
            Self::Bluetooth => Self::System,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Roll {
    pub from: Face,
    pub start: Instant,
}

#[derive(Clone, Debug)]
pub struct Flip {
    face: Face,
    available: bool,
    /// Start of the current auto-flip period.
    period_start: Instant,
    hold_until: Option<Instant>,
    hovered: bool,
    roll: Option<Roll>,
}

impl Flip {
    pub fn new(now: Instant) -> Self {
        Self { face: Face::System, available: false, period_start: now, hold_until: None, hovered: false, roll: None }
    }

    pub fn face(&self) -> Face {
        self.face
    }

    pub fn available(&self) -> bool {
        self.available
    }

    pub fn hovered(&self) -> bool {
        self.hovered
    }

    fn show(&mut self, face: Face, now: Instant) {
        if face != self.face {
            self.roll = Some(Roll { from: self.face, start: now });
            self.face = face;
        }
        self.period_start = now;
    }

    /// The second face appeared / went. Going away rolls back to the system face.
    pub fn set_available(&mut self, on: bool, now: Instant) {
        if on == self.available {
            return;
        }
        self.available = on;
        self.hold_until = None;
        self.period_start = now;
        if !on {
            self.show(Face::System, now);
        }
    }

    /// Show `face` and stay there (test fixture: `ASHD_BAR_FLIP`).
    pub fn force(&mut self, face: Face, now: Instant) {
        self.show(face, now);
        self.roll = None;
        self.hold_until = Some(now + Duration::from_secs(365 * 24 * 3600));
    }

    /// A click (or a wheel notch): flip now and hold the new face for [`HOLD`].
    pub fn click(&mut self, now: Instant) {
        if !self.available {
            return;
        }
        self.show(self.face.other(), now);
        self.hold_until = Some(now + HOLD);
    }

    /// The pointer entered / left the slot. Leaving starts a fresh period.
    pub fn set_hovered(&mut self, hovered: bool, now: Instant) {
        if hovered == self.hovered {
            return;
        }
        self.hovered = hovered;
        if !hovered {
            self.period_start = now;
        }
    }

    fn held(&self, now: Instant) -> bool {
        self.hold_until.is_some_and(|h| now < h)
    }

    /// Auto-flip is paused (hover, or the hold after a click).
    pub fn paused(&self, now: Instant) -> bool {
        self.hovered || self.held(now)
    }

    /// Advance the clock: ends a hold that is over, flips when the period is up. Returns
    /// whether the face changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        if let Some(r) = self.roll
            && now.duration_since(r.start) >= Duration::from_millis(roll_ms())
        {
            self.roll = None;
        }
        if !self.available {
            return false;
        }
        if let Some(h) = self.hold_until {
            if now < h {
                return false;
            }
            self.hold_until = None;
            self.period_start = self.period_start.max(h);
        }
        if self.hovered {
            self.period_start = now;
            return false;
        }
        if now.duration_since(self.period_start) >= PERIOD {
            self.show(self.face.other(), now);
            return true;
        }
        false
    }

    /// 0..=1 of the way to the next flip (the progress line); 0 while paused or without a
    /// second face.
    pub fn progress(&self, now: Instant) -> f32 {
        if !self.available || self.paused(now) {
            return 0.0;
        }
        (now.duration_since(self.period_start).as_secs_f32() / PERIOD.as_secs_f32()).clamp(0.0, 1.0)
    }

    /// When the progress line drawn `width` px wide at full progress (rounded to whole
    /// pixels) gains its next pixel; `None` while it stands still (paused, no second face).
    pub fn line_wake(&self, now: Instant, width: f32) -> Option<Duration> {
        if !self.available || self.paused(now) || width <= 0.0 {
            return None;
        }
        let period = PERIOD.as_secs_f32();
        let elapsed = now.duration_since(self.period_start).as_secs_f32();
        // the rounded width steps up when width · p crosses the next half pixel
        let next = (((elapsed / period) * width).round() + 0.5) / width * period;
        Some(Duration::from_secs_f32((next - elapsed).max(0.001)))
    }

    /// When the bar has to wake up next: the flip, or the end of the hold; `None` while
    /// there is nothing to wait for (no second face, or hovered: leaving restarts it).
    pub fn next_wake(&self, now: Instant) -> Option<Duration> {
        if !self.available || self.hovered {
            return None;
        }
        let at = match self.hold_until {
            Some(h) => h,
            None => self.period_start + PERIOD,
        };
        Some(at.saturating_duration_since(now))
    }

    /// The running roll: where it comes from and 0..1 of its duration; `None` when the
    /// faces stand still.
    pub fn roll(&self, now: Instant) -> Option<(Face, f32)> {
        let r = self.roll?;
        let t = now.duration_since(r.start).as_secs_f32() * 1000.0 / roll_ms().max(1) as f32;
        (t < 1.0).then_some((r.from, t))
    }
}

/// The two faces' vertical offset (fraction of the slot height) and opacity at roll time
/// `t` (0..1): the old face goes up and fades, the new one comes from below. Reduced motion:
/// no travel, a crossfade.
pub fn roll_frame(t: f32, reduced: bool) -> ((f32, f32), (f32, f32)) {
    let t = t.clamp(0.0, 1.0);
    if reduced {
        return ((0.0, 1.0 - t), (0.0, t));
    }
    let y = anim::ease_standard(t);
    // the fade is done after FADE_MS of the ROLL_MS
    let f = anim::ease_standard((t * ROLL_MS as f32 / FADE_MS as f32).min(1.0));
    ((-y, 1.0 - f), (1.0 - y, f))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn nothing_flips_without_a_second_face() {
        let t0 = Instant::now();
        let mut f = Flip::new(t0);
        assert!(!f.tick(t0 + s(60)));
        f.click(t0 + s(61));
        assert_eq!(f.face(), Face::System);
        assert_eq!(f.progress(t0 + s(61)), 0.0);
        assert_eq!(f.next_wake(t0), None);
    }

    #[test]
    fn auto_flips_every_ten_seconds() {
        let t0 = Instant::now();
        let mut f = Flip::new(t0);
        f.set_available(true, t0);
        assert_eq!(f.next_wake(t0), Some(PERIOD));
        assert!((f.progress(t0 + s(5)) - 0.5).abs() < 1e-3);
        assert!(!f.tick(t0 + s(9)));
        assert!(f.tick(t0 + s(10)));
        assert_eq!(f.face(), Face::Bluetooth);
        assert!(f.roll(t0 + s(10)).is_some(), "it rolls");
        assert_eq!(f.progress(t0 + s(10)), 0.0, "a new period");
        assert!(f.tick(t0 + s(20)));
        assert_eq!(f.face(), Face::System);
    }

    #[test]
    fn the_line_wakes_once_per_pixel() {
        let t0 = Instant::now();
        let mut f = Flip::new(t0);
        assert_eq!(f.line_wake(t0, 200.0), None, "no second face");
        f.set_available(true, t0);
        // 200 px over 10 s: a pixel every 50 ms, the first half pixel at 25 ms
        let w = f.line_wake(t0, 200.0).unwrap();
        assert!((w.as_secs_f32() - 0.025).abs() < 1e-3, "{w:?}");
        let w = f.line_wake(t0 + Duration::from_millis(1030), 200.0).unwrap();
        assert!((w.as_secs_f32() - 0.045).abs() < 1e-3, "{w:?}");
        f.set_hovered(true, t0 + s(2));
        assert_eq!(f.line_wake(t0 + s(2), 200.0), None, "paused");
    }

    #[test]
    fn hover_pauses_and_leaving_starts_a_fresh_period() {
        let t0 = Instant::now();
        let mut f = Flip::new(t0);
        f.set_available(true, t0);
        f.set_hovered(true, t0 + s(8));
        assert_eq!(f.next_wake(t0 + s(8)), None);
        assert_eq!(f.progress(t0 + s(9)), 0.0);
        assert!(!f.tick(t0 + s(30)), "paused");
        f.set_hovered(false, t0 + s(31));
        assert!(!f.tick(t0 + s(40)));
        assert!(f.tick(t0 + s(41)));
    }

    #[test]
    fn a_click_flips_at_once_and_holds_for_thirty_seconds() {
        let t0 = Instant::now();
        let mut f = Flip::new(t0);
        f.set_available(true, t0);
        f.click(t0 + s(3));
        assert_eq!(f.face(), Face::Bluetooth);
        assert!(f.paused(t0 + s(4)));
        assert_eq!(f.next_wake(t0 + s(3)), Some(HOLD));
        assert!(!f.tick(t0 + s(20)));
        // the hold ends at 33 s; the next flip is a full period after that
        assert!(!f.tick(t0 + s(33)));
        assert!(!f.paused(t0 + s(34)));
        assert!(!f.tick(t0 + s(42)));
        assert!(f.tick(t0 + s(43)));
        assert_eq!(f.face(), Face::System);
        // a second click flips back
        f.click(t0 + s(44));
        assert_eq!(f.face(), Face::Bluetooth);
    }

    #[test]
    fn losing_the_second_face_rolls_back_to_the_system() {
        let t0 = Instant::now();
        let mut f = Flip::new(t0);
        f.set_available(true, t0);
        f.click(t0);
        f.set_available(false, t0 + s(1));
        assert_eq!(f.face(), Face::System);
        assert!(f.roll(t0 + s(1)).is_some());
        assert!(f.roll(t0 + s(2)).is_none(), "the roll ends");
        assert_eq!(f.next_wake(t0 + s(2)), None);
        // coming back starts on the system face with a fresh period
        f.set_available(true, t0 + s(5));
        assert_eq!((f.face(), f.next_wake(t0 + s(5))), (Face::System, Some(PERIOD)));
    }

    #[test]
    fn the_roll_moves_up_and_fades() {
        let ((y0, o0), (y1, o1)) = roll_frame(0.0, false);
        assert_eq!((y0, o0, y1, o1), (0.0, 1.0, 1.0, 0.0));
        let ((y0, o0), (y1, o1)) = roll_frame(1.0, false);
        assert!((y0 + 1.0).abs() < 1e-3 && o0.abs() < 1e-3 && y1.abs() < 1e-3 && (o1 - 1.0).abs() < 1e-3);
        // the fade is over before the travel
        let ((_, o0), (y1, o1)) = roll_frame(200.0 / 280.0, false);
        assert!(o0 < 0.01 && o1 > 0.99 && y1 > 0.0);
        // reduced motion: a crossfade in place
        let ((y0, o0), (y1, o1)) = roll_frame(0.5, true);
        assert_eq!((y0, y1), (0.0, 0.0));
        assert!((o0 - 0.5).abs() < 1e-3 && (o1 - 0.5).abs() < 1e-3);
    }
}
