//! Greeter mode: the lock screen's gate for a greetd login (boards `Login*`).
//!
//! [`GreeterUi`] wraps a [`LockUi`] (gate, power buttons with their confirm-twice logic,
//! shake, failure delays, the open line and the fade-out, caret blink, wakeups — all reused)
//! and replaces the single password field by what a login needs: an editable user name, a
//! session name (shown and selectable when several sessions are configured) and a prompt
//! field driven by greetd auth messages (secret prompts show dots, visible ones clear text).
//!
//! Still a pure state machine: the binary translates keys / pointer into
//! [`GreeterInput`] / [`LockPointer`], executes the returned [`GreeterAction`]s against the
//! greetd socket, feeds what greetd answers back as [`GreetdEvent`]s, and starts the
//! session (index from [`GreeterUi::take_start`]) once the fade-out finished.
//!
//! Conversation (all greetd round trips are asynchronous, the UI says "Checking…"):
//!
//! ```text
//! Closed ──Enter──▶ Opening ──Prompt──▶ Prompting ──Enter──▶ Answering ──Prompt──▶ Prompting …
//!   ▲                  │                    │                    │
//!   │                  └───Authenticated────┴────────────────────┴──▶ Done ──fade──▶ start
//!   └──────────────── Failed (wrong password / error) · Escape / name edit (cancel)
//! ```
//!
//! A password typed *before* greetd asked for it (name, Tab, password, Enter) is held back
//! and answers the first secret prompt.
//!
//! Face sign-in ([`GreeterUi::enable_face`], machines with an IR camera): a conversation
//! opened with [`GreeterAction::Scan`] runs the face module first. Unlike `Opening` the
//! fields stay live meanwhile (`Conv::Scanning`): it ends in `Done` (recognised), in a
//! password prompt (missed; the conversation waits there with the camera off) or, for a
//! held password, in `Answering`. The scan starts by itself once after a boot, on a key
//! after a log out, for a new name when the name field is left, and after a miss on Escape or
//! a click on the line of words; never on its own.
//!
//! greetd cannot interrupt a running scan, so a cancelled conversation may still report
//! back, a success included. Everything up to the worker's [`GreetdEvent::Cancelled`] is
//! dropped (`stale`): the name on screen is always the one that signs in.

use std::time::Instant;

use ashd_gfx::{Draw, Text, vello};
use ashd_tokens::{Design, ThemeName};
use zeroize::{Zeroize, Zeroizing};

use crate::{
    LockAction, LockPointer, LockUi, Phase, PowerAction, Spot, classic, greeter_draw,
    greeter_face::{FaceReason, FaceState, FaceUi, Notice, notice},
};

/// Longest user name accepted by the field.
pub const MAX_NAME_CHARS: usize = 64;
/// Longest answer to a greetd prompt.
pub const MAX_ANSWER_CHARS: usize = 1024;

/// Which field has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Name,
    Prompt,
}

/// What greetd asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptKind {
    /// Answer stays secret: dots.
    Secret,
    /// Answer is shown as typed.
    Visible,
}

/// Keyboard input already translated by the xkb state of the binary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GreeterInput {
    Char(char),
    Backspace,
    /// Ctrl+U / Ctrl+W / Ctrl+Backspace: clear the field.
    ClearLine,
    /// Ctrl+A: select the whole field (the next character replaces it).
    SelectAll,
    Submit,
    /// Scans again after a miss; else cancels the greetd session, or clears the
    /// password, or gives back the name as it was before it was edited.
    Escape,
    /// Tab: switch between the name and the prompt field.
    Tab,
    /// Shift+Tab.
    BackTab,
    /// Down: next session.
    NextSession,
    /// Up: previous session.
    PrevSession,
}

/// What the binary must do after an input.
#[derive(Debug, PartialEq, Eq)]
pub enum GreeterAction {
    None,
    Redraw,
    /// greetd `create_session` for this user, password only.
    CreateSession(String),
    /// The same with a face scan first. When it cannot run, answer with
    /// [`GreeterUi::face_unavailable`] and leave greetd alone.
    Scan(String),
    /// greetd `post_auth_message_response` with this answer (zeroized on drop).
    Answer(Zeroizing<String>),
    /// greetd `cancel_session`.
    Cancel,
    /// Call logind.
    Power(PowerAction),
}

/// What greetd said, already boiled down by the worker thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GreetdEvent {
    /// A question that needs an answer.
    Prompt { kind: PromptKind, text: String },
    /// `info` / `error` auth message (already acknowledged by the worker).
    Message { error: bool, text: String },
    /// The session is authenticated; `start_session` may be sent.
    Authenticated,
    /// greetd refused (`auth` = `auth_error`, i.e. wrong password) or `start_session` failed.
    /// The conversation is over; the next Enter opens a new one.
    Failed { auth: bool, text: String },
    /// A [`GreeterAction::Cancel`] went through: what follows belongs to newer requests.
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Conv {
    Closed,
    /// `create_session` sent, the face module runs; the fields stay live.
    Scanning,
    /// `create_session` sent.
    Opening,
    Prompting {
        kind: PromptKind,
        text: String,
    },
    /// Answer sent, waiting for greetd.
    Answering,
    Done,
}

/// A text field. Zeroizing for the password; the name field simply shares the type.
#[derive(Default)]
struct Field {
    text: Zeroizing<String>,
    selected: bool,
}

impl Field {
    fn len(&self) -> usize {
        self.text.chars().count()
    }
    fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    fn clear(&mut self) {
        self.text.zeroize();
        self.selected = false;
    }
    fn push(&mut self, c: char, max: usize) {
        if self.selected {
            self.clear();
        }
        if self.len() < max {
            self.text.push(c);
        }
    }
    fn backspace(&mut self) {
        if self.selected {
            self.clear();
        } else {
            self.text.pop();
        }
    }
    fn take(&mut self) -> Zeroizing<String> {
        self.selected = false;
        std::mem::take(&mut self.text)
    }
}

pub struct GreeterUi {
    /// The wrapped lock-screen state: theme, host, battery, `can_suspend`, Caps Lock and
    /// layout, power buttons, phases. Set those directly.
    pub lock: LockUi,
    sessions: Vec<String>,
    session: usize,
    focus: Focus,
    name: Field,
    /// The name as it was before it was edited; Escape gives it back.
    name_before: Option<String>,
    answer: Field,
    conv: Conv,
    queued: Option<Zeroizing<String>>,
    pending_len: usize,
    fatal: bool,
    started: bool,
    /// Enter was pressed during a scan: the answer goes in when the scan ends.
    held: bool,
    /// Cancels the worker has not confirmed yet.
    stale: u32,
    /// The prompt field was used (or is needed): it has a caret.
    engaged: bool,
    pub(crate) face: FaceUi,
}

impl GreeterUi {
    /// `sessions`: names of the sessions ("niri"); at least one (an empty list
    /// becomes a single "session"). `user`: the remembered user, if any; with one the
    /// password field starts focused, without the (empty) name field.
    pub fn new(theme: ThemeName, sessions: Vec<String>, user: Option<String>) -> Self {
        let sessions = if sessions.is_empty() { vec!["session".to_string()] } else { sessions };
        let mut name = Field::default();
        let user = user.map(|u| u.trim().to_string()).filter(|u| !u.is_empty());
        let focus = if let Some(u) = &user {
            for c in u.chars().take(MAX_NAME_CHARS) {
                name.text.push(c);
            }
            Focus::Prompt
        } else {
            Focus::Name
        };
        let mut lock = LockUi::new(theme, String::new());
        lock.ask(); // the login has no idle screen: the gate is always there
        Self {
            lock,
            sessions,
            session: 0,
            focus,
            name,
            name_before: None,
            answer: Field::default(),
            conv: Conv::Closed,
            queued: None,
            pending_len: 0,
            fatal: false,
            started: false,
            held: false,
            stale: 0,
            engaged: false,
            face: FaceUi::new(),
        }
    }

    /// Movement off, short fades only (`reduceMotion`).
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.face.reduce_motion = on;
        self.lock.set_reduce_motion(on);
    }

    // ── face sign-in ─────────────────────────────────────────────────────────

    /// This machine can sign in by face. After a boot (`after_logout` false) the returned
    /// action scans for the remembered user at once; after a log out the screen waits for
    /// a key, or the scan would sign the user straight back in.
    pub fn enable_face(&mut self, after_logout: bool, now: Instant) -> GreeterAction {
        self.face.enabled = true;
        if self.name.is_empty() {
            return GreeterAction::None;
        }
        if after_logout {
            self.face.set(FaceState::Waiting);
            return GreeterAction::Redraw;
        }
        self.scan(now)
    }

    pub fn face(&self) -> FaceState {
        self.face.state()
    }

    /// Any key went down (modifiers included); call it before [`GreeterUi::input`].
    pub fn any_key(&mut self, now: Instant) -> GreeterAction {
        if self.face.state() == FaceState::Waiting { self.scan(now) } else { GreeterAction::None }
    }

    /// The scan asked for by [`GreeterAction::Scan`] cannot run.
    pub fn face_unavailable(&mut self, reason: FaceReason) {
        self.conv = Conv::Closed;
        self.face.set(FaceState::Unavailable(reason));
        self.engaged = true;
    }

    fn scan(&mut self, now: Instant) -> GreeterAction {
        let user = self.name.text.trim().to_string();
        let busy = matches!(self.conv, Conv::Scanning | Conv::Opening | Conv::Answering | Conv::Done);
        if !self.face.enabled || self.fatal || busy || user.is_empty() || self.penalty_active(now) {
            return GreeterAction::None;
        }
        self.conv = Conv::Scanning;
        self.held = false;
        self.lock.message = None;
        self.lock.info = None;
        self.lock.phase = Phase::Idle;
        self.face.scanned_for = Some(user.clone());
        self.face.trouble = None;
        self.face.scanned = false;
        self.face.set(FaceState::Scanning);
        GreeterAction::Scan(user)
    }

    /// The name field was left: look for the face of a name that was not scanned yet.
    fn left_name(&mut self, now: Instant) -> GreeterAction {
        let user = self.name.text.trim();
        if self.conv == Conv::Closed && self.answer.is_empty() && self.face.scanned_for.as_deref() != Some(user) {
            let a = self.scan(now);
            if a != GreeterAction::None {
                return a;
            }
        }
        GreeterAction::Redraw
    }

    /// Give up the open conversation; its late events are dropped.
    fn cancel(&mut self) -> GreeterAction {
        self.conv = Conv::Closed;
        self.answer.clear();
        self.held = false;
        self.stale += 1;
        self.face.set(FaceState::Off);
        GreeterAction::Cancel
    }

    // ── read access ──────────────────────────────────────────────────────────

    pub fn focus(&self) -> Focus {
        self.focus
    }

    /// The user name field (untrimmed).
    pub fn user(&self) -> &str {
        &self.name.text
    }

    pub fn sessions(&self) -> &[String] {
        &self.sessions
    }

    pub fn session_index(&self) -> usize {
        self.session
    }

    /// Select a session by index (ignored when out of range).
    pub fn set_session(&mut self, index: usize) {
        if index < self.sessions.len() {
            self.session = index;
        }
    }

    pub fn session_name(&self) -> &str {
        &self.sessions[self.session]
    }

    /// Characters in the focused-or-not answer field.
    pub fn answer_len(&self) -> usize {
        self.answer.len()
    }

    /// The answer as typed (only meaningful for visible prompts; tests).
    pub fn answer_text(&self) -> &str {
        &self.answer.text
    }

    /// The kind of the current prompt; a plain password field while there is none.
    pub fn prompt_kind(&self) -> PromptKind {
        match &self.conv {
            Conv::Prompting { kind, .. } => *kind,
            _ => PromptKind::Secret,
        }
    }

    /// Label of the prompt field, e.g. "Password" (greetd's text without the colon).
    pub fn prompt_label(&self) -> String {
        match &self.conv {
            Conv::Prompting { text, .. } => {
                let t = text.trim().trim_end_matches(':').trim();
                if t.is_empty() { "Password".to_string() } else { t.to_string() }
            }
            _ => "Password".to_string(),
        }
    }

    /// A greetd conversation is open (prompting or waiting).
    pub fn conversation_open(&self) -> bool {
        !matches!(self.conv, Conv::Closed)
    }

    pub fn is_fatal(&self) -> bool {
        self.fatal
    }

    pub(crate) fn shown_len(&self) -> usize {
        if matches!(self.lock.phase, Phase::Checking | Phase::Unlocked) { self.pending_len } else { self.answer.len() }
    }

    pub(crate) fn name_selected(&self) -> bool {
        self.name.selected
    }

    pub(crate) fn engaged(&self) -> bool {
        self.engaged
    }

    pub(crate) fn held(&self) -> bool {
        self.held
    }

    /// Signed in: the session starts after the fade.
    pub fn is_authenticated(&self) -> bool {
        self.conv == Conv::Done
    }

    pub(crate) fn answer_selected(&self) -> bool {
        self.answer.selected
    }

    /// Whether there is a session to choose.
    pub fn multiple_sessions(&self) -> bool {
        self.sessions.len() > 1
    }

    // ── fatal errors ─────────────────────────────────────────────────────────

    /// No way to log in (no greetd socket, connection lost): show `message` on a
    /// card and ignore the keyboard. The power buttons keep working.
    pub fn set_fatal(&mut self, message: impl Into<String>) {
        self.fatal = true;
        self.conv = Conv::Closed;
        self.queued = None;
        self.held = false;
        self.face.set(FaceState::Off);
        self.face.set_camera(false, Instant::now());
        self.lock.phase = Phase::Idle;
        self.lock.message = Some(message.into());
    }

    // ── keyboard ─────────────────────────────────────────────────────────────

    pub fn input(&mut self, input: GreeterInput) -> GreeterAction {
        self.input_at(input, Instant::now())
    }

    pub fn input_at(&mut self, input: GreeterInput, now: Instant) -> GreeterAction {
        if self.fatal || matches!(self.lock.phase, Phase::Checking | Phase::Unlocked) {
            return GreeterAction::None;
        }
        self.lock.last_input = now;
        self.lock.armed = None;
        if !matches!(input, GreeterInput::Submit) && self.lock.phase == Phase::Failed {
            self.lock.phase = Phase::Idle;
        }
        // Too many tries: the prompt field is shut until the delay is over (the name is not).
        let edits = matches!(
            input,
            GreeterInput::Char(_) | GreeterInput::Backspace | GreeterInput::ClearLine | GreeterInput::SelectAll | GreeterInput::Submit
        );
        if edits && self.focus == Focus::Prompt && self.penalty_active(now) {
            return GreeterAction::Redraw;
        }
        match input {
            GreeterInput::Char(c) => {
                if c.is_control() {
                    return GreeterAction::None;
                }
                self.lock.message = None;
                self.lock.info = None;
                let max = if self.focus == Focus::Name { MAX_NAME_CHARS } else { MAX_ANSWER_CHARS };
                self.edit(|f| f.push(c, max))
            }
            GreeterInput::Backspace => self.edit(Field::backspace),
            GreeterInput::ClearLine => self.edit(Field::clear),
            GreeterInput::SelectAll => {
                let f = self.focused_mut();
                f.selected = !f.is_empty();
                GreeterAction::Redraw
            }
            GreeterInput::Tab | GreeterInput::BackTab => {
                self.set_focus(match self.focus {
                    Focus::Name => Focus::Prompt,
                    Focus::Prompt => Focus::Name,
                });
                self.name.selected = false;
                self.answer.selected = false;
                if self.focus == Focus::Prompt {
                    self.engaged = true;
                    return self.left_name(now);
                }
                GreeterAction::Redraw
            }
            GreeterInput::NextSession => self.cycle_session(1),
            GreeterInput::PrevSession => self.cycle_session(-1),
            GreeterInput::Escape => self.escape(now),
            GreeterInput::Submit => self.submit(now),
        }
    }

    /// Leaving the name keeps what was typed.
    fn set_focus(&mut self, focus: Focus) {
        self.focus = focus;
        if focus == Focus::Prompt {
            self.name_before = None;
        }
    }

    fn focused_mut(&mut self) -> &mut Field {
        match self.focus {
            Focus::Name => &mut self.name,
            Focus::Prompt => &mut self.answer,
        }
    }

    /// Edit the focused field. Editing the *name* while greetd is asking about the old
    /// one, or looking for the old face, cancels that conversation.
    fn edit(&mut self, f: impl FnOnce(&mut Field)) -> GreeterAction {
        match self.focus {
            Focus::Name => {
                if self.name_before.is_none() {
                    self.name_before = Some(self.name.text.to_string());
                }
                f(&mut self.name);
                self.face.scanned_for = None;
                if matches!(self.conv, Conv::Prompting { .. } | Conv::Scanning) {
                    return self.cancel();
                }
                // A verdict about the previous name.
                self.face.set(FaceState::Off);
                GreeterAction::Redraw
            }
            Focus::Prompt => {
                self.engaged = true;
                self.held = false;
                f(&mut self.answer);
                GreeterAction::Redraw
            }
        }
    }

    fn cycle_session(&mut self, by: isize) -> GreeterAction {
        if self.sessions.len() < 2 {
            return GreeterAction::None;
        }
        let n = self.sessions.len() as isize;
        self.session = (self.session as isize + by).rem_euclid(n) as usize;
        GreeterAction::Redraw
    }

    fn escape(&mut self, now: Instant) -> GreeterAction {
        self.lock.message = None;
        self.lock.info = None;
        self.held = false;
        if self.focus == Focus::Prompt && self.answer.is_empty() {
            match self.face.state() {
                // Nothing to clear: look again (what a click on the words does).
                FaceState::Missed | FaceState::Unavailable(FaceReason::LidClosed | FaceReason::Camera) => {
                    let again = self.scan(now);
                    if again != GreeterAction::None {
                        return again;
                    }
                }
                FaceState::Scanning => return GreeterAction::Redraw,
                _ => {}
            }
        }
        if matches!(self.conv, Conv::Prompting { .. }) {
            return self.cancel();
        }
        match self.focus {
            Focus::Prompt if !self.answer.is_empty() => self.answer.clear(),
            Focus::Prompt => {
                // Nothing to clear here: step back to the name.
                self.set_focus(Focus::Name);
            }
            Focus::Name => {
                self.name.selected = false;
                if let Some(before) = self.name_before.take() {
                    self.name.text = Zeroizing::new(before);
                }
            }
        }
        GreeterAction::Redraw
    }

    fn penalty_active(&self, now: Instant) -> bool {
        self.lock.waiting(now)
    }

    fn begin_check(&mut self) {
        self.face.set(FaceState::Off);
        self.lock.phase = Phase::Checking;
        self.lock.message = None;
        self.lock.info = None;
        self.name.selected = false;
        self.answer.selected = false;
    }

    fn submit(&mut self, now: Instant) -> GreeterAction {
        match self.conv.clone() {
            Conv::Prompting { .. } => {
                if self.answer.is_empty() {
                    self.set_focus(Focus::Prompt);
                    return GreeterAction::Redraw;
                }
                if self.penalty_active(now) {
                    return GreeterAction::Redraw;
                }
                self.pending_len = self.answer.len();
                self.begin_check();
                self.conv = Conv::Answering;
                GreeterAction::Answer(self.answer.take())
            }
            Conv::Closed => {
                let user = self.name.text.trim().to_string();
                if user.is_empty() {
                    self.set_focus(Focus::Name);
                    return GreeterAction::Redraw;
                }
                if self.face.enabled && self.answer.is_empty() {
                    // Enter on the name leaves it; Enter on an empty password does
                    // nothing (there is no question to fetch: the password is the
                    // fallback of the scan).
                    let from_name = self.focus == Focus::Name;
                    self.set_focus(Focus::Prompt);
                    self.engaged = true;
                    return if from_name { self.left_name(now) } else { GreeterAction::Redraw };
                }
                if !self.answer.is_empty() {
                    if self.penalty_active(now) {
                        return GreeterAction::Redraw;
                    }
                    self.pending_len = self.answer.len();
                    self.queued = Some(self.answer.take());
                }
                self.begin_check();
                self.conv = Conv::Opening;
                GreeterAction::CreateSession(user)
            }
            Conv::Scanning => {
                self.set_focus(Focus::Prompt);
                self.engaged = true;
                self.held = !self.answer.is_empty();
                GreeterAction::Redraw
            }
            // Checking / Unlocked are filtered before.
            Conv::Opening | Conv::Answering | Conv::Done => GreeterAction::None,
        }
    }

    // ── greetd ───────────────────────────────────────────────────────────────

    pub fn greetd_event(&mut self, event: GreetdEvent) -> GreeterAction {
        self.greetd_event_at(event, Instant::now())
    }

    pub fn greetd_event_at(&mut self, event: GreetdEvent, now: Instant) -> GreeterAction {
        if self.fatal {
            return GreeterAction::None;
        }
        // The lamp tells about the camera, whoever it is looking for.
        match &event {
            GreetdEvent::Message { text, .. } => {
                if notice(text) == Some(Notice::Scan) {
                    self.face.set_camera(true, now);
                }
            }
            _ => self.face.set_camera(false, now),
        }
        if self.stale > 0 {
            if event == GreetdEvent::Cancelled {
                self.stale -= 1;
            }
            return GreeterAction::Redraw;
        }
        let scanning = self.conv == Conv::Scanning;
        match event {
            GreetdEvent::Cancelled => GreeterAction::Redraw,
            GreetdEvent::Prompt { kind, text } if scanning => {
                // No match: the password is next.
                let held = std::mem::take(&mut self.held);
                if kind == PromptKind::Secret && held && !self.answer.is_empty() {
                    self.pending_len = self.answer.len();
                    self.begin_check();
                    self.conv = Conv::Answering;
                    return GreeterAction::Answer(self.answer.take());
                }
                if kind == PromptKind::Visible {
                    // Typed as a password: never show it in a readable field.
                    self.answer.clear();
                }
                self.conv = Conv::Prompting { kind, text };
                self.engaged = true;
                self.lock.last_input = now;
                self.face.set(
                    match self.face.trouble {
                        Some(reason) => FaceState::Unavailable(reason),
                        None if self.face.scanned => FaceState::Missed,
                        None => FaceState::Unavailable(FaceReason::Camera),
                    },
                );
                GreeterAction::Redraw
            }
            GreetdEvent::Message { text, .. } if scanning && notice(&text).is_some() => {
                match notice(&text) {
                    Some(Notice::Scan) => self.face.scanned = true,
                    Some(Notice::Trouble(reason)) => self.face.trouble = Some(reason),
                    Some(Notice::Chatter) | None => {}
                }
                GreeterAction::Redraw
            }
            GreetdEvent::Authenticated if scanning => {
                self.conv = Conv::Done;
                self.held = false;
                self.answer.clear();
                self.pending_len = 0;
                self.face.set(FaceState::Recognized);
                self.lock.auth_result_at(true, None, now);
                // Nobody pressed anything: the open line stays a little longer than after a
                // password.
                self.lock.hold_open(self.face.hold());
                GreeterAction::Redraw
            }
            GreetdEvent::Failed { auth: true, .. } if scanning => {
                // A stack without a password after the face: no attempt was made.
                self.conv = Conv::Closed;
                self.held = false;
                self.engaged = true;
                self.face.set(FaceState::Missed);
                GreeterAction::Redraw
            }
            GreetdEvent::Prompt { kind, text } => {
                match self.queued.take() {
                    Some(pw) if kind == PromptKind::Secret => {
                        // The password typed ahead answers the first secret prompt.
                        self.conv = Conv::Answering;
                        return GreeterAction::Answer(pw);
                    }
                    Some(_) => {} // a visible question cannot take a password: dropped
                    None => {}
                }
                self.conv = Conv::Prompting { kind, text };
                self.answer.clear();
                self.set_focus(Focus::Prompt);
                self.engaged = true;
                self.pending_len = 0;
                self.lock.phase = Phase::Idle;
                self.lock.last_input = now;
                GreeterAction::Redraw
            }
            GreetdEvent::Message { error, text } => {
                if error {
                    self.lock.message = Some(text);
                } else {
                    self.lock.info = Some(text);
                }
                GreeterAction::Redraw
            }
            GreetdEvent::Authenticated => {
                self.conv = Conv::Done;
                self.queued = None;
                self.lock.auth_result_at(true, None, now);
                GreeterAction::Redraw
            }
            GreetdEvent::Failed { auth, text } => {
                self.conv = Conv::Closed;
                self.queued = None;
                self.held = false;
                self.started = false;
                self.answer.clear();
                self.engaged = true;
                self.face.set(FaceState::Off);
                self.lock.opened = None;
                self.set_focus(if self.name.is_empty() { Focus::Name } else { Focus::Prompt });
                self.lock.last_input = now;
                let message = if auth {
                    None
                } else if text.trim().is_empty() {
                    Some("Login failed".to_string())
                } else {
                    Some(text)
                };
                self.lock.auth_result_at(false, message, now);
                GreeterAction::Redraw
            }
        }
    }

    /// `Some(session index)` exactly once, when the fade-out after a successful
    /// authentication has finished: send `start_session` for that session now.
    pub fn take_start(&mut self, now: Instant) -> Option<usize> {
        if self.conv == Conv::Done && !self.started && self.lock.unlock_ready(now) {
            self.started = true;
            Some(self.session)
        } else {
            None
        }
    }

    // ── pointer ──────────────────────────────────────────────────────────────

    pub fn pointer(&mut self, ev: LockPointer, size: (f64, f64)) -> GreeterAction {
        self.pointer_at(ev, size, Instant::now())
    }

    pub fn pointer_at(&mut self, ev: LockPointer, size: (f64, f64), now: Instant) -> GreeterAction {
        let foot = self.lock.foot_pointer_at(ev, size, now);
        if let LockPointer::Press { x, y } = ev
            && !self.fatal
            && matches!(self.lock.phase, Phase::Idle | Phase::Failed)
        {
            match self.lock.spot_at(size, x, y) {
                Some(Spot::Name) => {
                    self.set_focus(Focus::Name);
                    self.lock.last_input = now;
                    return GreeterAction::Redraw;
                }
                Some(Spot::Say) if self.face.enabled => {
                    return match self.scan(now) {
                        GreeterAction::None => GreeterAction::Redraw,
                        a => a,
                    };
                }
                Some(Spot::Submit) if !self.answer.is_empty() => {
                    self.set_focus(Focus::Prompt);
                    return self.input_at(GreeterInput::Submit, now);
                }
                Some(Spot::Field | Spot::Submit) => {
                    let from_name = self.focus == Focus::Name;
                    self.set_focus(Focus::Prompt);
                    self.engaged = true;
                    self.lock.last_input = now;
                    return if from_name { self.left_name(now) } else { GreeterAction::Redraw };
                }
                Some(Spot::Session) => return self.cycle_session(1),
                _ => {}
            }
        }
        match foot {
            LockAction::None => GreeterAction::None,
            LockAction::Redraw => GreeterAction::Redraw,
            LockAction::Power(a) => GreeterAction::Power(a),
            // The lock-screen password path and its player are never used here.
            LockAction::Authenticate(_) | LockAction::PlayPause => GreeterAction::None,
        }
    }

    // ── time ─────────────────────────────────────────────────────────────────

    pub fn tick(&mut self, now: Instant) {
        self.lock.tick(now);
    }

    pub fn animating_at(&self, now: Instant) -> bool {
        self.lock.animating_at(now) || self.face.animating(now)
    }

    /// Next instant a static frame changes (see [`LockUi::next_wakeup`]).
    pub fn next_wakeup(&self, now: Instant) -> Option<Instant> {
        [self.lock.next_wakeup(now), self.face.next_wakeup(now)].into_iter().flatten().min()
    }

    pub fn set_clock(&mut self, at: Option<chrono::NaiveDateTime>) {
        self.lock.set_clock(at);
    }

    #[cfg(test)]
    pub(crate) fn set_pending_len_for_tests(&mut self, n: usize) {
        self.pending_len = n;
    }
}

impl Draw for GreeterUi {
    fn draw(&mut self, scene: &mut vello::Scene, text: &mut Text, size: (f64, f64), scale: f64, now: Instant) {
        self.lock.tick(now);
        match self.lock.theme.design() {
            Design::Classic => classic::draw_greeter(self, scene, text, size, scale, now),
            Design::Lumen => greeter_draw::draw(self, scene, text, size, scale, now),
        }
    }

    fn animating(&self) -> bool {
        self.animating_at(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{Button, FADE_OUT, MAX_ATTEMPTS, OPEN_HOLD};

    fn ui() -> GreeterUi {
        GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], None)
    }

    fn typed(ui: &mut GreeterUi, s: &str) {
        for c in s.chars() {
            ui.input(GreeterInput::Char(c));
        }
    }

    fn prompt(ui: &mut GreeterUi, kind: PromptKind, text: &str, now: Instant) -> GreeterAction {
        ui.greetd_event_at(GreetdEvent::Prompt { kind, text: text.into() }, now)
    }

    #[test]
    fn starts_on_the_name_field_or_on_the_remembered_user() {
        let ui = ui();
        assert_eq!(ui.focus(), Focus::Name);
        assert_eq!(ui.user(), "");
        let ui = GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], Some("alice".into()));
        assert_eq!(ui.focus(), Focus::Prompt);
        assert_eq!(ui.user(), "alice");
        let ui = GreeterUi::new(ThemeName::Lumen, vec![], Some("  ".into()));
        assert_eq!(ui.focus(), Focus::Name, "blank remembered user is ignored");
        assert_eq!(ui.sessions(), ["session"]);
    }

    #[test]
    fn tab_switches_fields_and_typing_goes_to_the_focused_one() {
        let mut ui = ui();
        typed(&mut ui, "alice");
        assert_eq!(ui.user(), "alice");
        assert_eq!(ui.input(GreeterInput::Tab), GreeterAction::Redraw);
        assert_eq!(ui.focus(), Focus::Prompt);
        typed(&mut ui, "pw");
        assert_eq!(ui.answer_len(), 2);
        assert_eq!(ui.user(), "alice");
        ui.input(GreeterInput::BackTab);
        assert_eq!(ui.focus(), Focus::Name);
        ui.input(GreeterInput::Backspace);
        assert_eq!(ui.user(), "alic");
        ui.input(GreeterInput::ClearLine);
        assert_eq!(ui.user(), "");
        assert_eq!(ui.answer_len(), 2, "the other field is untouched");
    }

    #[test]
    fn enter_in_the_name_field_opens_a_session_and_the_prompt_takes_focus() {
        let t0 = Instant::now();
        let mut ui = ui();
        assert_eq!(ui.input_at(GreeterInput::Submit, t0), GreeterAction::Redraw, "no name: nothing to open");
        typed(&mut ui, " alice ");
        assert_eq!(ui.input_at(GreeterInput::Submit, t0), GreeterAction::CreateSession("alice".into()));
        assert_eq!(ui.lock.phase, Phase::Checking);
        assert_eq!(ui.input_at(GreeterInput::Char('x'), t0), GreeterAction::None, "input ignored while waiting");
        assert_eq!(ui.input_at(GreeterInput::Submit, t0), GreeterAction::None);
        assert_eq!(prompt(&mut ui, PromptKind::Secret, "Password: ", t0), GreeterAction::Redraw);
        assert_eq!(ui.lock.phase, Phase::Idle);
        assert_eq!(ui.focus(), Focus::Prompt);
        assert_eq!(ui.prompt_label(), "Password");
        assert_eq!(ui.prompt_kind(), PromptKind::Secret);
        typed(&mut ui, "hunter2");
        let GreeterAction::Answer(pw) = ui.input_at(GreeterInput::Submit, t0) else { panic!() };
        assert_eq!(pw.as_str(), "hunter2");
        assert_eq!(ui.answer_len(), 0, "password handed over");
        assert_eq!(ui.shown_len(), 7, "the dots stay while greetd checks");
        assert_eq!(ui.lock.phase, Phase::Checking);
    }

    #[test]
    fn a_password_typed_ahead_answers_the_first_secret_prompt() {
        let t0 = Instant::now();
        let mut ui = ui();
        typed(&mut ui, "bob");
        ui.input(GreeterInput::Tab);
        typed(&mut ui, "hunter2");
        assert_eq!(ui.input_at(GreeterInput::Submit, t0), GreeterAction::CreateSession("bob".into()));
        assert_eq!(ui.shown_len(), 7, "dots stay while the session opens");
        let GreeterAction::Answer(pw) = prompt(&mut ui, PromptKind::Secret, "Password:", t0) else { panic!() };
        assert_eq!(pw.as_str(), "hunter2");
        assert_eq!(ui.lock.phase, Phase::Checking, "still checking: no flash of an empty prompt");
        ui.greetd_event_at(GreetdEvent::Authenticated, t0);
        assert_eq!(ui.lock.phase, Phase::Unlocked);
    }

    #[test]
    fn a_password_typed_ahead_is_dropped_for_a_visible_question() {
        let t0 = Instant::now();
        let mut ui = ui();
        typed(&mut ui, "bob");
        ui.input(GreeterInput::Tab);
        typed(&mut ui, "hunter2");
        let _ = ui.input_at(GreeterInput::Submit, t0);
        assert_eq!(prompt(&mut ui, PromptKind::Visible, "Verification code:", t0), GreeterAction::Redraw);
        assert_eq!(ui.prompt_kind(), PromptKind::Visible);
        assert_eq!(ui.prompt_label(), "Verification code");
        assert_eq!(ui.answer_len(), 0);
        typed(&mut ui, "123456");
        assert_eq!(ui.answer_text(), "123456", "visible answers are readable");
    }

    #[test]
    fn multi_step_conversation() {
        let t0 = Instant::now();
        let mut ui = GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], Some("carol".into()));
        assert_eq!(ui.input_at(GreeterInput::Submit, t0), GreeterAction::CreateSession("carol".into()), "empty Enter opens the session");
        prompt(&mut ui, PromptKind::Secret, "Password:", t0);
        typed(&mut ui, "pw1");
        assert!(matches!(ui.input_at(GreeterInput::Submit, t0), GreeterAction::Answer(_)));
        // second factor
        prompt(&mut ui, PromptKind::Visible, "Code:", t0);
        assert_eq!(ui.lock.phase, Phase::Idle);
        assert_eq!(ui.input_at(GreeterInput::Submit, t0), GreeterAction::Redraw, "empty answers are not sent");
        typed(&mut ui, "42");
        let GreeterAction::Answer(a) = ui.input_at(GreeterInput::Submit, t0) else { panic!() };
        assert_eq!(a.as_str(), "42");
        ui.greetd_event_at(GreetdEvent::Authenticated, t0);
        assert_eq!(ui.take_start(t0), None, "fade first");
        assert_eq!(ui.take_start(t0 + OPEN_HOLD + FADE_OUT), Some(0));
        assert_eq!(ui.take_start(t0 + OPEN_HOLD + FADE_OUT), None, "exactly once");
    }

    #[test]
    fn info_and_error_messages_fill_the_message_lines() {
        let t0 = Instant::now();
        let mut ui = GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], Some("carol".into()));
        ui.input_at(GreeterInput::Submit, t0);
        ui.greetd_event_at(GreetdEvent::Message { error: false, text: "Password expires in 3 days".into() }, t0);
        assert_eq!(ui.lock.info.as_deref(), Some("Password expires in 3 days"));
        ui.greetd_event_at(GreetdEvent::Message { error: true, text: "Fingerprint not recognised".into() }, t0);
        assert_eq!(ui.lock.message.as_deref(), Some("Fingerprint not recognised"));
        assert_eq!(ui.lock.phase, Phase::Checking, "messages do not end the wait");
        prompt(&mut ui, PromptKind::Secret, "Password:", t0);
        assert!(ui.lock.info.is_some(), "a prompt keeps the messages that came before it");
        typed(&mut ui, "x");
        assert!(ui.lock.info.is_none() && ui.lock.message.is_none(), "typing clears them");
    }

    #[test]
    fn wrong_password_shakes_counts_and_a_new_conversation_starts_on_enter() {
        let t0 = Instant::now();
        let mut ui = GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], Some("dave".into()));
        typed(&mut ui, "nope");
        assert_eq!(ui.input_at(GreeterInput::Submit, t0), GreeterAction::CreateSession("dave".into()));
        let GreeterAction::Answer(_) = prompt(&mut ui, PromptKind::Secret, "Password:", t0) else { panic!() };
        ui.greetd_event_at(GreetdEvent::Failed { auth: true, text: "pam_authenticate: AUTH_ERR".into() }, t0);
        assert_eq!(ui.lock.phase, Phase::Failed);
        assert_eq!(ui.lock.error_text(t0).as_deref(), Some("Wrong password, 4 tries left."));
        assert_eq!(ui.lock.failures, 1);
        assert!(ui.animating_at(t0 + Duration::from_millis(50)), "shake");
        assert!(!ui.conversation_open());
        assert_eq!(ui.focus(), Focus::Prompt);
        assert_eq!(ui.answer_len(), 0);
        ui.tick(t0 + Duration::from_millis(1100));
        assert_eq!(ui.lock.phase, Phase::Idle);
        // try again: password first, then Enter: a fresh session
        typed(&mut ui, "right");
        assert_eq!(ui.input_at(GreeterInput::Submit, t0 + Duration::from_secs(2)), GreeterAction::CreateSession("dave".into()));
        let GreeterAction::Answer(pw) = prompt(&mut ui, PromptKind::Secret, "Password:", t0) else { panic!() };
        assert_eq!(pw.as_str(), "right");
    }

    #[test]
    fn other_errors_do_not_count_as_attempts() {
        let t0 = Instant::now();
        let mut ui = GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], Some("dave".into()));
        ui.input_at(GreeterInput::Submit, t0);
        ui.greetd_event_at(GreetdEvent::Failed { auth: false, text: "Account expired".into() }, t0);
        assert_eq!(ui.lock.failures, 0);
        assert_eq!(ui.lock.message.as_deref(), Some("Account expired"));
        assert_eq!(ui.lock.phase, Phase::Failed);
        ui.input_at(GreeterInput::Submit, t0);
        ui.greetd_event_at(GreetdEvent::Failed { auth: false, text: "  ".into() }, t0);
        assert_eq!(ui.lock.message.as_deref(), Some("Login failed"));
    }

    #[test]
    fn failure_without_a_name_goes_back_to_the_name_field() {
        let t0 = Instant::now();
        let mut ui = ui();
        typed(&mut ui, "x");
        ui.input_at(GreeterInput::Submit, t0);
        ui.input(GreeterInput::Tab); // ignored: checking
        ui.greetd_event_at(GreetdEvent::Failed { auth: false, text: "No such user".into() }, t0);
        assert_eq!(ui.focus(), Focus::Prompt, "name is not empty");
        ui.input(GreeterInput::Tab);
        ui.input(GreeterInput::ClearLine);
        assert_eq!(ui.user(), "");
        assert_eq!(ui.input(GreeterInput::Submit), GreeterAction::Redraw);
        assert_eq!(ui.focus(), Focus::Name);
    }

    #[test]
    fn growing_delay_blocks_submitting_a_password() {
        let mut now = Instant::now();
        let mut ui = GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], Some("erin".into()));
        for _ in 0..MAX_ATTEMPTS {
            typed(&mut ui, "x");
            assert_eq!(ui.input_at(GreeterInput::Submit, now), GreeterAction::CreateSession("erin".into()));
            let GreeterAction::Answer(_) = prompt(&mut ui, PromptKind::Secret, "Password:", now) else { panic!() };
            ui.greetd_event_at(GreetdEvent::Failed { auth: true, text: String::new() }, now);
            now += Duration::from_secs(2);
            ui.tick(now);
        }
        assert_eq!(ui.input_at(GreeterInput::Char('y'), now), GreeterAction::Redraw);
        assert_eq!(ui.answer_len(), 0, "LoginWait as LockWait: the field is shut");
        assert_eq!(ui.input_at(GreeterInput::Submit, now), GreeterAction::Redraw, "blocked");
        assert_eq!(ui.lock.error_text(now).as_deref(), Some("Too many tries. Wait 3 s."));
        // another name can still be typed
        ui.input_at(GreeterInput::Tab, now);
        ui.input_at(GreeterInput::Char('a'), now);
        assert_eq!(ui.user(), "erina");
        ui.input_at(GreeterInput::Backspace, now);
        ui.input_at(GreeterInput::Tab, now);
        now += Duration::from_secs(4);
        ui.tick(now);
        assert_eq!(ui.lock.error_text(now), None);
        assert_eq!(ui.input_at(GreeterInput::Char('y'), now), GreeterAction::Redraw);
        assert!(matches!(ui.input_at(GreeterInput::Submit, now), GreeterAction::CreateSession(_)));
    }

    #[test]
    fn escape_cancels_the_conversation_then_clears() {
        let t0 = Instant::now();
        let mut ui = GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], Some("frank".into()));
        ui.input_at(GreeterInput::Submit, t0);
        prompt(&mut ui, PromptKind::Secret, "Password:", t0);
        typed(&mut ui, "abc");
        assert_eq!(ui.input(GreeterInput::Escape), GreeterAction::Cancel);
        assert!(!ui.conversation_open());
        assert_eq!(ui.answer_len(), 0);
        // no conversation: Escape clears the focused field, then steps to the name, then clears it
        typed(&mut ui, "abc");
        assert_eq!(ui.input(GreeterInput::Escape), GreeterAction::Redraw);
        assert_eq!(ui.answer_len(), 0);
        assert_eq!(ui.input(GreeterInput::Escape), GreeterAction::Redraw);
        assert_eq!(ui.focus(), Focus::Name);
        assert_eq!(ui.input(GreeterInput::Escape), GreeterAction::Redraw);
        assert_eq!(ui.user(), "frank", "nothing was edited");
    }

    #[test]
    fn escape_gives_back_the_name_from_before_the_edit() {
        let mut ui = GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], Some("frank".into()));
        ui.input(GreeterInput::Tab);
        ui.input(GreeterInput::SelectAll);
        typed(&mut ui, "bob");
        ui.input(GreeterInput::Escape);
        assert_eq!((ui.user(), ui.focus()), ("frank", Focus::Name));
        // a second edit can be taken back too
        ui.input(GreeterInput::ClearLine);
        ui.input(GreeterInput::Escape);
        assert_eq!(ui.user(), "frank");
        // leaving the field keeps the new name, and later edits go back to that one
        typed(&mut ui, "y");
        ui.input(GreeterInput::Tab);
        ui.input(GreeterInput::BackTab);
        typed(&mut ui, "z");
        ui.input(GreeterInput::Escape);
        assert_eq!(ui.user(), "franky");
        // no name to begin with
        let mut ui = self::ui();
        typed(&mut ui, "al");
        ui.input(GreeterInput::Escape);
        assert_eq!(ui.user(), "");
    }

    #[test]
    fn editing_the_name_cancels_an_open_conversation() {
        let t0 = Instant::now();
        let mut ui = GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], Some("gina".into()));
        ui.input_at(GreeterInput::Submit, t0);
        prompt(&mut ui, PromptKind::Secret, "Password:", t0);
        ui.input(GreeterInput::Tab);
        assert_eq!(ui.focus(), Focus::Name);
        assert_eq!(ui.input(GreeterInput::Char('x')), GreeterAction::Cancel);
        assert_eq!(ui.user(), "ginax");
        assert!(!ui.conversation_open());
    }

    #[test]
    fn sessions_cycle_only_when_there_are_several() {
        let mut one = ui();
        assert_eq!(one.input(GreeterInput::NextSession), GreeterAction::None);
        assert!(!one.multiple_sessions());
        let mut ui = GreeterUi::new(ThemeName::Lumen, vec!["niri".into(), "sway".into(), "tty".into()], None);
        assert_eq!(ui.session_name(), "niri");
        assert_eq!(ui.input(GreeterInput::NextSession), GreeterAction::Redraw);
        assert_eq!(ui.session_name(), "sway");
        ui.input(GreeterInput::PrevSession);
        ui.input(GreeterInput::PrevSession);
        assert_eq!(ui.session_name(), "tty", "wraps");
        ui.set_session(1);
        assert_eq!(ui.session_index(), 1);
        ui.set_session(9);
        assert_eq!(ui.session_index(), 1, "out of range ignored");
        // the chosen session is the one started
        let t0 = Instant::now();
        ui.greetd_event_at(GreetdEvent::Authenticated, t0);
        assert_eq!(ui.take_start(t0 + OPEN_HOLD + FADE_OUT), Some(1));
    }

    #[test]
    fn failed_start_session_returns_to_the_login() {
        let t0 = Instant::now();
        let mut ui = GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], Some("hal".into()));
        ui.greetd_event_at(GreetdEvent::Authenticated, t0);
        assert_eq!(ui.take_start(t0 + OPEN_HOLD + FADE_OUT), Some(0));
        ui.greetd_event_at(GreetdEvent::Failed { auth: false, text: "cannot execute niri-session".into() }, t0 + OPEN_HOLD + FADE_OUT);
        assert_eq!(ui.lock.message.as_deref(), Some("cannot execute niri-session"));
        assert_eq!(ui.lock.content_alpha(t0 + OPEN_HOLD + FADE_OUT), 1.0, "content is back");
        assert_eq!(ui.take_start(t0 + OPEN_HOLD + FADE_OUT), None);
        typed(&mut ui, "x");
        assert!(matches!(ui.input_at(GreeterInput::Submit, t0 + OPEN_HOLD + FADE_OUT), GreeterAction::CreateSession(_)));
    }

    #[test]
    fn fatal_blocks_the_keyboard_but_not_the_footer() {
        let t0 = Instant::now();
        let mut ui = ui();
        let size = (1920.0, 1080.0);
        ui.set_fatal("GREETD_SOCK is not set");
        assert!(ui.is_fatal());
        assert_eq!(ui.input_at(GreeterInput::Char('a'), t0), GreeterAction::None);
        assert_eq!(ui.input_at(GreeterInput::Submit, t0), GreeterAction::None);
        assert_eq!(ui.lock.error_text(t0).as_deref(), Some("GREETD_SOCK is not set"));
        assert_eq!(ui.greetd_event_at(GreetdEvent::Authenticated, t0), GreeterAction::None);
        // the footer still reboots (two presses)
        let mut scene = vello::Scene::new();
        let mut text = Text::new();
        ui.draw(&mut scene, &mut text, size, 1.0, t0);
        assert_eq!(ui.lock.middle(size, Spot::Field), None, "nothing to type on");
        let (x, y) = ui.lock.middle(size, Spot::Button(Button::Reboot)).unwrap();
        let p = LockPointer::Press { x, y };
        assert_eq!(ui.pointer_at(p, size, t0), GreeterAction::Redraw);
        assert_eq!(ui.pointer_at(p, size, t0), GreeterAction::Power(PowerAction::Reboot));
    }

    #[test]
    fn pointer_focuses_fields_and_cycles_sessions() {
        let t0 = Instant::now();
        let size = (1920.0, 1080.0);
        let mut ui = GreeterUi::new(ThemeName::Lumen, vec!["niri".into(), "sway".into()], Some("ivy".into()));
        let mut scene = vello::Scene::new();
        let mut text = Text::new();
        ui.draw(&mut scene, &mut text, size, 1.0, t0);
        assert_eq!(ui.focus(), Focus::Prompt);
        let (x, y) = ui.lock.middle(size, Spot::Name).unwrap();
        assert_eq!(ui.pointer_at(LockPointer::Press { x, y }, size, t0), GreeterAction::Redraw);
        assert_eq!(ui.focus(), Focus::Name);
        let (x, y) = ui.lock.middle(size, Spot::Field).unwrap();
        ui.pointer_at(LockPointer::Press { x, y }, size, t0);
        assert_eq!(ui.focus(), Focus::Prompt);
        let (x, y) = ui.lock.middle(size, Spot::Session).expect("two sessions: selectable");
        ui.pointer_at(LockPointer::Press { x, y }, size, t0);
        assert_eq!(ui.session_name(), "sway");
        // a single session is not shown
        let mut one = ui_with(Some("ivy"));
        one.draw(&mut scene, &mut text, size, 1.0, t0);
        assert_eq!(one.lock.middle(size, Spot::Session), None);
    }

    fn ui_with(user: Option<&str>) -> GreeterUi {
        GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], user.map(String::from))
    }

    #[test]
    fn select_all_replaces_the_field() {
        let mut ui = ui();
        typed(&mut ui, "abc");
        ui.input(GreeterInput::SelectAll);
        ui.input(GreeterInput::Char('z'));
        assert_eq!(ui.user(), "z");
        ui.input(GreeterInput::SelectAll);
        ui.input(GreeterInput::Backspace);
        assert_eq!(ui.user(), "");
    }

    #[test]
    fn name_length_is_capped() {
        let mut ui = ui();
        for _ in 0..200 {
            ui.input(GreeterInput::Char('a'));
        }
        assert_eq!(ui.user().chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn checking_moves_and_wakeups_follow_the_caret() {
        let t0 = Instant::now();
        let mut ui = GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], Some("jo".into()));
        ui.set_clock(Some(chrono::NaiveDate::from_ymd_opt(2026, 11, 13).unwrap().and_hms_opt(14, 51, 0).unwrap()));
        ui.input_at(GreeterInput::Char('a'), t0);
        assert_eq!(ui.next_wakeup(t0), Some(t0 + crate::CARET_HALF_PERIOD));
        ui.input_at(GreeterInput::Submit, t0);
        assert!(ui.animating_at(t0), "the band slides along the line");
        ui.set_pending_len_for_tests(3);
        assert_eq!(ui.shown_len(), 3);
    }

    // ── face sign-in ─────────────────────────────────────────────────────────

    const NOTICE: &str = "Attempting facial authentication";

    fn say(ui: &mut GreeterUi, text: &str, now: Instant) {
        ui.greetd_event_at(GreetdEvent::Message { error: false, text: text.into() }, now);
    }

    /// Booted, scanning for ivan, the camera is on.
    fn scanning(t0: Instant) -> GreeterUi {
        let mut ui = ui_with(Some("ivan"));
        assert_eq!(ui.enable_face(false, t0), GreeterAction::Scan("ivan".into()));
        assert!(!ui.face.camera(), "not before howdy says so");
        say(&mut ui, NOTICE, t0);
        assert!(ui.face.camera());
        assert_eq!(ui.face(), FaceState::Scanning);
        ui
    }

    #[test]
    fn without_a_camera_nothing_scans() {
        let t0 = Instant::now();
        let mut ui = ui_with(Some("ivan"));
        assert_eq!(ui.any_key(t0), GreeterAction::None);
        assert_eq!(ui.input_at(GreeterInput::Submit, t0), GreeterAction::CreateSession("ivan".into()));
        assert_eq!(ui.face(), FaceState::Off);
    }

    #[test]
    fn a_recognised_face_signs_in_after_the_line_opened() {
        let t0 = Instant::now();
        let ms = |v| t0 + Duration::from_millis(v);
        let mut ui = scanning(t0);
        say(&mut ui, "Identified face as ivan", ms(1000));
        assert_eq!(ui.lock.info, None, "howdy's chatter is not shown");
        ui.greetd_event_at(GreetdEvent::Authenticated, ms(1000));
        assert_eq!(ui.face(), FaceState::Recognized);
        assert!(!ui.face.camera());
        assert_eq!(ui.lock.content_alpha(ms(1600)), 1.0, "the open line stays 680 ms");
        assert!(ui.lock.content_alpha(ms(1800)) < 1.0);
        assert_eq!(ui.take_start(ms(1900)), None);
        assert_eq!(ui.take_start(ms(1980)), Some(0));
    }

    #[test]
    fn a_miss_waits_for_the_password_and_never_scans_again_by_itself() {
        let t0 = Instant::now();
        let mut ui = scanning(t0);
        typed(&mut ui, "hun");
        say(&mut ui, "Failure, timeout reached", t0);
        assert_eq!(prompt(&mut ui, PromptKind::Secret, "Password:", t0), GreeterAction::Redraw);
        assert_eq!(ui.face(), FaceState::Missed);
        assert!(!ui.face.camera());
        assert_eq!(ui.answer_len(), 3, "typing over the scan is kept");
        typed(&mut ui, "ter2");
        let GreeterAction::Answer(pw) = ui.input_at(GreeterInput::Submit, t0) else { panic!() };
        assert_eq!(pw.as_str(), "hunter2");
        ui.greetd_event_at(GreetdEvent::Failed { auth: true, text: String::new() }, t0);
        assert_eq!(ui.face(), FaceState::Off);
        typed(&mut ui, "again");
        assert_eq!(ui.input_at(GreeterInput::Submit, t0), GreeterAction::CreateSession("ivan".into()), "no camera for a retry");
    }

    #[test]
    fn enter_during_a_scan_is_held_then_sent() {
        let t0 = Instant::now();
        let mut ui = scanning(t0);
        assert_eq!(ui.input_at(GreeterInput::Submit, t0), GreeterAction::Redraw);
        assert!(!ui.held(), "nothing to hold");
        typed(&mut ui, "hunter2");
        ui.input_at(GreeterInput::Submit, t0);
        assert!(ui.held());
        assert_eq!(ui.shown_len(), 7);
        typed(&mut ui, "3");
        assert!(!ui.held(), "editing takes it back");
        ui.input_at(GreeterInput::Submit, t0);
        let GreeterAction::Answer(pw) = prompt(&mut ui, PromptKind::Secret, "Password:", t0) else { panic!() };
        assert_eq!(pw.as_str(), "hunter23");
        assert_eq!(ui.face(), FaceState::Off, "nothing about the face while the password is checked");
    }

    #[test]
    fn a_password_typed_during_a_scan_never_lands_in_a_visible_field() {
        let t0 = Instant::now();
        for enter in [false, true] {
            let mut ui = scanning(t0);
            typed(&mut ui, "hunter2");
            if enter {
                ui.input_at(GreeterInput::Submit, t0);
            }
            assert_eq!(prompt(&mut ui, PromptKind::Visible, "Code:", t0), GreeterAction::Redraw);
            assert_eq!(ui.answer_text(), "");
        }
    }

    #[test]
    fn a_late_success_for_the_old_name_does_not_sign_in() {
        let t0 = Instant::now();
        let mut ui = scanning(t0);
        ui.input_at(GreeterInput::Tab, t0);
        assert_eq!(ui.face(), FaceState::Scanning, "looking at the name does not stop it");
        assert_eq!(ui.input_at(GreeterInput::Char('x'), t0), GreeterAction::Cancel);
        assert_eq!(ui.face(), FaceState::Off);
        assert!(ui.face.camera(), "greetd cannot stop howdy: the lamp says so");
        // the new name is scanned when the field is left, before the old scan ended
        assert_eq!(ui.input_at(GreeterInput::Tab, t0), GreeterAction::Scan("ivanx".into()));
        ui.greetd_event_at(GreetdEvent::Authenticated, t0);
        assert!(!ui.is_authenticated(), "that was ivan's face");
        assert!(!ui.face.camera());
        ui.greetd_event_at(GreetdEvent::Cancelled, t0);
        assert_eq!(ui.face(), FaceState::Scanning);
        say(&mut ui, NOTICE, t0);
        ui.greetd_event_at(GreetdEvent::Authenticated, t0);
        assert!(ui.is_authenticated());
    }

    #[test]
    fn a_late_prompt_for_the_old_name_gets_no_password() {
        let t0 = Instant::now();
        let mut ui = scanning(t0);
        ui.input_at(GreeterInput::Tab, t0);
        ui.input_at(GreeterInput::ClearLine, t0);
        typed(&mut ui, "root");
        ui.input_at(GreeterInput::Tab, t0);
        typed(&mut ui, "toor");
        ui.input_at(GreeterInput::Submit, t0);
        assert_eq!(prompt(&mut ui, PromptKind::Secret, "Password:", t0), GreeterAction::Redraw, "ivan's prompt");
        assert_eq!(ui.answer_len(), 4);
        ui.greetd_event_at(GreetdEvent::Cancelled, t0);
        assert!(matches!(prompt(&mut ui, PromptKind::Secret, "Password:", t0), GreeterAction::Answer(_)));
    }

    #[test]
    fn after_a_log_out_a_key_starts_the_scan_and_is_typed() {
        let t0 = Instant::now();
        let mut ui = ui_with(Some("ivan"));
        assert_eq!(ui.enable_face(true, t0), GreeterAction::Redraw);
        assert_eq!(ui.face(), FaceState::Waiting);
        assert_eq!(ui.any_key(t0), GreeterAction::Scan("ivan".into()));
        ui.input_at(GreeterInput::Char('h'), t0);
        assert_eq!(ui.answer_len(), 1);
        assert_eq!(ui.any_key(t0), GreeterAction::None, "once");
    }

    #[test]
    fn unavailable_says_why() {
        let t0 = Instant::now();
        let mut ui = ui_with(Some("ivan"));
        ui.enable_face(false, t0);
        ui.face_unavailable(FaceReason::NoModel);
        assert_eq!(ui.face(), FaceState::Unavailable(FaceReason::NoModel));
        typed(&mut ui, "pw");
        assert_eq!(ui.input_at(GreeterInput::Submit, t0), GreeterAction::CreateSession("ivan".into()));
        // the camera is busy: the notice, then howdy's error
        let mut ui = scanning(t0);
        say(&mut ui, "Failure, not possible to open camera at configured path", t0);
        prompt(&mut ui, PromptKind::Secret, "Password:", t0);
        assert_eq!(ui.face(), FaceState::Unavailable(FaceReason::Camera));
        // howdy left without a word
        let mut ui = ui_with(Some("ivan"));
        ui.enable_face(false, t0);
        prompt(&mut ui, PromptKind::Secret, "Password:", t0);
        assert_eq!(ui.face(), FaceState::Unavailable(FaceReason::Camera));
    }

    #[test]
    fn a_click_on_the_words_scans_again() {
        let t0 = Instant::now();
        let size = (1920.0, 1080.0);
        let mut ui = scanning(t0);
        prompt(&mut ui, PromptKind::Secret, "Password:", t0);
        let (mut scene, mut text) = (vello::Scene::new(), Text::new());
        ui.draw(&mut scene, &mut text, size, 1.0, t0);
        let (x, y) = ui.lock.middle(size, Spot::Say).expect("Not recognized. …");
        let p = LockPointer::Press { x, y };
        assert_eq!(ui.pointer_at(p, size, t0), GreeterAction::Scan("ivan".into()));
        assert_eq!(ui.pointer_at(p, size, t0), GreeterAction::Redraw, "already looking");
        let mut plain = ui_with(Some("ivan"));
        plain.lock.message = Some("Account expired".into());
        plain.draw(&mut scene, &mut text, size, 1.0, t0);
        assert!(plain.lock.middle(size, Spot::Say).is_some());
        assert_eq!(plain.pointer_at(p, size, t0), GreeterAction::None, "just words without a camera");
    }

    #[test]
    fn escape_after_a_miss_scans_again() {
        let t0 = Instant::now();
        let mut ui = scanning(t0);
        assert_eq!(ui.input_at(GreeterInput::Escape, t0), GreeterAction::Redraw, "the scan goes on");
        assert_eq!(ui.focus(), Focus::Prompt);
        prompt(&mut ui, PromptKind::Secret, "Password:", t0);
        assert_eq!(ui.face(), FaceState::Missed);
        typed(&mut ui, "x");
        assert_eq!(ui.input_at(GreeterInput::Escape, t0), GreeterAction::Cancel, "something typed: it is cleared as before");
        let mut ui = scanning(t0);
        prompt(&mut ui, PromptKind::Secret, "Password:", t0);
        assert_eq!(ui.input_at(GreeterInput::Escape, t0), GreeterAction::Scan("ivan".into()));
        assert_eq!(ui.face(), FaceState::Scanning);
        // without a saved face looking again is no use: Escape goes on to the name
        ui.face_unavailable(FaceReason::NoModel);
        assert_eq!(ui.input_at(GreeterInput::Escape, t0), GreeterAction::Redraw);
        assert_eq!(ui.focus(), Focus::Name);
    }

    #[test]
    fn an_unknown_user_scans_once_the_name_is_given() {
        let t0 = Instant::now();
        let mut ui = ui();
        assert_eq!(ui.enable_face(false, t0), GreeterAction::None);
        typed(&mut ui, "ivan");
        assert_eq!(ui.input_at(GreeterInput::Submit, t0), GreeterAction::Scan("ivan".into()));
        assert_eq!(ui.focus(), Focus::Prompt);
    }

    #[test]
    fn the_arrow_submits() {
        let t0 = Instant::now();
        let size = (1920.0, 1080.0);
        let mut ui = ui_with(Some("ivan"));
        typed(&mut ui, "pw");
        ui.draw(&mut vello::Scene::new(), &mut Text::new(), size, 1.0, t0);
        let (x, y) = ui.lock.middle(size, Spot::Submit).unwrap();
        let p = LockPointer::Press { x, y };
        assert_eq!(ui.pointer_at(p, size, t0), GreeterAction::CreateSession("ivan".into()));
    }
}
