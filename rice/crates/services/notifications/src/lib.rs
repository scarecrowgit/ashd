//! Notifications: the `org.freedesktop.Notifications` server (spec 1.2) on the session
//! bus, via zbus 5. No GPUI.
//!
//! Contract (ARCHITECTURE.md "Services"): `start() -> (Handle, Receiver<NotificationsState>)`.
//! The toasts panel shows notifications whose `seq` is newer than what it has seen; the
//! notification centre lists `notifications`. Owner: notifications.
//!
//! Testing: only ever run the server on a private bus (the nested session starts one);
//! on the live session bus it would fight the user's notification daemon.

use std::{path::PathBuf, sync::Arc};

use async_channel::{Receiver, Sender};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    Critical,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NotificationImage {
    /// `image-path` hint / app_icon given as a file.
    Path(PathBuf),
    /// Icon theme name.
    Name(String),
    /// `image-data` hint, converted to RGBA8.
    Rgba { width: u32, height: u32, data: Arc<Vec<u8>> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub key: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    /// D-Bus notification id (replaces_id target).
    pub id: u32,
    /// Monotonic arrival counter across the session (also bumped on replace).
    pub seq: u64,
    pub app_name: String,
    pub summary: String,
    /// Body with the spec's markup subset stripped to plain text.
    pub body: String,
    pub actions: Vec<Action>,
    pub urgency: Urgency,
    pub image: Option<NotificationImage>,
    pub category: Option<String>,
    pub desktop_entry: Option<String>,
    /// Requested timeout: `None` = server default, `Some(0)` = never.
    pub expire_timeout_ms: Option<u32>,
    pub resident: bool,
    pub transient: bool,
    pub received: chrono::DateTime<chrono::Local>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NotificationsState {
    /// The bus name was acquired (false: another daemon owns it, or no session bus).
    pub available: bool,
    /// Oldest first.
    pub notifications: Vec<Notification>,
    /// Do-not-disturb: notifications are stored but `toast` should not pop.
    pub dnd: bool,
    /// Highest `seq` so far.
    pub last_seq: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseReason {
    Expired = 1,
    Dismissed = 2,
    Closed = 3,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Dismiss(u32, CloseReason),
    DismissAll,
    InvokeAction { id: u32, key: String },
    SetDnd(bool),
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Command>,
}

impl Handle {
    pub fn send(&self, cmd: Command) {
        let _ = self.tx.try_send(cmd);
    }
    /// User dismissed (emits `NotificationClosed(id, 2)`).
    pub fn dismiss(&self, id: u32) {
        self.send(Command::Dismiss(id, CloseReason::Dismissed));
    }
    /// Toast timed out (emits `NotificationClosed(id, 1)` unless resident).
    pub fn expire(&self, id: u32) {
        self.send(Command::Dismiss(id, CloseReason::Expired));
    }
    pub fn dismiss_all(&self) {
        self.send(Command::DismissAll);
    }
    /// Emits `ActionInvoked(id, key)`; the default action key is `"default"`.
    pub fn invoke_action(&self, id: u32, key: &str) {
        self.send(Command::InvokeAction { id, key: key.into() });
    }
    pub fn set_dnd(&self, on: bool) {
        self.send(Command::SetDnd(on));
    }
    pub fn disconnected() -> Self {
        Self { tx: async_channel::bounded(1).0 }
    }
}

/// Spawn the `rice-svc-notifications` thread and claim the bus name.
pub fn start() -> (Handle, Receiver<NotificationsState>) {
    let (tx, rx) = async_channel::unbounded();
    let (state_tx, state_rx) = async_channel::bounded(1);
    std::thread::Builder::new()
        .name("rice-svc-notifications".into())
        .spawn(move || smol::block_on(run(rx, state_tx)))
        .expect("spawn rice-svc-notifications");
    (Handle { tx }, state_rx)
}

async fn run(_commands: Receiver<Command>, state: Sender<NotificationsState>) {
    // M0 stub (owner: notifications): serve org.freedesktop.Notifications with zbus
    // (`#[zbus::interface]`), request the name with DoNotQueue, publish snapshots.
    let _ = state.force_send(NotificationsState::default());
}
