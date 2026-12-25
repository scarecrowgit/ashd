//! Face sign-in on the greeter (boards `LoginFace`, `LoginUnknown`): the state of the scan
//! and the lamp that says the camera is on.
//!
//! [`crate::GreeterUi`] decides when to scan and `greeter_draw.rs` finds the words. Without
//! [`crate::GreeterUi::enable_face`] the state stays [`FaceState::Off`] and the screen is the
//! plain password login.

use std::time::{Duration, Instant};

use ashd_gfx::anim::Tween;
use ashd_tokens::motion::{DUR_FAST, DUR_INSTANT, EASE_STANDARD};

/// The line opens in this many ms ...
const OPEN_MS: u64 = 180;
/// ... and stays this long before the screen fades.
const OPEN_HOLD: Duration = Duration::from_millis(500);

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
    /// Nothing to say about a face.
    #[default]
    Off,
    /// After a log out: a key or a click on the words starts the scan.
    Waiting,
    Scanning,
    Recognized,
    /// A scan ran and did not match; Escape or a click on the words scans again.
    Missed,
    Unavailable(FaceReason),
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

/// State plus the clock of the lamp.
#[derive(Debug)]
pub(crate) struct FaceUi {
    pub enabled: bool,
    pub reduce_motion: bool,
    state: FaceState,
    /// The camera is on (howdy said so and the conversation has not moved on).
    camera: bool,
    camera_changed: Option<Instant>,
    /// A camera light or model problem reported during this scan.
    pub trouble: Option<FaceReason>,
    /// howdy's notice arrived during this scan.
    pub scanned: bool,
    /// The name of the last scan: leaving the name field scans again only for another one.
    pub scanned_for: Option<String>,
}

impl FaceUi {
    pub fn new() -> Self {
        Self {
            enabled: false,
            reduce_motion: false,
            state: FaceState::Off,
            camera: false,
            camera_changed: None,
            trouble: None,
            scanned: false,
            scanned_for: None,
        }
    }

    pub fn state(&self) -> FaceState {
        self.state
    }

    pub fn set(&mut self, state: FaceState) {
        self.state = state;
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

    /// Opacity of the IR lamp.
    pub fn lamp_alpha(&self, now: Instant) -> f32 {
        let t = self.progress(self.camera_changed, DUR_FAST, now) as f32;
        if self.camera { t } else { 1.0 - t }
    }

    /// How long the open line stays before the screen fades.
    pub fn hold(&self) -> Duration {
        Duration::from_millis(self.ms(OPEN_MS)) + OPEN_HOLD
    }

    /// The lamp is fading (the scan itself moves on the gate's line).
    pub fn animating(&self, now: Instant) -> bool {
        self.next_wakeup(now).is_some()
    }

    /// End of the lamp's fade, for a last frame at rest after the frame callbacks stop.
    pub fn next_wakeup(&self, now: Instant) -> Option<Instant> {
        self.camera_changed.map(|t| t + Duration::from_millis(self.ms(DUR_FAST))).filter(|t| *t > now)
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
    fn the_lamp_fades_with_the_camera() {
        let t0 = Instant::now();
        let ms = |v| t0 + Duration::from_millis(v);
        let mut f = FaceUi::new();
        assert_eq!(f.lamp_alpha(t0), 0.0);
        assert!(!f.animating(t0));
        f.set_camera(true, t0);
        assert!(f.animating(ms(60)) && !f.animating(ms(120)));
        assert_eq!(f.lamp_alpha(ms(120)), 1.0);
        f.set_camera(false, ms(1000));
        assert_eq!(f.lamp_alpha(ms(1120)), 0.0);
        assert_eq!(f.hold(), Duration::from_millis(680));
        f.reduce_motion = true;
        assert!(!f.animating(ms(1080)), "80 ms fades only");
        assert_eq!(f.hold(), Duration::from_millis(580));
    }
}
