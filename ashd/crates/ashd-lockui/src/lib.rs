//! Lock / greeter UI (boards `Lock*`, `Login*`): a clock, and one line to type the password
//! on. Drawn with ashd-gfx (vello) because ext-session-lock surfaces cannot be GPUI windows.
//! Shared by `ashd-lock` and `ashd-greeter`.
//!
//! Pure state machine + drawing: no Wayland, no PAM, no D-Bus. The binary translates
//! keys/pointer into [`LockInput`] / [`LockPointer`], executes the returned
//! [`LockAction`]s, feeds results back ([`LockUi::auth_result`]) and redraws when
//! [`LockUi::next_wakeup`] passes or while [`Draw::animating`].
//!
//! Phases: `Idle` → (Enter) `Checking` (a band slides along the line, input ignored) →
//! `Unlocked` (the line opens, [`OPEN_HOLD`], then a 300 ms fade, then
//! [`LockUi::unlock_ready`]) or `Failed` (shake, error text, then back to `Idle`). From the
//! 5th failure on, a growing delay shuts the field.
//!
//! The *gate* (the field and its line of words) is a display state on top of the phases: an
//! idle lock shows only the clock and "Press any key to unlock"; [`LockUi::ask`] (any key,
//! click, tap, resume) opens it, Escape closes it again. Whether it is drawn decides nothing:
//! a character typed while it is closed lands in the field all the same and opens it.
//!
//! Face unlock (`ashd-lock`'s `flow.rs` drives it): [`LockUi::face`] opens the gate and says
//! "Looking for you…" under the line while howdy scans; the field stays usable.
//!
//! Two faces over one state: which one draws is a property of the theme
//! ([`ashd_tokens::Design`]). What is written above about the gate and the open line is the
//! boards' face. The classic one (`classic`) always shows its field, so its gate is always
//! open, and it fades at once: nothing is held for a line that opens.
//!
//! Modules: `draw` (palette, the lock screen), `gate`, `foot`, `greeter*` (the login),
//! `motion` (clocks), `layout` (the boards' numbers), `roles` (temporary colours).
//!
//! Owner: lock.

use std::time::{Duration, Instant};

use ashd_gfx::{
    Draw, Text,
    anim::{Shake, SpringShake, Tween},
    vello,
};
use ashd_tokens::{
    Design, ThemeName,
    motion::{DUR_INSTANT, DUR_SLOW, EASE_OUT_QUAD, SPRING_SHAKE},
};
use zeroize::{Zeroize, Zeroizing};

use motion::Motion;

pub mod battery;
mod classic;
mod draw;
mod foot;
mod gate;
mod greeter;
mod greeter_draw;
mod greeter_face;
pub mod layout;
mod media;
mod motion;

pub use media::{Art, Card, Media};

pub use greeter_face::{FaceReason, FaceState};
pub use greeter::{
    Focus, GreeterAction, GreeterInput, GreeterUi, GreetdEvent, MAX_ANSWER_CHARS, MAX_NAME_CHARS, PromptKind,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    /// PAM conversation in progress.
    Checking,
    /// Wrong password: shake, then back to Idle.
    Failed,
    Unlocked,
}

/// Face unlock, said under the field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Face {
    /// No face module ran (or it is not relevant any more): nothing is said.
    #[default]
    Off,
    /// The IR camera is scanning.
    Scanning,
    /// A scan ran and did not match.
    NotRecognized,
    /// The face module gave up at once (no model, lid closed, no camera).
    Unavailable,
}

impl Face {
    pub fn text(self) -> Option<&'static str> {
        match self {
            Face::Off => None,
            Face::Scanning => Some("Looking for you…"),
            Face::NotRecognized => Some("Not recognized. Type your password."),
            Face::Unavailable => Some("Face unlock unavailable. Type your password."),
        }
    }
}

/// What the idle lock says in place of the gate.
pub const AWAIT_INPUT_HINT: &str = "Press any key to unlock";

/// Keyboard input already translated by the xkb state of the binary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockInput {
    Char(char),
    Backspace,
    /// Ctrl+U / Ctrl+W / Ctrl+Backspace: clear the field.
    ClearLine,
    /// Ctrl+A: select everything (the next character replaces it, Backspace clears it).
    SelectAll,
    Submit,
    Escape,
}

/// Pointer input in surface-local logical px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LockPointer {
    Motion { x: f64, y: f64 },
    Press { x: f64, y: f64 },
    Leave,
}

/// Footer buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    Suspend,
    Reboot,
    PowerOff,
}

impl Button {
    pub fn label(self) -> &'static str {
        match self {
            Button::Suspend => "Suspend",
            Button::Reboot => "Reboot",
            Button::PowerOff => "Shut down",
        }
    }
    pub fn confirm_label(self) -> &'static str {
        match self {
            Button::Suspend => "Press again to suspend",
            Button::Reboot => "Press again to reboot",
            Button::PowerOff => "Press again to shut down",
        }
    }
}

/// Something on the screen that reacts to the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spot {
    /// A power button in the foot row.
    Button(Button),
    /// Pause / play in the foot row (lock).
    Media,
    /// The arrow at the end of the field.
    Submit,
    /// The field, the arrow excepted.
    Field,
    /// The line of words under the field.
    Say,
    /// The user name (login).
    Name,
    /// The session's name (login, with several sessions).
    Session,
}

/// logind action requested by a confirmed footer button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    Suspend,
    Reboot,
    PowerOff,
}

/// What the binary must do after an input.
#[derive(Debug, PartialEq, Eq)]
pub enum LockAction {
    None,
    Redraw,
    /// Run PAM with this password (zeroized on drop).
    Authenticate(Zeroizing<String>),
    /// Call logind.
    Power(PowerAction),
    /// Pause or resume what is playing.
    PlayPause,
}

/// Tries before each further failure adds a delay ("4 tries left").
pub const MAX_ATTEMPTS: u32 = 5;
/// Second press of a footer button must come within this.
pub const CONFIRM_WINDOW: Duration = Duration::from_secs(3);
/// The classic field's border stays `err` this long after a failure.
pub const ERROR_BORDER: Duration = Duration::from_millis(1000);
/// Caret: CSS `blink 1s steps(1)` = 500 ms on, 500 ms off.
pub const CARET_HALF_PERIOD: Duration = Duration::from_millis(500);
/// Unlock fade-out (TOKENS.md "slow · lock screen").
pub const FADE_OUT: Duration = Duration::from_millis(DUR_SLOW);
/// The line opens (`LockOpen`) and stands this long before the fade starts.
pub const OPEN_HOLD: Duration = Duration::from_millis(motion::OPEN_MS);

/// Delay before the next attempt is accepted after `failures` wrong passwords.
pub fn failure_delay(failures: u32) -> Duration {
    if failures < MAX_ATTEMPTS {
        return Duration::ZERO;
    }
    let steps = (failures - MAX_ATTEMPTS).min(6);
    Duration::from_secs((5u64 << steps).min(300))
}

/// What can be clicked (logical px) in the last frame drawn at a given surface size.
pub(crate) type Hits = Vec<((u32, u32), Vec<(Spot, [f64; 4])>)>;

/// The wrong-password shake of either face.
#[derive(Clone, Copy, Debug)]
enum Shaking {
    Keys(Shake),
    Spring(SpringShake),
}

impl Shaking {
    fn offset(self, now: Instant) -> f32 {
        match self {
            Self::Keys(s) => s.offset(now),
            Self::Spring(s) => s.offset(now),
        }
    }
    fn end(self) -> Instant {
        match self {
            Self::Keys(s) => s.end(),
            Self::Spring(s) => s.end(),
        }
    }
    fn settled(self, now: Instant) -> bool {
        now >= self.end()
    }
}

/// A successful authentication, on its way out.
#[derive(Clone, Copy, Debug)]
struct Opened {
    at: Instant,
    fade_from: Instant,
}

pub struct LockUi {
    pub theme: ThemeName,
    /// Login name (PAM user).
    pub user: String,
    /// Shown name (full name or login name; classic lock).
    pub display_name: String,
    /// Host name (the login's top row, the classic caps line).
    pub host: String,
    /// Compositor name for the classic caps line (`host · niri`).
    pub compositor: String,
    pub phase: Phase,
    pub caps_lock: bool,
    /// Short name of the active keyboard layout ("EN").
    pub layout: Option<String>,
    /// Error text (wrong password / PAM error).
    pub message: Option<String>,
    /// Informational PAM text (e.g. password expiry warning), shown under the field.
    pub info: Option<String>,
    pub failures: u32,
    /// Show "Suspend" (logind `CanSuspend` = yes/challenge).
    pub can_suspend: bool,
    /// Battery level in percent; `None`: no battery.
    pub battery: Option<u32>,
    /// What is playing; `None`: nothing is.
    pub media: Option<Media>,
    /// Pending notifications ("3 notifications"). `None`: not known, nothing is drawn.
    pub notifications: Option<u32>,
    /// Face unlock state (set by the binary from PAM's messages).
    pub face: Face,
    /// No authentication runs: the next input starts one. The classic lock says so.
    pub awaiting_input: bool,
    /// The gate was asked for (see the module docs).
    asking: bool,
    password: Zeroizing<String>,
    pending_len: usize,
    selected_all: bool,
    shake: Option<Shaking>,
    failed_at: Option<Instant>,
    checking_since: Option<Instant>,
    delay_until: Option<Instant>,
    opened: Option<Opened>,
    /// How long the open line stands ([`OPEN_HOLD`]; none with reduced motion).
    open_hold: Duration,
    /// Length of the fade-out ([`FADE_OUT`]; shorter with reduced motion).
    fade_out: Duration,
    last_input: Instant,
    armed: Option<(Button, Instant)>,
    hover: Option<Spot>,
    hits: Hits,
    clock: Option<chrono::NaiveDateTime>,
    pub(crate) motion: Motion,
}

impl LockUi {
    pub fn new(theme: ThemeName, user: String) -> Self {
        // a broken icon shows here, before anything is locked, not in the first frame
        foot::Icons::get();
        classic::Icons::get();
        Self {
            theme,
            display_name: user.clone(),
            user,
            host: String::new(),
            compositor: String::new(),
            phase: Phase::Idle,
            caps_lock: false,
            layout: None,
            message: None,
            info: None,
            failures: 0,
            can_suspend: false,
            battery: None,
            media: None,
            notifications: None,
            face: Face::Off,
            awaiting_input: false,
            asking: false,
            password: Zeroizing::default(),
            pending_len: 0,
            selected_all: false,
            shake: None,
            failed_at: None,
            checking_since: None,
            delay_until: None,
            opened: None,
            open_hold: OPEN_HOLD,
            fade_out: FADE_OUT,
            last_input: Instant::now(),
            armed: None,
            hover: None,
            hits: Vec::new(),
            clock: None,
            motion: Motion::default(),
        }
    }

    /// Everything in place at once, no loops, an 80 ms fade at the end (`reduceMotion`).
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.motion.reduce = on;
        self.fade_out = if on { Duration::from_millis(DUR_INSTANT) } else { FADE_OUT };
        self.open_hold = if on { Duration::ZERO } else { OPEN_HOLD };
    }

    fn classic(&self) -> bool {
        self.theme.design() == Design::Classic
    }

    // ── the gate ─────────────────────────────────────────────────────────────

    /// Someone wants in: show the field. Returns whether that is news.
    pub fn ask(&mut self) -> bool {
        self.ask_at(Instant::now())
    }

    fn ask_at(&mut self, now: Instant) -> bool {
        if self.asking || self.classic() || self.phase == Phase::Unlocked {
            return false;
        }
        self.asking = true;
        self.last_input = now;
        true
    }

    /// The field is on screen. Also without [`LockUi::ask`] whenever there is something to
    /// say or see in it, so no error and no typed character is ever hidden.
    pub fn gate_open(&self) -> bool {
        self.classic() || self.asking || self.phase != Phase::Idle || self.face != Face::Off || !self.password.is_empty() || self.message.is_some()
    }

    /// Seconds until the next try is accepted.
    pub(crate) fn wait_secs(&self, now: Instant) -> Option<u64> {
        self.delay_until.filter(|t| now < *t).map(|t| (t - now).as_secs_f32().ceil() as u64)
    }

    pub(crate) fn waiting(&self, now: Instant) -> bool {
        self.delay_until.is_some_and(|t| now < t)
    }

    /// Typing does something now.
    pub(crate) fn takes_text(&self, now: Instant) -> bool {
        matches!(self.phase, Phase::Idle | Phase::Failed) && !self.waiting(now)
    }

    /// Characters typed (the field shows dots, never the text).
    pub fn password_len(&self) -> usize {
        self.password.chars().count()
    }

    /// Fixed wall-clock time for screenshots/tests (`None` = live local time).
    pub fn set_clock(&mut self, at: Option<chrono::NaiveDateTime>) {
        self.clock = at;
    }

    pub(crate) fn wall_clock(&self) -> chrono::NaiveDateTime {
        self.clock.unwrap_or_else(|| chrono::Local::now().naive_local())
    }

    fn clear_password(&mut self) {
        self.password.zeroize();
        self.selected_all = false;
    }

    pub fn input(&mut self, input: LockInput) -> LockAction {
        self.input_at(input, Instant::now())
    }

    pub fn input_at(&mut self, input: LockInput, now: Instant) -> LockAction {
        if matches!(self.phase, Phase::Checking | Phase::Unlocked) {
            return LockAction::None;
        }
        self.last_input = now;
        self.armed = None;
        let editing = !matches!(input, LockInput::Submit);
        if editing && self.phase == Phase::Failed {
            self.phase = Phase::Idle;
        }
        if input != LockInput::Escape {
            self.asking = true;
            if self.waiting(now) {
                // Too many tries: the field is shut until the delay is over.
                return LockAction::Redraw;
            }
        }
        match input {
            LockInput::Char(c) => {
                if c.is_control() {
                    return LockAction::None;
                }
                if self.selected_all {
                    self.clear_password();
                }
                self.password.push(c);
                self.message = None;
                self.info = None;
                LockAction::Redraw
            }
            LockInput::Backspace => {
                if self.selected_all {
                    self.clear_password();
                } else {
                    self.password.pop();
                }
                LockAction::Redraw
            }
            LockInput::ClearLine => {
                self.clear_password();
                LockAction::Redraw
            }
            LockInput::Escape => {
                // Back to the idle screen; with a face module the gate stays and the binary
                // asks for another scan.
                self.clear_password();
                self.message = None;
                self.info = None;
                self.asking = false;
                LockAction::Redraw
            }
            LockInput::SelectAll => {
                self.selected_all = !self.password.is_empty();
                LockAction::Redraw
            }
            LockInput::Submit => {
                if self.password.is_empty() {
                    return LockAction::Redraw;
                }
                self.phase = Phase::Checking;
                self.selected_all = false;
                self.pending_len = self.password_len();
                LockAction::Authenticate(std::mem::take(&mut self.password))
            }
        }
    }

    /// Result of the PAM conversation. `message: None` on a plain wrong password (counts
    /// as a failure); `Some(text)` for every other refusal (account expired, PAM error).
    pub fn auth_result(&mut self, ok: bool, message: Option<String>) {
        self.auth_result_at(ok, message, Instant::now());
    }

    pub fn auth_result_at(&mut self, ok: bool, message: Option<String>, now: Instant) {
        if ok {
            if self.phase != Phase::Checking {
                // A face match: what was typed meanwhile is not needed any more.
                self.pending_len = self.password_len();
            }
            self.clear_password();
            self.phase = Phase::Unlocked;
            let hold = if self.classic() { Duration::ZERO } else { self.open_hold };
            self.opened = Some(Opened { at: now, fade_from: now + hold });
            self.message = None;
            self.failed_at = None;
            return;
        }
        self.pending_len = 0;
        self.clear_password();
        self.phase = Phase::Failed;
        self.failed_at = Some(now);
        self.shake = (!self.motion.reduce).then(|| {
            if self.classic() { Shaking::Spring(SpringShake::new(now, SPRING_SHAKE, classic::SHAKE_PX)) } else { Shaking::Keys(Shake::new(now)) }
        });
        match message {
            Some(m) => self.message = Some(m),
            None => {
                self.failures += 1;
                let delay = failure_delay(self.failures);
                self.delay_until = (!delay.is_zero()).then(|| now + delay);
                self.message = Some(self.failure_text());
            }
        }
    }

    fn failure_text(&self) -> String {
        match MAX_ATTEMPTS.saturating_sub(self.failures) {
            0 => "Wrong password.".into(),
            1 => "Wrong password, 1 try left.".into(),
            n => format!("Wrong password, {n} tries left."),
        }
    }

    /// The error line as drawn at `now` (includes the delay countdown).
    pub fn error_text(&self, now: Instant) -> Option<String> {
        match self.wait_secs(now) {
            Some(secs) => Some(format!("Too many tries. Wait {secs} s.")),
            None => self.message.clone(),
        }
    }

    /// Informational text from PAM (`text_info`), shown under the field.
    pub fn set_info(&mut self, info: Option<String>) {
        self.info = info;
    }

    /// The classic hint line: PAM's info text, else how to get in while nothing runs yet.
    pub(crate) fn hint(&self) -> Option<&str> {
        if let Some(info) = &self.info {
            return Some(info);
        }
        (self.awaiting_input && self.phase != Phase::Unlocked).then_some(AWAIT_INPUT_HINT)
    }

    /// Pointer handling of the lock screen; `size` is the logical size of the surface it
    /// happened on.
    pub fn pointer(&mut self, ev: LockPointer, size: (f64, f64)) -> LockAction {
        self.pointer_at(ev, size, Instant::now())
    }

    pub fn pointer_at(&mut self, ev: LockPointer, size: (f64, f64), now: Instant) -> LockAction {
        let foot = self.foot_pointer_at(ev, size, now);
        let LockPointer::Press { x, y } = ev else { return foot };
        if self.phase == Phase::Unlocked {
            return LockAction::None;
        }
        match self.spot_at(size, x, y) {
            Some(Spot::Button(_)) => foot,
            Some(Spot::Media) => LockAction::PlayPause,
            Some(Spot::Submit) => self.input_at(LockInput::Submit, now),
            _ if self.ask_at(now) => LockAction::Redraw,
            _ => foot,
        }
    }

    /// Hover, and the power buttons with their second press: the part both screens share.
    pub(crate) fn foot_pointer_at(&mut self, ev: LockPointer, size: (f64, f64), now: Instant) -> LockAction {
        if self.phase == Phase::Unlocked {
            return LockAction::None;
        }
        match ev {
            LockPointer::Leave => self.set_hover(None, now),
            LockPointer::Motion { x, y } => self.set_hover(self.spot_at(size, x, y), now),
            LockPointer::Press { x, y } => match self.spot_at(size, x, y) {
                Some(Spot::Button(b)) => {
                    if self.armed(now) == Some(b) {
                        self.armed = None;
                        LockAction::Power(match b {
                            Button::Suspend => PowerAction::Suspend,
                            Button::Reboot => PowerAction::Reboot,
                            Button::PowerOff => PowerAction::PowerOff,
                        })
                    } else {
                        self.armed = Some((b, now));
                        LockAction::Redraw
                    }
                }
                _ => {
                    if self.armed.take().is_some() { LockAction::Redraw } else { LockAction::None }
                }
            },
        }
    }

    fn set_hover(&mut self, spot: Option<Spot>, now: Instant) -> LockAction {
        if spot == self.hover {
            return LockAction::None;
        }
        self.hover = spot;
        if self.classic() {
            return LockAction::Redraw; // lit at once, without a fade
        }
        // the words and the field itself do not react
        self.motion.set_hover(spot.filter(|s| !matches!(s, Spot::Field | Spot::Say)), now);
        LockAction::Redraw
    }

    pub(crate) fn hovered(&self) -> Option<Spot> {
        self.hover
    }

    /// What is under a point (logical px of a surface of `size`), as last drawn.
    pub fn spot_at(&self, size: (f64, f64), x: f64, y: f64) -> Option<Spot> {
        let inside = |[rx, ry, rw, rh]: [f64; 4]| x >= rx && x < rx + rw && y >= ry && y < ry + rh;
        self.spots(size).iter().find(|(_, r)| inside(*r)).map(|(s, _)| *s)
    }

    fn spots(&self, size: (f64, f64)) -> &[(Spot, [f64; 4])] {
        let key = size_key(size);
        self.hits.iter().find(|(k, _)| *k == key).map_or(&[], |(_, rects)| rects)
    }

    /// The middle of a spot, as last drawn.
    #[cfg(test)]
    pub(crate) fn middle(&self, size: (f64, f64), spot: Spot) -> Option<(f64, f64)> {
        self.spots(size).iter().find(|(s, _)| *s == spot).map(|(_, [x, y, w, h])| (x + w / 2.0, y + h / 2.0))
    }

    /// The buttons shown in the footer, left to right.
    pub fn buttons(&self) -> Vec<Button> {
        let mut v = Vec::with_capacity(3);
        if self.can_suspend {
            v.push(Button::Suspend);
        }
        v.extend([Button::Reboot, Button::PowerOff]);
        v
    }

    /// The button waiting for its confirming second press.
    pub fn armed(&self, now: Instant) -> Option<Button> {
        self.armed.filter(|(_, at)| now.saturating_duration_since(*at) <= CONFIRM_WINDOW).map(|(b, _)| b)
    }

    /// Advance time-based state (call before drawing / after a wakeup).
    pub fn tick(&mut self, now: Instant) {
        if self.armed.is_some() && self.armed(now).is_none() {
            self.armed = None;
        }
        if self.delay_until.is_some_and(|t| now >= t) {
            self.delay_until = None;
        }
        if self.shake.is_some_and(|s| s.settled(now)) {
            self.shake = None;
        }
        if self.phase != Phase::Checking {
            self.checking_since = None;
        } else {
            self.checking_since.get_or_insert(now);
        }
        if self.phase == Phase::Failed && self.shake.is_none() {
            self.asking = true; // the words stay, and so does the field
            self.phase = Phase::Idle;
        }
    }

    pub(crate) fn shake_offset(&self, now: Instant) -> f64 {
        self.shake.map_or(0.0, |s| f64::from(s.offset(now)))
    }

    pub(crate) fn error_border(&self, now: Instant) -> bool {
        self.failed_at.is_some_and(|t| now.saturating_duration_since(t) < ERROR_BORDER)
    }

    /// Since when the classic spinner turns.
    pub(crate) fn checking_since(&self) -> Option<Instant> {
        self.checking_since
    }

    pub(crate) fn caret_visible(&self, now: Instant) -> bool {
        let half = now.saturating_duration_since(self.last_input).as_millis() / CARET_HALF_PERIOD.as_millis();
        half.is_multiple_of(2)
    }

    /// Dots to draw: the typed length, or once it was submitted the length it had.
    pub(crate) fn shown_len(&self) -> usize {
        if matches!(self.phase, Phase::Checking | Phase::Unlocked) { self.pending_len } else { self.password_len() }
    }

    pub(crate) fn selected_all(&self) -> bool {
        self.selected_all
    }

    /// Keep the open line for `hold` before the fade (never shorter than usual).
    pub(crate) fn hold_open(&mut self, hold: Duration) {
        if !self.classic()
            && let Some(o) = &mut self.opened
        {
            o.fade_from = o.fade_from.max(o.at + hold);
        }
    }

    pub(crate) fn opened_at(&self) -> Option<Instant> {
        self.opened.map(|o| o.at)
    }

    /// Content opacity (1 → 0 during the unlock fade).
    pub fn content_alpha(&self, now: Instant) -> f32 {
        match self.opened {
            Some(o) => 1.0 - Tween::new(o.fade_from, self.fade_out.as_millis() as u64, EASE_OUT_QUAD).value(now),
            None => 1.0,
        }
    }

    /// The fade-out finished: unlock the session and exit.
    pub fn unlock_ready(&self, now: Instant) -> bool {
        self.phase == Phase::Unlocked && self.opened.is_some_and(|o| now >= o.fade_from + self.fade_out)
    }

    /// Animations at `now` (frame-callback driven redraws).
    pub fn animating_at(&self, now: Instant) -> bool {
        (self.phase == Phase::Checking && !self.motion.reduce)
            || self.motion.animating(now)
            || self.shake.is_some_and(|s| !s.settled(now))
            || (self.phase == Phase::Unlocked && !self.unlock_ready(now))
    }

    /// Next instant a static frame changes (caret blink, clock minute, countdown, timeouts).
    /// The binary sleeps until then, calls [`LockUi::tick`] and redraws.
    pub fn next_wakeup(&self, now: Instant) -> Option<Instant> {
        let mut next: Vec<Instant> = Vec::new();
        if self.gate_open() && self.takes_text(now) {
            let since = now.saturating_duration_since(self.last_input);
            let half = CARET_HALF_PERIOD.as_millis();
            let n = since.as_millis() / half + 1;
            next.push(self.last_input + Duration::from_millis((n * half) as u64));
        }
        if self.clock.is_none() {
            use chrono::Timelike;
            let t = chrono::Local::now();
            let into_minute = Duration::from_secs(u64::from(t.second())) + Duration::from_nanos(u64::from(t.nanosecond() % 1_000_000_000));
            next.push(now + Duration::from_secs(60).saturating_sub(into_minute) + Duration::from_millis(5));
        }
        if let Some((_, at)) = self.armed {
            next.push(at + CONFIRM_WINDOW + Duration::from_millis(1));
        }
        if let Some(until) = self.delay_until {
            // countdown: once per second, and at the end
            let left = until.saturating_duration_since(now);
            let frac = Duration::from_nanos((left.as_nanos() % 1_000_000_000) as u64);
            next.push(now + if frac.is_zero() { Duration::from_secs(1) } else { frac });
            next.push(until);
        }
        if let Some(o) = self.opened {
            next.extend([o.fade_from, o.fade_from + self.fade_out]);
        }
        next.extend(self.shake.map(|s| s.end()));
        if self.classic() {
            next.extend(self.failed_at.map(|t| t + ERROR_BORDER));
        }
        next.extend(self.motion.next_wakeup(now));
        next.into_iter().filter(|t| *t > now).min()
    }
}

pub(crate) fn size_key(size: (f64, f64)) -> (u32, u32) {
    (size.0.round() as u32, size.1.round() as u32)
}

impl Draw for LockUi {
    fn draw(&mut self, scene: &mut vello::Scene, text: &mut Text, size: (f64, f64), scale: f64, now: Instant) {
        self.tick(now);
        match self.theme.design() {
            Design::Classic => classic::draw(self, scene, text, size, scale, now),
            Design::Lumen => draw::draw(self, scene, text, size, scale, now),
        }
    }

    fn animating(&self) -> bool {
        self.animating_at(Instant::now())
    }
}

impl LockUi {
    /// Remember what the frame drawn at `size` put where; `k`: board px → logical px.
    pub(crate) fn set_hits(&mut self, size: (f64, f64), k: f64, rects: Vec<(Spot, [f64; 4])>) {
        let key = size_key(size);
        let rects = rects.into_iter().map(|(s, r)| (s, r.map(|v| v * k))).collect();
        self.hits.retain(|(k, _)| *k != key);
        self.hits.push((key, rects));
        // keep a handful (outputs); drop the oldest sizes
        if self.hits.len() > 8 {
            self.hits.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(ui: &mut LockUi, s: &str) {
        for c in s.chars() {
            ui.input(LockInput::Char(c));
        }
    }

    #[test]
    fn submit_hands_over_and_clears_the_password() {
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        typed(&mut ui, "hunter2");
        assert_eq!(ui.password_len(), 7);
        let LockAction::Authenticate(pw) = ui.input(LockInput::Submit) else { panic!() };
        assert_eq!(pw.as_str(), "hunter2");
        assert_eq!(ui.password_len(), 0);
        assert_eq!(ui.phase, Phase::Checking);
        assert_eq!(ui.input(LockInput::Submit), LockAction::None, "no double submit while checking");
        assert_eq!(ui.input(LockInput::Char('x')), LockAction::None, "input ignored while checking");
        assert_eq!(ui.password_len(), 0);
    }

    #[test]
    fn editing_keys() {
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        typed(&mut ui, "abc");
        ui.input(LockInput::Backspace);
        assert_eq!(ui.password_len(), 2);
        ui.input(LockInput::ClearLine);
        assert_eq!(ui.password_len(), 0);
        typed(&mut ui, "abc");
        ui.input(LockInput::Escape);
        assert_eq!(ui.password_len(), 0);
        typed(&mut ui, "abc");
        ui.input(LockInput::SelectAll);
        ui.input(LockInput::Char('z'));
        assert_eq!(ui.password_len(), 1, "typing replaces a select-all");
        ui.input(LockInput::SelectAll);
        ui.input(LockInput::Backspace);
        assert_eq!(ui.password_len(), 0);
        assert_eq!(ui.input(LockInput::Char('\u{7f}')), LockAction::None);
        assert_eq!(ui.input(LockInput::Submit), LockAction::Redraw, "empty submit does nothing");
        assert_eq!(ui.phase, Phase::Idle);
    }

    #[test]
    fn wrong_password_shakes_and_counts() {
        let t0 = Instant::now();
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        typed(&mut ui, "nope");
        let _ = ui.input_at(LockInput::Submit, t0);
        ui.auth_result_at(false, None, t0);
        assert_eq!(ui.phase, Phase::Failed);
        assert_eq!(ui.error_text(t0).as_deref(), Some("Wrong password, 4 tries left."));
        assert!(ui.animating_at(t0 + Duration::from_millis(50)));
        ui.tick(t0 + Duration::from_millis(260));
        assert_eq!(ui.phase, Phase::Idle, "back to idle after the shake");
        assert!(ui.gate_open());
        assert!(!ui.animating_at(t0 + Duration::from_millis(260)));
        assert!(ui.message.is_some(), "error text stays until typing");
        ui.input(LockInput::Char('a'));
        assert!(ui.message.is_none());
    }

    #[test]
    fn growing_delay_after_five_failures() {
        assert_eq!(failure_delay(4), Duration::ZERO);
        assert_eq!(failure_delay(5), Duration::from_secs(5));
        assert_eq!(failure_delay(6), Duration::from_secs(10));
        assert_eq!(failure_delay(50), Duration::from_secs(300));
        let mut now = Instant::now();
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        for _ in 0..5 {
            typed(&mut ui, "x");
            assert!(matches!(ui.input_at(LockInput::Submit, now), LockAction::Authenticate(_)));
            ui.auth_result_at(false, None, now);
            now += Duration::from_secs(2);
            ui.tick(now);
        }
        // 5th failure happened 2 s ago → 3 s left
        assert_eq!(ui.input_at(LockInput::Char('y'), now), LockAction::Redraw);
        assert_eq!(ui.password_len(), 0, "LockWait: the field is shut");
        assert_eq!(ui.input_at(LockInput::Submit, now), LockAction::Redraw, "blocked during delay");
        assert_eq!(ui.error_text(now).as_deref(), Some("Too many tries. Wait 3 s."));
        assert_eq!(ui.wait_secs(now), Some(3));
        ui.input_at(LockInput::Escape, now);
        assert!(!ui.gate_open());
        ui.input_at(LockInput::Char('y'), now);
        assert!(ui.gate_open() && ui.waiting(now), "Escape does not shorten the wait");
        now += Duration::from_secs(4);
        ui.tick(now);
        assert_eq!(ui.wait_secs(now), None);
        let _ = ui.input_at(LockInput::Char('y'), now);
        assert!(matches!(ui.input_at(LockInput::Submit, now), LockAction::Authenticate(_)));
    }

    #[test]
    fn pam_errors_do_not_count_as_attempts() {
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        typed(&mut ui, "x");
        let _ = ui.input(LockInput::Submit);
        ui.auth_result(false, Some("Account expired".into()));
        assert_eq!(ui.failures, 0);
        assert_eq!(ui.message.as_deref(), Some("Account expired"));
    }

    #[test]
    fn unlock_fades_then_is_ready() {
        let t0 = Instant::now();
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        typed(&mut ui, "x");
        let _ = ui.input_at(LockInput::Submit, t0);
        ui.auth_result_at(true, None, t0);
        assert_eq!(ui.phase, Phase::Unlocked);
        assert!(!ui.unlock_ready(t0 + Duration::from_millis(100)));
        assert!(ui.animating_at(t0 + Duration::from_millis(100)));
        assert_eq!(ui.shown_len(), 1, "LockOpen: the dots stay");
        assert_eq!(ui.content_alpha(t0 + OPEN_HOLD), 1.0, "the open line first");
        assert!(ui.content_alpha(t0 + OPEN_HOLD + Duration::from_millis(150)) < 1.0);
        assert!(!ui.unlock_ready(t0 + FADE_OUT));
        assert_eq!(ui.next_wakeup(t0 + OPEN_HOLD), Some(t0 + OPEN_HOLD + FADE_OUT), "also when nothing can be drawn");
        assert!(ui.unlock_ready(t0 + OPEN_HOLD + FADE_OUT));
        assert_eq!(ui.input(LockInput::Char('a')), LockAction::None);
    }

    #[test]
    fn wakeups_follow_the_caret() {
        let t0 = Instant::now();
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        ui.set_clock(Some(chrono::NaiveDate::from_ymd_opt(2026, 11, 13).unwrap().and_hms_opt(14, 51, 0).unwrap()));
        let _ = ui.input_at(LockInput::Char('a'), t0);
        assert_eq!(ui.next_wakeup(t0), Some(t0 + CARET_HALF_PERIOD));
        assert!(ui.caret_visible(t0 + Duration::from_millis(100)));
        assert!(!ui.caret_visible(t0 + Duration::from_millis(600)));
    }

    fn at_1451(ui: &mut LockUi) {
        ui.set_clock(Some(chrono::NaiveDate::from_ymd_opt(2026, 11, 13).unwrap().and_hms_opt(14, 51, 0).unwrap()));
    }

    fn drawn(ui: &mut LockUi, now: Instant) {
        ui.draw(&mut vello::Scene::new(), &mut Text::new(), (1920.0, 1080.0), 1.0, now);
    }

    #[test]
    fn an_idle_lock_has_no_field_and_draws_nothing_by_itself() {
        let t0 = Instant::now();
        let size = (1920.0, 1080.0);
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        at_1451(&mut ui);
        drawn(&mut ui, t0);
        assert!(!ui.gate_open());
        assert_eq!(AWAIT_INPUT_HINT, "Press any key to unlock");
        assert_eq!(ui.spot_at(size, 960.0, 648.0), None);
        assert!(!ui.animating_at(t0));
        assert_eq!(ui.next_wakeup(t0), None, "no caret, only the clock's minutes");
        // the pointer passing by is no wish to get in
        assert_eq!(ui.pointer_at(LockPointer::Motion { x: 960.0, y: 648.0 }, size, t0), LockAction::None);
        assert!(!ui.gate_open());
    }

    #[test]
    fn a_click_or_any_key_opens_the_gate_and_escape_closes_it() {
        let t0 = Instant::now();
        let size = (1920.0, 1080.0);
        let press = LockPointer::Press { x: 960.0, y: 300.0 };
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        drawn(&mut ui, t0);
        assert_eq!(ui.pointer_at(press, size, t0), LockAction::Redraw);
        assert!(ui.gate_open());
        assert_eq!(ui.password_len(), 0);
        drawn(&mut ui, t0);
        assert!(ui.animating_at(t0 + Duration::from_millis(100)) && !ui.animating_at(t0 + Duration::from_millis(180)));
        assert_eq!(ui.pointer_at(press, size, t0), LockAction::None, "open already");
        assert_eq!(ui.input_at(LockInput::Escape, t0), LockAction::Redraw);
        assert!(!ui.gate_open());

        // the first character opens it and is typed
        typed(&mut ui, "ab");
        assert!(ui.gate_open());
        assert_eq!(ui.password_len(), 2);
        ui.input(LockInput::Escape);
        assert!(!ui.gate_open());
        assert_eq!(ui.password_len(), 0, "nothing stays behind the closed gate");

        // a key without a character (Shift): the binary asks
        assert!(ui.ask());
        assert!(ui.gate_open() && !ui.ask());
        // a power button does not
        ui.input(LockInput::Escape);
        drawn(&mut ui, t0);
        let (x, y) = ui.middle(size, Spot::Button(Button::Reboot)).unwrap();
        ui.pointer_at(LockPointer::Press { x, y }, size, t0);
        assert!(!ui.gate_open());
        assert_eq!(ui.armed(t0), Some(Button::Reboot));
    }

    #[test]
    fn the_gate_is_never_closed_over_something_to_say() {
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        ui.message = Some("Authentication unavailable".into());
        assert!(ui.gate_open());
        ui.input(LockInput::Escape);
        assert!(!ui.gate_open());
        for face in [Face::Scanning, Face::NotRecognized, Face::Unavailable] {
            ui.face = face;
            ui.input(LockInput::Escape);
            assert!(ui.gate_open(), "{face:?}: Escape asks for another scan");
        }
    }

    #[test]
    fn a_face_match_opens_without_showing_or_keeping_what_was_typed() {
        let t0 = Instant::now();
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        ui.face = Face::Scanning;
        typed(&mut ui, "hun");
        ui.auth_result_at(true, None, t0);
        assert_eq!((ui.password_len(), ui.shown_len()), (0, 3));
        assert_eq!(ui.input_at(LockInput::Submit, t0), LockAction::None);
    }

    #[test]
    fn only_a_scan_moves() {
        assert_eq!(Face::default(), Face::Off);
        assert_eq!(Face::Off.text(), None, "desktop: nothing extra");
        let t0 = Instant::now();
        let later = t0 + Duration::from_secs(3);
        for face in [Face::Off, Face::Scanning, Face::NotRecognized, Face::Unavailable] {
            let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
            ui.face = face;
            drawn(&mut ui, t0);
            assert_eq!(ui.animating_at(later), face == Face::Scanning, "{face:?}");
            ui.set_reduce_motion(true);
            assert!(!ui.animating_at(later), "{face:?}");
        }
    }

    #[test]
    fn reduced_motion_unlocks_after_a_short_fade_and_does_not_shake() {
        let t0 = Instant::now();
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        ui.set_reduce_motion(true);
        typed(&mut ui, "x");
        let _ = ui.input_at(LockInput::Submit, t0);
        assert!(!ui.animating_at(t0));
        ui.auth_result_at(false, None, t0);
        assert_eq!(ui.shake_offset(t0 + Duration::from_millis(65)), 0.0);
        assert!(!ui.unlock_ready(t0 + Duration::from_secs(9)));
        ui.auth_result_at(true, None, t0);
        assert!(!ui.unlock_ready(t0 + Duration::from_millis(79)));
        assert!(ui.unlock_ready(t0 + Duration::from_millis(80)));
    }

    #[test]
    fn the_arrow_and_the_player() {
        let t0 = Instant::now();
        let size = (1920.0, 1080.0);
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        ui.media = Some(Media { title: "Night ferry".into(), artist: "Halden".into(), playing: true, card: None });
        ui.ask();
        drawn(&mut ui, t0);
        // LockAsk: 40×40 at 1162,628, only with something typed
        assert_eq!(ui.spot_at(size, 1182.0, 648.0), Some(Spot::Field));
        ui.input_at(LockInput::Char('x'), t0);
        drawn(&mut ui, t0);
        assert_eq!(ui.middle(size, Spot::Submit), Some((1182.0, 647.5)));
        let p = LockPointer::Press { x: 1182.0, y: 648.0 };
        assert!(matches!(ui.pointer_at(p, size, t0), LockAction::Authenticate(pw) if pw.as_str() == "x"));
        assert_eq!(ui.pointer_at(p, size, t0), LockAction::None, "being checked");
        // the pause button stands at 40, the row 32 from the bottom
        let p = LockPointer::Press { x: 48.0, y: 1037.0 };
        assert_eq!(ui.pointer_at(p, size, t0), LockAction::PlayPause);
        ui.media = None;
        drawn(&mut ui, t0);
        assert_eq!(ui.middle(size, Spot::Media), None);
    }

    #[test]
    fn five_tries_count_down() {
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        let texts: Vec<String> = (1..=6)
            .map(|n| {
                ui.failures = n;
                ui.failure_text()
            })
            .collect();
        assert_eq!(texts[0], "Wrong password, 4 tries left.");
        assert_eq!(texts[3], "Wrong password, 1 try left.");
        assert_eq!(texts[4..], ["Wrong password.", "Wrong password."]);
    }

    #[test]
    fn buttons_need_a_second_press_within_three_seconds() {
        let t0 = Instant::now();
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        let size = (1920.0, 1080.0);
        let mut scene = vello::Scene::new();
        let mut text = Text::new();
        ui.draw(&mut scene, &mut text, size, 1.0, t0);
        assert_eq!(ui.middle(size, Spot::Button(Button::Suspend)), None, "not unless logind can");
        let (cx, cy) = ui.middle(size, Spot::Button(Button::Reboot)).unwrap();
        assert_eq!(cy, 1037.5, "Lock: a 21 px row 32 px from the bottom");
        assert_eq!(ui.pointer_at(LockPointer::Press { x: cx, y: cy }, size, t0), LockAction::Redraw);
        assert_eq!(ui.armed(t0), Some(Button::Reboot));
        // too late: re-arms instead of firing
        let late = t0 + Duration::from_secs(4);
        assert_eq!(ui.pointer_at(LockPointer::Press { x: cx, y: cy }, size, late), LockAction::Redraw);
        let soon = late + Duration::from_secs(1);
        assert_eq!(
            ui.pointer_at(LockPointer::Press { x: cx, y: cy }, size, soon),
            LockAction::Power(PowerAction::Reboot)
        );
        // pressing elsewhere disarms
        let _ = ui.pointer_at(LockPointer::Press { x: cx, y: cy }, size, soon);
        assert_eq!(ui.pointer_at(LockPointer::Press { x: 5.0, y: 5.0 }, size, soon), LockAction::Redraw);
        assert_eq!(ui.armed(soon), None);
    }

    // ── the classic face ─────────────────────────────────────────────────────

    const FULL: (f64, f64) = (1920.0, 1080.0);

    #[test]
    fn classic_always_shows_its_field() {
        let t0 = Instant::now();
        let mut ui = LockUi::new(ThemeName::Ash, "me".into());
        at_1451(&mut ui);
        drawn(&mut ui, t0);
        assert!(ui.gate_open());
        assert!(!ui.ask(), "nothing to open");
        assert!(ui.next_wakeup(t0).is_some(), "the caret blinks from the start");
        assert_eq!(ui.pointer_at(LockPointer::Press { x: 960.0, y: 300.0 }, FULL, t0), LockAction::None);
        ui.input_at(LockInput::Char('x'), t0);
        ui.input_at(LockInput::Escape, t0);
        assert_eq!((ui.password_len(), ui.gate_open()), (0, true));
        // the way in is said under it
        assert_eq!(ui.hint(), None);
        ui.awaiting_input = true;
        assert_eq!(ui.hint(), Some(AWAIT_INPUT_HINT));
        ui.set_info(Some("Password expires in 3 days".into()));
        assert_eq!(ui.hint(), Some("Password expires in 3 days"), "PAM's own text wins");
        assert!(!ui.animating_at(t0));
    }

    #[test]
    fn classic_fades_at_once_after_the_right_password() {
        let t0 = Instant::now();
        let mut ui = LockUi::new(ThemeName::Ash, "me".into());
        typed(&mut ui, "x");
        let _ = ui.input_at(LockInput::Submit, t0);
        assert!(!ui.unlock_ready(t0 + Duration::from_secs(9)), "nothing opens before the answer");
        ui.auth_result_at(true, None, t0);
        assert!(!ui.unlock_ready(t0 + Duration::from_millis(299)));
        assert!(ui.content_alpha(t0 + Duration::from_millis(150)) < 1.0);
        assert!(ui.unlock_ready(t0 + FADE_OUT));
    }

    #[test]
    fn classic_shakes_on_a_spring_under_a_red_border() {
        let t0 = Instant::now();
        let ms = |v| t0 + Duration::from_millis(v);
        let mut ui = LockUi::new(ThemeName::Ash, "me".into());
        typed(&mut ui, "nope");
        let _ = ui.input_at(LockInput::Submit, t0);
        ui.auth_result_at(false, None, t0);
        let far = (0..200).map(|v| ui.shake_offset(ms(v))).fold(0.0, f64::min);
        assert!((far + 10.0).abs() < 0.2, "{far}");
        assert!(ui.error_border(ms(900)) && !ui.error_border(ms(1000)));
        ui.tick(ms(700));
        assert_eq!(ui.phase, Phase::Idle);
        at_1451(&mut ui);
        ui.input_at(LockInput::Backspace, ms(990));
        assert_eq!(ui.next_wakeup(ms(990)), Some(ms(1000)), "the border goes back");
    }

    #[test]
    fn classic_has_power_buttons_and_nothing_else_to_press() {
        let t0 = Instant::now();
        let mut ui = LockUi::new(ThemeName::Ash, "me".into());
        ui.can_suspend = true;
        ui.face = Face::NotRecognized;
        ui.media = Some(Media { title: "Flex".into(), playing: true, card: Some(Card::default()), ..Media::default() });
        typed(&mut ui, "x");
        drawn(&mut ui, t0);
        let (x, y) = ui.middle(FULL, Spot::Button(Button::Reboot)).unwrap();
        assert!(y > 1080.0 - 48.0 - 30.0 && y < 1080.0 - 48.0, "footer row 48 px from the bottom");
        assert_eq!(ui.spots(FULL).len(), 3);
        // lit under the pointer without a fade
        assert_eq!(ui.pointer_at(LockPointer::Motion { x, y }, FULL, t0), LockAction::Redraw);
        assert!(!ui.animating_at(t0));
        let press = LockPointer::Press { x, y };
        assert_eq!(ui.pointer_at(press, FULL, t0), LockAction::Redraw);
        assert_eq!(ui.pointer_at(press, FULL, t0), LockAction::Power(PowerAction::Reboot));
    }
}
