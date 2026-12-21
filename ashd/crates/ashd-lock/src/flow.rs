//! When PAM transactions start, what answers their password prompt, and what the UI
//! shows meanwhile (face unlock first, password as the fallback). Pure: no PAM, no
//! Wayland; `app.rs` executes the returned [`Cmd`]s on the worker (`pam.rs`) and feeds
//! the worker's events back.
//!
//! - The lock appearing starts nothing ([`Flow::begin`]): a lock from the idle timer or
//!   `ashd lock` usually finds the user still in front of the screen, and a face check
//!   right then would unlock it again a second later. The lock waits
//!   ([`Flow::awaiting_input`], "Press any key to unlock") until someone shows they want
//!   in: a key, a click or a tap ([`Flow::input`]; pointer motion, scrolling and the
//!   footer buttons do not count), which starts a transaction, so password-less modules
//!   (pam_howdy) run at once and the key still types into the field.
//! - Resume from sleep and the lid opening ([`Flow::wake`]) start one on their own: opening
//!   the lid and looking at the screen is enough.
//! - The face UI ("Looking for you…") appears only after the stack printed howdy's
//!   notice ([`is_face_notice`]); a stack without howdy looks exactly as before.
//! - The first hidden prompt waits for the password field. A password submitted before
//!   the prompt is held and answers it when it comes; an empty field is never sent.
//! - A face scan is never repeated on its own: after a miss the transaction waits at the
//!   password prompt with the camera off. A click on the background, Escape on the empty
//!   field, a wake or a lid opening ask for one more scan.
//! - A transaction that ends without asking for a password and without success (broken
//!   stack) is restarted at most [`MAX_QUICK_ENDS`] times with a growing delay, then not
//!   again until user input: never a busy loop. One that ran a face scan is not
//!   restarted at all (howdy alone + pam_deny would switch the camera on again).

use std::time::{Duration, Instant};

use ashd_lockui::{Face, LockUi, Phase};
use zeroize::Zeroizing;

use crate::pam::{AuthEvent, AuthOutcome, TxnId};

/// A face attempt that failed faster than this did not scan (no model enrolled, lid
/// closed, no camera).
pub const MIN_SCAN: Duration = Duration::from_millis(1000);
/// Restarts after transactions that ended without a prompt, before waiting for input.
pub const MAX_QUICK_ENDS: u32 = 2;

/// Delay before restart number `n` (1-based) after a transaction ended without a prompt.
pub fn retry_delay(n: u32) -> Duration {
    Duration::from_secs(1u64 << n.saturating_sub(1).min(5))
}

/// howdy's `PAM_TEXT_INFO` before it scans ("Attempting face detection" in 2.x,
/// "Attempting facial authentication" in 3.x).
pub fn is_face_notice(text: &str) -> bool {
    let t = text.to_lowercase();
    t.contains("attempting") && (t.contains("face") || t.contains("facial"))
}

/// What the worker must do.
#[derive(PartialEq, Eq)]
pub enum Cmd {
    Start(TxnId),
    Answer(TxnId, Zeroizing<String>),
    Cancel(TxnId),
}

impl std::fmt::Debug for Cmd {
    // Never print the password.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Cmd::Start(id) => write!(f, "Start({id})"),
            Cmd::Answer(id, _) => write!(f, "Answer({id}, <password>)"),
            Cmd::Cancel(id) => write!(f, "Cancel({id})"),
        }
    }
}

/// User input on the lock screen, as far as authentication cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// A key press (any key, modifiers included) or a pointer button other than the left
    /// one: starts a transaction when none runs.
    Press,
    /// A left click or a tap off the footer buttons, or Escape: as [`Input::Press`], and
    /// at an idle password prompt after a face scan, one more scan.
    Rescan,
    /// Pointer motion, enter, scrolling, a press on a footer button: nothing. A nudged
    /// touchpad or the cursor under the new lock surface is no wish to get in.
    Passive,
}

#[derive(Debug, Default)]
struct Txn {
    id: TxnId,
    /// howdy's notice arrived (face scan running or done) at this time.
    face_since: Option<Instant>,
    /// The worker is blocked in the password prompt.
    prompt: bool,
    answered: bool,
    /// We cancelled the prompt; a new transaction follows when it ends.
    cancelled: bool,
}

#[derive(Debug, Default)]
pub struct Flow {
    last_id: TxnId,
    txn: Option<Txn>,
    /// Submitted before the prompt came.
    held: Option<Zeroizing<String>>,
    quick_ends: u32,
    retry_at: Option<Instant>,
}

impl Flow {
    pub fn new() -> Self {
        Self::default()
    }

    fn start(&mut self) -> Vec<Cmd> {
        self.last_id += 1;
        self.txn = Some(Txn { id: self.last_id, ..Txn::default() });
        self.retry_at = None;
        vec![Cmd::Start(self.last_id)]
    }

    /// Transaction currently running.
    #[cfg(test)]
    pub fn running(&self) -> Option<TxnId> {
        self.txn.as_ref().map(|t| t.id)
    }

    /// The worker waits for a password.
    #[cfg(test)]
    pub fn prompt_pending(&self) -> bool {
        self.txn.as_ref().is_some_and(|t| t.prompt && !t.answered && !t.cancelled)
    }

    #[cfg(test)]
    pub fn holding(&self) -> bool {
        self.held.is_some()
    }

    /// Nothing runs and nothing is scheduled: the next input (or a wake) starts PAM. The
    /// UI says "Press any key to unlock" meanwhile.
    pub fn awaiting_input(&self) -> bool {
        self.txn.is_none() && self.retry_at.is_none()
    }

    /// The lock appeared. Starts nothing: see the module docs (the lock waits for input,
    /// or for a resume when it was taken before sleep).
    pub fn begin(&mut self) -> Vec<Cmd> {
        Vec::new()
    }

    /// Resume from sleep or lid opened: scan the face unless a transaction is busy or the
    /// user is typing.
    pub fn wake(&mut self, ui: &LockUi) -> Vec<Cmd> {
        self.quick_ends = 0;
        match &mut self.txn {
            None => self.start(),
            Some(t) => {
                if t.prompt && !t.answered && !t.cancelled && self.held.is_none() && idle_field(ui) {
                    t.cancelled = true;
                    vec![Cmd::Cancel(t.id)]
                } else {
                    Vec::new()
                }
            }
        }
    }

    /// User input; call it before the UI handles the same input.
    pub fn input(&mut self, ui: &LockUi, input: Input) -> Vec<Cmd> {
        if input == Input::Passive {
            return Vec::new();
        }
        self.quick_ends = 0;
        match &mut self.txn {
            None => self.start(),
            Some(t) => {
                if input == Input::Rescan
                    && t.face_since.is_some()
                    && t.prompt
                    && !t.answered
                    && !t.cancelled
                    && self.held.is_none()
                    && idle_field(ui)
                {
                    t.cancelled = true;
                    vec![Cmd::Cancel(t.id)]
                } else {
                    Vec::new()
                }
            }
        }
    }

    /// The UI submitted the password field (never empty: `LockUi` refuses that).
    pub fn submit(&mut self, password: Zeroizing<String>) -> Vec<Cmd> {
        match &mut self.txn {
            Some(t) if t.prompt && !t.answered && !t.cancelled => {
                t.answered = true;
                vec![Cmd::Answer(t.id, password)]
            }
            Some(_) => {
                self.held = Some(password);
                Vec::new()
            }
            None => {
                self.held = Some(password);
                self.quick_ends = 0;
                self.start()
            }
        }
    }

    /// An event from the worker.
    pub fn event(&mut self, ev: AuthEvent, ui: &mut LockUi, now: Instant) -> Vec<Cmd> {
        match ev {
            AuthEvent::Info { id, text } => {
                let Some(t) = self.txn.as_mut().filter(|t| t.id == id) else { return Vec::new() };
                if is_face_notice(&text) && !t.prompt {
                    t.face_since = Some(now);
                    ui.face = Face::Scanning;
                } else {
                    ui.set_info(Some(text));
                }
                Vec::new()
            }
            AuthEvent::Prompt { id } => {
                let Some(t) = self.txn.as_mut().filter(|t| t.id == id) else { return Vec::new() };
                t.prompt = true;
                if let Some(since) = t.face_since {
                    let scanned = now.saturating_duration_since(since) >= MIN_SCAN;
                    ui.face = if scanned { Face::NotRecognized } else { Face::Unavailable };
                }
                // No automatic rescan: the prompt waits (camera off) for the password, or
                // for a click / Escape / wake that asks for another scan.
                match self.held.take() {
                    Some(pw) => {
                        t.answered = true;
                        vec![Cmd::Answer(id, pw)]
                    }
                    None => Vec::new(),
                }
            }
            AuthEvent::Done { id, outcome } => {
                if self.txn.as_ref().is_none_or(|t| t.id != id) {
                    return Vec::new();
                }
                let Some(t) = self.txn.take() else { return Vec::new() };
                if outcome == AuthOutcome::Ok {
                    self.held = None;
                    ui.face = Face::Off;
                    ui.auth_result_at(true, None, now);
                    return Vec::new();
                }
                if t.cancelled {
                    return self.start();
                }
                if t.answered {
                    // The password was checked: the usual error path, then a fresh
                    // transaction for the next attempt (PAM's fail delay has passed).
                    self.quick_ends = 0;
                    let message = match outcome {
                        AuthOutcome::Error(m) => Some(m),
                        _ => None,
                    };
                    ui.auth_result_at(false, message, now);
                    return self.start();
                }
                // Ended without asking for a password.
                if t.face_since.is_some() {
                    ui.face = Face::Unavailable;
                    if self.held.is_none() {
                        // A face-only stack that missed: restarting would scan again with
                        // nobody asking for it. The next input starts a new attempt.
                        self.retry_at = None;
                        return Vec::new();
                    }
                }
                self.quick_ends += 1;
                if self.quick_ends <= MAX_QUICK_ENDS {
                    self.retry_at = Some(now + retry_delay(self.quick_ends));
                    return Vec::new();
                }
                // Give up until the user does something.
                self.retry_at = None;
                let message = match outcome {
                    AuthOutcome::Error(m) => m,
                    _ => "Authentication unavailable".into(),
                };
                tracing::warn!("PAM ended {} times without asking for a password: {message}", self.quick_ends);
                if self.held.take().is_some() {
                    ui.auth_result_at(false, Some(message), now);
                } else {
                    ui.message = Some(message);
                }
                Vec::new()
            }
        }
    }

    /// Restart a transaction whose backoff ran out.
    pub fn tick(&mut self, now: Instant) -> Vec<Cmd> {
        if self.txn.is_none() && self.retry_at.is_some_and(|t| now >= t) { self.start() } else { Vec::new() }
    }

    /// When [`Flow::tick`] wants to run.
    pub fn next_wakeup(&self) -> Option<Instant> {
        self.retry_at
    }
}

/// Nothing typed and nothing being checked.
fn idle_field(ui: &LockUi) -> bool {
    ui.password_len() == 0 && matches!(ui.phase, Phase::Idle | Phase::Failed)
}

#[cfg(test)]
mod tests {
    use ashd_lockui::LockInput;
    use ashd_tokens::ThemeName;

    use super::*;

    const NOTICE: &str = "Attempting face detection";

    /// The UI side of `app.rs`: LockUi + Flow, with the worker played by the test.
    struct Rig {
        ui: LockUi,
        flow: Flow,
        now: Instant,
        sent: Vec<Cmd>,
    }

    impl Rig {
        /// The lock was just established (idle timer, `ashd lock`, logind `Lock`).
        fn new() -> Self {
            let mut r = Self { ui: LockUi::new(ThemeName::Ash, "me".into()), flow: Flow::new(), now: Instant::now(), sent: vec![] };
            let c = r.flow.begin();
            r.sent.extend(c);
            r
        }
        /// Locked, then the machine resumed: the face check runs (`Start(1)` is sent).
        fn resumed() -> Self {
            let mut r = Self::new();
            r.wake();
            r
        }
        fn wake(&mut self) {
            let c = self.flow.wake(&self.ui);
            self.sent.extend(c);
        }
        fn later(&mut self, ms: u64) {
            self.now += Duration::from_millis(ms);
            self.ui.tick(self.now);
            let c = self.flow.tick(self.now);
            self.sent.extend(c);
        }
        fn ev(&mut self, ev: AuthEvent) {
            let c = self.flow.event(ev, &mut self.ui, self.now);
            self.sent.extend(c);
        }
        fn info(&mut self, text: &str) {
            let id = self.id();
            self.ev(AuthEvent::Info { id, text: text.into() });
        }
        fn prompt(&mut self) {
            let id = self.id();
            self.ev(AuthEvent::Prompt { id });
        }
        fn done(&mut self, outcome: AuthOutcome) {
            let id = self.id();
            self.ev(AuthEvent::Done { id, outcome });
        }
        fn id(&self) -> TxnId {
            self.flow.running().expect("a transaction runs")
        }
        /// A key, routed like `App::key`: Escape asks for a rescan, every other key is a
        /// plain press; then the UI gets it.
        fn key(&mut self, input: LockInput) {
            let kind = if input == LockInput::Escape { Input::Rescan } else { Input::Press };
            let c = self.flow.input(&self.ui, kind);
            self.sent.extend(c);
            if let ashd_lockui::LockAction::Authenticate(pw) = self.ui.input_at(input, self.now) {
                let c = self.flow.submit(pw);
                self.sent.extend(c);
            }
        }
        /// Pointer / touch input that reaches only the flow.
        fn pointer(&mut self, kind: Input) {
            let c = self.flow.input(&self.ui, kind);
            self.sent.extend(c);
        }
        fn typed(&mut self, s: &str) {
            for ch in s.chars() {
                self.key(LockInput::Char(ch));
            }
        }
        fn take(&mut self) -> Vec<String> {
            self.sent.drain(..).map(|c| format!("{c:?}")).collect()
        }
        fn answered(&mut self) -> Option<String> {
            self.sent.iter().find_map(|c| match c {
                Cmd::Answer(_, pw) => Some(pw.to_string()),
                _ => None,
            })
        }
        /// One full face attempt that times out (howdy's 4 s), ending at pam_unix's prompt.
        fn face_times_out(&mut self) {
            self.info(NOTICE);
            self.later(4000);
            self.prompt();
        }
    }

    #[test]
    fn face_notice_is_recognised() {
        assert!(is_face_notice("Attempting face detection"));
        assert!(is_face_notice("Attempting facial authentication"));
        assert!(!is_face_notice("Password expires in 3 days"));
        assert!(!is_face_notice("There is no face model known"));
    }

    // ── when the face check starts ───────────────────────────────────────────

    #[test]
    fn idle_or_manual_lock_starts_nothing() {
        // The lock comes up while the user still sits in front of it: no PAM, no camera.
        let mut r = Rig::new();
        assert!(r.take().is_empty(), "the lock appearing starts no conversation");
        assert!(r.flow.awaiting_input());
        r.later(10 * 60_000);
        assert!(r.take().is_empty(), "nothing starts by itself later either");
        assert_eq!(r.flow.running(), None);
        assert_eq!(r.flow.next_wakeup(), None);
        assert_eq!(r.ui.face, Face::Off);
    }

    #[test]
    fn first_key_starts_the_face_check_and_still_types() {
        let mut r = Rig::new();
        r.key(LockInput::Char('p'));
        assert_eq!(r.take(), ["Start(1)"], "the first key starts PAM");
        assert_eq!(r.ui.password_len(), 1, "and is the first character of the password");
        assert!(!r.flow.awaiting_input());
        r.info(NOTICE);
        assert_eq!(r.ui.face, Face::Scanning);
        r.typed("w");
        assert!(r.take().is_empty(), "further keys start nothing more");
        r.key(LockInput::Submit);
        assert!(r.flow.holding(), "submitted during the scan: held");
        r.later(4000);
        r.prompt();
        assert_eq!(r.answered().as_deref(), Some("pw"));
        assert_eq!(r.take(), ["Answer(1, <password>)"]);
        r.done(AuthOutcome::Ok);
        assert_eq!(r.ui.phase, Phase::Unlocked);
    }

    #[test]
    fn first_key_and_a_recognised_face_unlock() {
        let mut r = Rig::new();
        r.key(LockInput::Escape);
        assert_eq!(r.take(), ["Start(1)"], "Escape (or any key) on a fresh lock starts the check");
        r.info(NOTICE);
        r.later(400);
        r.done(AuthOutcome::Ok);
        assert_eq!(r.ui.phase, Phase::Unlocked);
        assert!(r.take().is_empty());
    }

    #[test]
    fn a_click_or_tap_starts_the_face_check() {
        let mut r = Rig::new();
        r.pointer(Input::Rescan);
        assert_eq!(r.take(), ["Start(1)"]);
        let mut r = Rig::new();
        r.pointer(Input::Press);
        assert_eq!(r.take(), ["Start(1)"], "another button counts too");
    }

    #[test]
    fn pointer_motion_and_footer_buttons_start_nothing() {
        // Motion / enter / scroll (a nudged touchpad, the cursor under the new surface) and
        // a press on Suspend / Reboot / Shut down are not a wish to get in.
        let mut r = Rig::new();
        for _ in 0..20 {
            r.pointer(Input::Passive);
        }
        assert!(r.take().is_empty());
        assert!(r.flow.awaiting_input());
        // also not a rescan at a failed prompt
        let mut r = Rig::resumed();
        r.take();
        r.face_times_out();
        r.take();
        r.pointer(Input::Passive);
        assert!(r.take().is_empty());
    }

    #[test]
    fn resume_starts_the_face_check() {
        let mut r = Rig::new();
        assert!(r.take().is_empty());
        r.wake();
        assert_eq!(r.take(), ["Start(1)"], "PrepareForSleep(false) / lid opened: look at once");
        r.info(NOTICE);
        assert_eq!(r.ui.face, Face::Scanning);
        r.later(400);
        r.done(AuthOutcome::Ok);
        assert_eq!(r.ui.phase, Phase::Unlocked);
    }

    #[test]
    fn resume_while_authenticating_does_not_start_a_second_conversation() {
        // a key started the check, then (lid closed and opened) a resume arrives
        let mut r = Rig::new();
        r.key(LockInput::Char('x'));
        r.take();
        r.info(NOTICE);
        r.wake();
        r.wake();
        assert!(r.take().is_empty(), "the running scan is kept");
        assert_eq!(r.flow.running(), Some(1));
        // a resume right after another one (signal and lid poll both report it)
        let mut r = Rig::resumed();
        r.take();
        r.wake();
        assert!(r.take().is_empty());
        assert_eq!(r.flow.running(), Some(1));
        // at the password prompt with something typed: the user is busy, keep it
        r.face_times_out();
        r.typed("p");
        r.wake();
        assert!(r.take().is_empty(), "something typed: keep the prompt");
    }

    // ── after a failed face attempt ──────────────────────────────────────────

    #[test]
    fn face_timeout_does_not_retry() {
        let mut r = Rig::resumed();
        assert_eq!(r.take(), ["Start(1)"]);
        r.face_times_out();
        assert_eq!(r.ui.face, Face::NotRecognized);
        assert!(r.take().is_empty(), "no automatic second scan: the camera stays off");
        r.later(10 * 60_000);
        assert!(r.take().is_empty(), "nothing loops while nobody is there");
        assert_eq!(r.flow.next_wakeup(), None);
        assert!(r.flow.prompt_pending(), "pam_unix waits for the password");
        // the password still works at this point
        r.typed("secret");
        r.key(LockInput::Submit);
        assert_eq!(r.take(), ["Answer(1, <password>)"]);
        r.done(AuthOutcome::Ok);
        assert_eq!(r.ui.phase, Phase::Unlocked);
    }

    #[test]
    fn after_a_timeout_a_click_or_escape_scans_once_more() {
        let mut r = Rig::resumed();
        r.take();
        r.face_times_out();
        r.take();
        r.pointer(Input::Rescan);
        assert_eq!(r.take(), ["Cancel(1)"], "a click on the background asks for one more scan");
        r.done(AuthOutcome::Denied);
        assert_eq!(r.take(), ["Start(2)"]);
        assert_eq!(r.ui.failures, 0, "a cancelled prompt is not a wrong password");
        assert_eq!(r.ui.message, None);
        r.face_times_out();
        assert!(r.take().is_empty(), "one scan per input, never an automatic one");
        r.key(LockInput::Escape);
        assert_eq!(r.take(), ["Cancel(2)"], "Escape on the empty field does the same");
        r.done(AuthOutcome::Denied);
        assert_eq!(r.take(), ["Start(3)"]);
        r.face_times_out();
        // plain typing never rescans
        r.typed("pw");
        assert!(r.take().is_empty());
        // a click while something is typed does not throw the prompt away
        r.pointer(Input::Rescan);
        assert!(r.take().is_empty());
        // a tap with no face in the stack does nothing
        let mut r = Rig::new();
        r.key(LockInput::Char('a'));
        r.prompt();
        r.take();
        r.ui.input(LockInput::Backspace);
        r.pointer(Input::Rescan);
        assert!(r.take().is_empty());
    }

    #[test]
    fn after_a_timeout_a_resume_scans_once_more() {
        let mut r = Rig::resumed();
        r.take();
        r.face_times_out();
        r.take();
        r.wake();
        assert_eq!(r.take(), ["Cancel(1)"], "lid opened at the idle prompt: a new scan");
        r.done(AuthOutcome::Denied);
        assert_eq!(r.take(), ["Start(2)"]);
        r.face_times_out();
        assert!(r.take().is_empty(), "and no automatic retry after it");
    }

    #[test]
    fn a_face_only_stack_that_ends_without_a_prompt_is_not_restarted() {
        // howdy alone (+ pam_deny): the scan fails and PAM ends without asking. Restarting
        // would switch the camera on again with nobody there.
        let mut r = Rig::resumed();
        r.take();
        r.info(NOTICE);
        r.later(4000);
        r.done(AuthOutcome::Denied);
        assert_eq!(r.ui.face, Face::Unavailable);
        r.later(60_000);
        assert!(r.take().is_empty());
        assert!(r.flow.awaiting_input());
        r.key(LockInput::Char('a'));
        assert_eq!(r.take(), ["Start(2)"], "the next input starts a new attempt");
    }

    // ── the password path, unchanged ─────────────────────────────────────────

    #[test]
    fn desktop_stack_looks_like_before() {
        // pam_unix only: the first key starts PAM, which prompts at once; no face UI ever.
        let mut r = Rig::new();
        assert!(r.take().is_empty());
        r.key(LockInput::Char('h'));
        assert_eq!(r.take(), ["Start(1)"]);
        r.prompt();
        assert_eq!(r.ui.face, Face::Off);
        assert!(r.take().is_empty());
        r.typed("unter2");
        r.key(LockInput::Submit);
        assert_eq!(r.answered().as_deref(), Some("hunter2"));
        assert_eq!(r.take(), ["Answer(1, <password>)"]);
        assert_eq!(r.ui.phase, Phase::Checking);
        r.done(AuthOutcome::Ok);
        assert_eq!(r.ui.phase, Phase::Unlocked);
        assert_eq!(r.ui.face, Face::Off);
        assert!(r.take().is_empty());
    }

    #[test]
    fn password_typed_blind_and_submitted_at_once() {
        // The whole password and Enter before PAM even started: held, answers the prompt.
        let mut r = Rig::new();
        r.typed("abc");
        r.key(LockInput::Submit);
        assert_eq!(r.take(), ["Start(1)"]);
        assert!(r.flow.holding());
        r.prompt();
        assert_eq!(r.answered().as_deref(), Some("abc"));
    }

    #[test]
    fn empty_enter_is_never_sent() {
        let mut r = Rig::new();
        r.key(LockInput::Submit);
        assert_eq!(r.take(), ["Start(1)"], "Enter is a key: it starts the face check");
        r.prompt();
        r.key(LockInput::Submit);
        assert!(r.take().is_empty());
        assert_eq!(r.ui.phase, Phase::Idle);
    }

    #[test]
    fn typing_during_the_scan_is_kept_and_answers_the_prompt() {
        let mut r = Rig::resumed();
        r.take();
        r.info(NOTICE);
        r.typed("pw");
        assert_eq!(r.ui.password_len(), 2, "keys not dropped while scanning");
        r.key(LockInput::Submit);
        assert!(r.flow.holding());
        assert!(r.take().is_empty(), "nothing to answer yet");
        r.later(4000);
        r.prompt();
        assert_eq!(r.answered().as_deref(), Some("pw"));
        assert_eq!(r.take(), ["Answer(1, <password>)"], "held password answers; no rescan");
        r.done(AuthOutcome::Ok);
        assert_eq!(r.ui.phase, Phase::Unlocked);
    }

    #[test]
    fn face_recognised_while_a_password_is_held_unlocks_and_wipes_it() {
        let mut r = Rig::resumed();
        r.take();
        r.info(NOTICE);
        r.typed("pw");
        r.key(LockInput::Submit);
        r.done(AuthOutcome::Ok);
        assert!(!r.flow.holding());
        assert_eq!(r.ui.phase, Phase::Unlocked);
    }

    #[test]
    fn no_model_enrolled_goes_straight_to_the_password() {
        let mut r = Rig::resumed();
        r.take();
        r.info(NOTICE);
        r.info("There is no face model known");
        r.later(30);
        r.prompt();
        assert!(r.take().is_empty(), "an instant failure is not retried");
        assert_eq!(r.ui.face, Face::Unavailable);
        assert_eq!(r.ui.info.as_deref(), Some("There is no face model known"));
        r.typed("pw");
        r.key(LockInput::Submit);
        assert_eq!(r.take(), ["Answer(1, <password>)"]);
        r.done(AuthOutcome::Ok);
        assert_eq!(r.ui.phase, Phase::Unlocked);
    }

    #[test]
    fn wrong_password_error_path_then_a_fresh_transaction() {
        let mut r = Rig::new();
        r.typed("nope");
        r.prompt();
        r.take();
        r.key(LockInput::Submit);
        r.take();
        r.done(AuthOutcome::Denied);
        assert_eq!(r.ui.phase, Phase::Failed);
        assert_eq!(r.ui.failures, 1);
        assert_eq!(r.take(), ["Start(2)"], "Enter with a password: the next attempt starts");
        r.prompt();
        r.later(1100);
        r.typed("right");
        r.key(LockInput::Submit);
        assert_eq!(r.answered().as_deref(), Some("right"));
        assert_eq!(r.take(), ["Answer(2, <password>)"]);
        r.done(AuthOutcome::Error("Account expired".into()));
        assert_eq!(r.ui.failures, 1, "PAM errors are not attempts");
        assert_eq!(r.ui.message.as_deref(), Some("Account expired"));
        assert_eq!(r.take(), ["Start(3)"]);
    }

    #[test]
    fn no_restart_loop_when_the_stack_never_prompts() {
        // PAM broken: every transaction ends at once, without a face scan.
        let mut r = Rig::new();
        r.key(LockInput::Char('a'));
        let mut starts = 0;
        for _ in 0..50 {
            for c in r.take() {
                if c.starts_with("Start") {
                    starts += 1;
                }
            }
            if let Some(id) = r.flow.running() {
                r.ev(AuthEvent::Done { id, outcome: AuthOutcome::Error("PAM service ashd-lock unavailable".into()) });
            }
            r.later(500);
        }
        assert_eq!(starts, 1 + MAX_QUICK_ENDS as usize, "bounded restarts, then wait for input");
        assert_eq!(r.flow.next_wakeup(), None);
        assert!(r.flow.awaiting_input());
        assert_eq!(r.ui.message.as_deref(), Some("PAM service ashd-lock unavailable"));
        assert_eq!(r.ui.phase, Phase::Idle, "no shake: nothing was submitted");
        // a key starts one new attempt
        r.key(LockInput::Char('b'));
        assert_eq!(r.take(), ["Start(4)"]);
    }

    #[test]
    fn retries_back_off() {
        assert_eq!(retry_delay(1), Duration::from_secs(1));
        assert_eq!(retry_delay(2), Duration::from_secs(2));
        let mut r = Rig::resumed();
        r.take();
        r.done(AuthOutcome::Denied);
        assert!(!r.flow.awaiting_input(), "a restart is scheduled");
        r.later(900);
        assert!(r.take().is_empty(), "not before 1 s");
        r.later(200);
        assert_eq!(r.take(), ["Start(2)"]);
    }

    #[test]
    fn held_password_on_a_stack_that_never_prompts_is_dropped_with_an_error() {
        let mut r = Rig::resumed();
        r.take();
        r.typed("pw");
        r.key(LockInput::Submit);
        for _ in 0..=MAX_QUICK_ENDS {
            r.done(AuthOutcome::Denied);
            r.later(5000);
        }
        assert!(!r.flow.holding());
        assert_ne!(r.ui.phase, Phase::Checking, "the spinner ends");
        assert_eq!(r.ui.failures, 0);
        assert_eq!(r.ui.message.as_deref(), Some("Authentication unavailable"));
    }

    #[test]
    fn a_transaction_that_never_returns_blocks_nothing() {
        // Worker stuck before any prompt (camera hangs): typing and submitting still work,
        // nothing is restarted behind its back, and no second transaction is started.
        let mut r = Rig::resumed();
        r.take();
        r.info(NOTICE);
        r.later(60_000);
        r.typed("pw");
        r.key(LockInput::Submit);
        r.later(60_000);
        assert!(r.take().is_empty());
        assert!(r.flow.holding());
        assert_eq!(r.ui.phase, Phase::Checking);
        r.wake();
        assert!(r.take().is_empty(), "a wake does not cancel a transaction that is not at the prompt");
    }

    #[test]
    fn events_of_other_transactions_are_ignored() {
        let mut r = Rig::resumed();
        r.take();
        r.ev(AuthEvent::Done { id: 99, outcome: AuthOutcome::Ok });
        assert_eq!(r.ui.phase, Phase::Idle);
        r.ev(AuthEvent::Prompt { id: 99 });
        assert!(!r.flow.prompt_pending());
    }
}
