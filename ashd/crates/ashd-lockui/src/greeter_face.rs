//! Face sign-in on the greeter: the avatar is the scanner (board "Face unlock in greetd ·
//! Lumen", `docs/design/pages/lumen-login-face.html`).
//!
//! Only the state and its animation clock; [`crate::GreeterUi`] decides when to scan and
//! `greeter_draw.rs` paints it. Without [`crate::GreeterUi::enable_face`] the state stays
//! [`FaceState::Off`] and the screen is the plain password login.

use std::time::{Duration, Instant};

use ashd_gfx::anim::{Shake, Tween};
use ashd_tokens::motion::{DUR_FAST, DUR_INSTANT, EASE_STANDARD, SPRING_SHAKE};

/// The frame closes in this many ms ("180 ms, standard").
const FRAME_MS: u64 = 180;
/// The check stays this long, after the frame closed, before the screen fades.
const CHECK_HOLD: Duration = Duration::from_millis(500);
/// Scan line: down and back.
const SCAN_PERIOD: f64 = 1.6;
/// "Not recognized" shake of the frame: first excursion.
const SHAKE_PX: f32 = 7.0;

/// Why there was no scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceReason {
    /// Nobody recorded this user's face.
    NoModel,
    LidClosed,
    /// Missing, busy, or the face module gave up before scanning.
    Camera,
}

impl FaceReason {
    pub fn text(self) -> &'static str {
        match self {
            FaceReason::NoModel => "No saved face for this user",
            FaceReason::LidClosed => "The lid is closed",
            FaceReason::Camera => "The camera is not available",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FaceState {
    /// The plain avatar.
    #[default]
    Off,
    /// After a log out: a key or a click on the avatar starts the scan.
    Waiting,
    Scanning,
    Recognized,
    /// A scan ran and did not match; a click on the avatar scans again.
    Missed,
    Unavailable(FaceReason),
}

/// What the avatar box shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Glyph {
    Letter,
    Face,
    Check,
}

impl FaceState {
    pub(crate) fn glyph(self) -> Glyph {
        match self {
            FaceState::Off | FaceState::Waiting | FaceState::Unavailable(_) => Glyph::Letter,
            FaceState::Scanning | FaceState::Missed => Glyph::Face,
            FaceState::Recognized => Glyph::Check,
        }
    }

    /// Only the corners of the frame are drawn.
    fn open_frame(self) -> bool {
        self.glyph() == Glyph::Face
    }
}

/// What the face module said, as far as the greeter cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Notice {
    /// The camera goes on now.
    Scan,
    Trouble(FaceReason),
    /// Nothing the screen does not say already.
    Chatter,
}

/// Howdy 3 (and the 2.x wording of the first one). `None`: some other module's message.
pub(crate) fn notice(text: &str) -> Option<Notice> {
    let t = text.to_lowercase();
    if t.contains("attempting fac") {
        Some(Notice::Scan)
    } else if t.contains("no face model") {
        Some(Notice::Trouble(FaceReason::NoModel))
    } else if t.contains("closed lid") {
        Some(Notice::Trouble(FaceReason::LidClosed))
    } else if t.contains("open camera") {
        Some(Notice::Trouble(FaceReason::Camera))
    } else if ["failure,", "face detection", "identified face"].iter().any(|p| t.starts_with(p)) {
        Some(Notice::Chatter)
    } else {
        None
    }
}

/// State plus the clocks of its transitions.
#[derive(Debug)]
pub(crate) struct FaceUi {
    pub enabled: bool,
    pub reduce_motion: bool,
    state: FaceState,
    prev: FaceState,
    changed: Option<Instant>,
    /// The camera is on (howdy said so and the conversation has not moved on).
    camera: bool,
    camera_changed: Option<Instant>,
    /// A camera light or model problem reported during this scan.
    pub trouble: Option<FaceReason>,
    /// howdy's notice arrived during this scan.
    pub scanned: bool,
    /// The name of the last scan: leaving the name field scans again only for another one.
    pub scanned_for: Option<String>,
    shake: Option<Shake>,
}

impl FaceUi {
    pub fn new() -> Self {
        Self {
            enabled: false,
            reduce_motion: false,
            state: FaceState::Off,
            prev: FaceState::Off,
            changed: None,
            camera: false,
            camera_changed: None,
            trouble: None,
            scanned: false,
            scanned_for: None,
            shake: None,
        }
    }

    pub fn state(&self) -> FaceState {
        self.state
    }

    pub fn set(&mut self, state: FaceState, now: Instant) {
        if state == self.state {
            return;
        }
        self.prev = self.state;
        self.state = state;
        self.changed = Some(now);
        self.shake = (state == FaceState::Missed && !self.reduce_motion).then(|| Shake::new(now, SPRING_SHAKE, SHAKE_PX));
    }

    #[cfg(test)]
    pub fn camera(&self) -> bool {
        self.camera
    }

    pub fn set_camera(&mut self, on: bool, now: Instant) {
        if self.camera != on {
            self.camera = on;
            self.camera_changed = Some(now);
        }
    }

    fn ms(&self, full: u64) -> u64 {
        if self.reduce_motion { DUR_INSTANT.min(full) } else { full }
    }

    fn progress(&self, since: Option<Instant>, ms: u64, now: Instant) -> f64 {
        since.map_or(1.0, |at| f64::from(Tween::new(at, self.ms(ms), EASE_STANDARD).value(now)))
    }

    /// Opacity of a glyph (120 ms crossfade).
    pub fn glyph_alpha(&self, glyph: Glyph, now: Instant) -> f32 {
        let t = self.progress(self.changed, DUR_FAST, now) as f32;
        let at = |s: FaceState| if s.glyph() == glyph { 1.0 } else { 0.0 };
        at(self.prev) * (1.0 - t) + at(self.state) * t
    }

    /// 0 = only the corners of the frame, 1 = closed.
    pub fn frame_closed(&self, now: Instant) -> f64 {
        let t = self.progress(self.changed, FRAME_MS, now);
        let at = |s: FaceState| if s.open_frame() { 0.0 } else { 1.0 };
        at(self.prev) * (1.0 - t) + at(self.state) * t
    }

    /// Opacity of the IR lamp.
    pub fn lamp_alpha(&self, now: Instant) -> f32 {
        let t = self.progress(self.camera_changed, DUR_FAST, now) as f32;
        if self.camera { t } else { 1.0 - t }
    }

    /// Scan line offset from the middle, −1 (top) … 1 (bottom); `None` while not scanning.
    /// It stands still in the middle with reduced motion.
    pub fn scan_line(&self, now: Instant) -> Option<f64> {
        if self.state != FaceState::Scanning {
            return None;
        }
        if self.reduce_motion {
            return Some(0.0);
        }
        let t = self.changed.map_or(0.0, |at| now.saturating_duration_since(at).as_secs_f64()) / SCAN_PERIOD;
        let half = t.fract() * 2.0;
        let ease = |x: f64| f64::from(ashd_tokens::motion::Bezier(0.45, 0.0, 0.55, 1.0).eval(x as f32));
        Some(if half < 1.0 { ease(half) * 2.0 - 1.0 } else { 1.0 - ease(half - 1.0) * 2.0 })
    }

    pub fn shake_offset(&self, now: Instant) -> f64 {
        self.shake.map_or(0.0, |s| f64::from(s.offset(now)))
    }

    /// How long the check stays before the screen fades.
    pub fn hold(&self) -> Duration {
        Duration::from_millis(self.ms(FRAME_MS)) + CHECK_HOLD
    }

    pub fn animating(&self, now: Instant) -> bool {
        let running = |since: Option<Instant>, ms| since.is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(self.ms(ms)));
        (self.state == FaceState::Scanning && !self.reduce_motion)
            || running(self.changed, FRAME_MS)
            || running(self.camera_changed, DUR_FAST)
            || self.shake.is_some_and(|s| !s.settled(now))
    }

    /// Ends of the transitions, for a last frame at rest after the frame callbacks stop.
    pub fn next_wakeup(&self, now: Instant) -> Option<Instant> {
        [self.changed.map(|t| t + Duration::from_millis(FRAME_MS)), self.camera_changed.map(|t| t + Duration::from_millis(DUR_FAST)), self.shake.map(|s| s.end())]
            .into_iter()
            .flatten()
            .filter(|t| *t > now)
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn howdy_messages() {
        assert_eq!(notice("Attempting facial authentication"), Some(Notice::Scan));
        assert_eq!(notice("Attempting face detection"), Some(Notice::Scan), "howdy 2.x");
        assert_eq!(notice("Failure, no face model known"), Some(Notice::Trouble(FaceReason::NoModel)));
        assert_eq!(notice("Skipped authentication, closed lid detected"), Some(Notice::Trouble(FaceReason::LidClosed)));
        assert_eq!(notice("Failure, not possible to open camera at configured path"), Some(Notice::Trouble(FaceReason::Camera)));
        assert_eq!(notice("Failure, timeout reached"), Some(Notice::Chatter));
        assert_eq!(notice("Face detection image too dark"), Some(Notice::Chatter));
        assert_eq!(notice("Identified face as vxwwx"), Some(Notice::Chatter));
        assert_eq!(notice("Your password expires in 3 days"), None);
    }

    #[test]
    fn frame_closes_and_glyphs_crossfade() {
        let t0 = Instant::now();
        let ms = |v| t0 + Duration::from_millis(v);
        let mut f = FaceUi::new();
        assert_eq!((f.frame_closed(t0), f.glyph_alpha(Glyph::Letter, t0)), (1.0, 1.0));
        f.set(FaceState::Scanning, t0);
        assert_eq!(f.glyph_alpha(Glyph::Face, ms(200)), 1.0);
        assert_eq!(f.frame_closed(ms(200)), 0.0);
        f.set(FaceState::Recognized, ms(1000));
        assert!(f.frame_closed(ms(1060)) > 0.0 && f.frame_closed(ms(1060)) < 1.0);
        assert!(f.animating(ms(1060)));
        assert_eq!(f.frame_closed(ms(1180)), 1.0);
        assert_eq!(f.glyph_alpha(Glyph::Check, ms(1180)), 1.0);
        assert_eq!(f.glyph_alpha(Glyph::Face, ms(1180)), 0.0);
        assert!(!f.animating(ms(1180)));
        assert_eq!(f.hold(), Duration::from_millis(680));
    }

    #[test]
    fn scan_line_goes_down_and_back() {
        let t0 = Instant::now();
        let mut f = FaceUi::new();
        assert_eq!(f.scan_line(t0), None);
        f.set(FaceState::Scanning, t0);
        let at = |v| f.scan_line(t0 + Duration::from_millis(v)).unwrap();
        assert!((at(0) + 1.0).abs() < 0.01);
        assert!(at(400).abs() < 0.02);
        assert!((at(800) - 1.0).abs() < 0.01);
        assert!((at(1600) + 1.0).abs() < 0.01);
    }

    #[test]
    fn reduced_motion_stands_still() {
        let t0 = Instant::now();
        let mut f = FaceUi::new();
        f.reduce_motion = true;
        f.set(FaceState::Scanning, t0);
        assert_eq!(f.scan_line(t0 + Duration::from_millis(300)), Some(0.0));
        assert!(!f.animating(t0 + Duration::from_millis(100)), "80 ms fades only");
        f.set(FaceState::Missed, t0 + Duration::from_secs(4));
        assert_eq!(f.shake_offset(t0 + Duration::from_millis(4020)), 0.0);
    }
}
