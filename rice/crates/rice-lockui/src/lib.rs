//! Lock / greeter UI (det-07): clock, avatar + password field, wrong-password shake
//! (`motion::SPRING_SHAKE`), caps-lock hint, session buttons. Drawn with rice-gfx
//! (vello) because ext-session-lock surfaces cannot be GPUI windows. Shared by
//! `rice-lock` and `rice-greeter`.
//!
//! Owner: lock. M0: state + input contract; draws nothing.

use std::time::Instant;

use rice_gfx::{Draw, Text, vello};
use rice_tokens::ThemeName;
use zeroize::Zeroizing;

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

/// Keyboard input already translated by the xkb state of the binary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockInput {
    Char(char),
    Backspace,
    ClearLine,
    Submit,
    Escape,
}

/// What the binary must do after an input.
#[derive(Debug, PartialEq, Eq)]
pub enum LockAction {
    None,
    Redraw,
    /// Run PAM with this password (zeroized on drop).
    Authenticate(Zeroizing<String>),
}

#[derive(Default)]
pub struct LockUi {
    pub theme: ThemeName,
    pub user: String,
    pub phase: Phase,
    pub caps_lock: bool,
    pub message: Option<String>,
    password: Zeroizing<String>,
    pub failed_at: Option<Instant>,
}

impl LockUi {
    pub fn new(theme: ThemeName, user: String) -> Self {
        Self { theme, user, ..Default::default() }
    }

    /// Characters typed (the field shows dots, never the text).
    pub fn password_len(&self) -> usize {
        self.password.chars().count()
    }

    pub fn input(&mut self, input: LockInput) -> LockAction {
        match input {
            LockInput::Char(c) => {
                self.password.push(c);
                LockAction::Redraw
            }
            LockInput::Backspace => {
                self.password.pop();
                LockAction::Redraw
            }
            LockInput::ClearLine | LockInput::Escape => {
                self.password = Zeroizing::default();
                LockAction::Redraw
            }
            LockInput::Submit if !self.password.is_empty() && self.phase != Phase::Checking => {
                self.phase = Phase::Checking;
                LockAction::Authenticate(std::mem::take(&mut self.password))
            }
            LockInput::Submit => LockAction::None,
        }
    }

    /// Result of the PAM conversation.
    pub fn auth_result(&mut self, ok: bool, message: Option<String>) {
        self.phase = if ok { Phase::Unlocked } else { Phase::Failed };
        self.failed_at = (!ok).then(Instant::now);
        self.message = message;
    }
}

impl Draw for LockUi {
    fn draw(&mut self, _scene: &mut vello::Scene, _text: &mut Text, _size: (f64, f64), _scale: f64, _now: Instant) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn submit_hands_over_and_clears_the_password() {
        let mut ui = LockUi::new(ThemeName::Ash, "me".into());
        for c in "hunter2".chars() {
            ui.input(LockInput::Char(c));
        }
        assert_eq!(ui.password_len(), 7);
        let LockAction::Authenticate(pw) = ui.input(LockInput::Submit) else { panic!() };
        assert_eq!(pw.as_str(), "hunter2");
        assert_eq!(ui.password_len(), 0);
        assert_eq!(ui.input(LockInput::Submit), LockAction::None, "no double submit while checking");
    }
}
