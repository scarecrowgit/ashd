//! logind: `org.freedesktop.login1` (system bus, zbus 5) — lock/unlock signals for the
//! current session, sleep preparation, and power actions. No GPUI.
//!
//! Contract (ARCHITECTURE.md "Services"): `start() -> (Handle, Receiver<LogindState>)`.
//! One-shot signals are exposed as counters (`lock_seq`, `unlock_seq`): react when the
//! value changes (the shell spawns `rice-lock` on a new `lock_seq`). Owner: quick
//! settings.
//!
//! Testing: never call the power actions from automated tests.

use async_channel::{Receiver, Sender};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogindState {
    /// Connected to login1 and the session object was found.
    pub available: bool,
    /// Session id (`$XDG_SESSION_ID` or from `GetSessionByPID`).
    pub session_id: Option<String>,
    /// `LockedHint` of the session.
    pub locked: bool,
    pub idle_hint: bool,
    /// Between `PrepareForSleep(true)` and `PrepareForSleep(false)`.
    pub preparing_for_sleep: bool,
    /// Incremented on every `Lock` signal for this session.
    pub lock_seq: u64,
    /// Incremented on every `Unlock` signal for this session.
    pub unlock_seq: u64,
    pub can_suspend: bool,
    pub can_hibernate: bool,
    pub can_reboot: bool,
    pub can_power_off: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// `Session.Lock()` — logind emits `Lock`, which the shell answers by locking.
    LockSession,
    /// `Session.SetLockedHint(bool)` — `rice-lock` reports its state.
    SetLockedHint(bool),
    Suspend,
    Hibernate,
    Reboot,
    PowerOff,
    /// `Session.Terminate()`.
    Logout,
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Command>,
}

impl Handle {
    pub fn send(&self, cmd: Command) {
        let _ = self.tx.try_send(cmd);
    }
    pub fn lock_session(&self) {
        self.send(Command::LockSession);
    }
    pub fn suspend(&self) {
        self.send(Command::Suspend);
    }
    pub fn hibernate(&self) {
        self.send(Command::Hibernate);
    }
    pub fn reboot(&self) {
        self.send(Command::Reboot);
    }
    pub fn power_off(&self) {
        self.send(Command::PowerOff);
    }
    pub fn logout(&self) {
        self.send(Command::Logout);
    }
    pub fn disconnected() -> Self {
        Self { tx: async_channel::bounded(1).0 }
    }
}

/// Spawn the `rice-svc-logind` thread.
pub fn start() -> (Handle, Receiver<LogindState>) {
    let (tx, rx) = async_channel::unbounded();
    let (state_tx, state_rx) = async_channel::bounded(1);
    std::thread::Builder::new()
        .name("rice-svc-logind".into())
        .spawn(move || smol::block_on(run(rx, state_tx)))
        .expect("spawn rice-svc-logind");
    (Handle { tx }, state_rx)
}

async fn run(_commands: Receiver<Command>, state: Sender<LogindState>) {
    // M0 stub (owner: quick settings): zbus proxies for login1.Manager/Session, watch
    // Lock/Unlock/PrepareForSleep and LockedHint, publish snapshots.
    let _ = state.force_send(LogindState::default());
}
