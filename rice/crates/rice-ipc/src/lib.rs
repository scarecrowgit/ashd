//! The `rice` CLI ↔ `rice-shell` protocol.
//!
//! Transport: a Unix stream socket at [`socket_path`] (`$RICE_SOCKET`, else
//! `$XDG_RUNTIME_DIR/rice/shell.sock`). Framing: newline-delimited JSON. The client
//! writes one [`Request`] per line; the server answers each with exactly one
//! [`Response`] line, in order. A connection may carry any number of requests.
//!
//! ```text
//! → {"osd":{"volume":{"step":5}}}
//! ← "ok"
//! → "ping"
//! ← {"pong":{"version":"0.1.0","protocol":1,"pid":4242}}
//! ```
//!
//! Client side: [`Client`] (blocking, std only) or the one-shot [`request`].
//! Server side: [`Server::bind`] + [`Server::run`] forwards every request as an
//! [`Incoming`] over an `async_channel`; the receiver (rice-shell-core, on the GPUI main
//! thread) answers with [`Incoming::respond`].

mod client;
mod server;

use std::path::PathBuf;

pub use client::{Client, request};
use rice_tokens::ThemeName;
use serde::{Deserialize, Serialize};
pub use server::{Incoming, Server};

/// Bumped on any incompatible change to [`Request`] / [`Response`].
pub const PROTOCOL_VERSION: u32 = 1;

/// Env var overriding the socket path (tests, nested sessions).
pub const SOCKET_ENV: &str = "RICE_SOCKET";

/// `$RICE_SOCKET`, else `$XDG_RUNTIME_DIR/rice/shell.sock`, else `/tmp/rice-$UID/shell.sock`.
pub fn socket_path() -> PathBuf {
    if let Some(p) = std::env::var_os(SOCKET_ENV) {
        return PathBuf::from(p);
    }
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) => PathBuf::from(dir).join("rice").join("shell.sock"),
        None => {
            let uid = rustix::process::getuid().as_raw();
            PathBuf::from(format!("/tmp/rice-{uid}")).join("shell.sock")
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    /// No shell is listening (socket missing or connection refused).
    #[error("rice-shell is not running (no listener on {0})")]
    NotRunning(PathBuf),
    #[error("ipc i/o: {0}")]
    Io(#[from] std::io::Error),
    #[error("ipc protocol: {0}")]
    Protocol(#[from] serde_json::Error),
    #[error("rice-shell closed the connection without answering")]
    Closed,
    /// The shell answered with [`Response::Error`].
    #[error("rice-shell: {0}")]
    Remote(String),
}

// ── requests ──────────────────────────────────────────────────────────────────

/// What to do with a toggleable panel. The CLI default is `Toggle`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum PanelOp {
    #[default]
    Toggle,
    Open,
    Close,
}

/// Launcher prefix modes (det-04): `=` calc, `/` files, `>` run, `:` emoji, `!` web.
/// `None` in [`Request::Launcher`] means apps.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum LauncherMode {
    Calc,
    Files,
    Run,
    Emoji,
    Web,
}

impl LauncherMode {
    /// The query prefix that selects this mode in the launcher input.
    pub fn prefix(self) -> char {
        match self {
            Self::Calc => '=',
            Self::Files => '/',
            Self::Run => '>',
            Self::Emoji => ':',
            Self::Web => '!',
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum VolumeChange {
    /// Relative change in percent points (`+5`, `-5`).
    Step(i32),
    /// Toggle mute of the default sink.
    Mute,
}

/// Change a value *and* show the OSD (bottom-centre, 1.2 s). Sent by keybinds.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum OsdRequest {
    Volume(VolumeChange),
    /// Toggle mute of the default source.
    MicMute,
    /// Relative backlight change in percent points.
    Brightness(i32),
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ScratchOp {
    Hide,
    Show,
    Toggle,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum CanvasOp {
    /// Switch the focused workspace between Scroll and Canvas mode.
    Toggle,
    ZoomIn,
    ZoomOut,
    Fit,
    Home,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeRequest {
    /// → [`Response::Theme`] with the shell's current theme.
    Get,
    /// Switch the shell's surfaces (300 ms crossfade). Persisting the choice and writing
    /// the generated theme files is the CLI's job (`rice theme set` does both).
    Set(ThemeName),
    /// Next theme in [`ThemeName::ALL`] order; → [`Response::Theme`] with the new one.
    Cycle,
}

/// Everything the CLI can ask the shell. Panel requests are routed to the panel that
/// claims them (ARCHITECTURE.md "Requests"); unclaimed ones get [`Response::Error`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Request {
    /// → [`Response::Pong`].
    Ping,
    /// → [`Response::Status`]. Introspection for tests / `cargo xtask`.
    Status,
    /// Close the open modal/popup, if any.
    Dismiss,
    /// Quit the shell (all surfaces).
    Quit,

    Launcher {
        #[serde(default)]
        op: PanelOp,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<LauncherMode>,
    },
    Clipboard {
        #[serde(default)]
        op: PanelOp,
    },
    /// Notification centre.
    Notifications {
        #[serde(default)]
        op: PanelOp,
    },
    QuickSettings {
        #[serde(default)]
        op: PanelOp,
    },
    /// Session / power menu.
    Session {
        #[serde(default)]
        op: PanelOp,
    },
    Cheatsheet {
        #[serde(default)]
        op: PanelOp,
    },
    Osd(OsdRequest),
    Scratch(ScratchOp),
    Canvas(CanvasOp),
    Theme(ThemeRequest),
    /// Lock the session now (the shell spawns `rice-lock`).
    Lock,
}

impl Request {
    /// Stable short name for logs and errors (`quick-settings`).
    pub fn name(&self) -> &'static str {
        match self {
            Self::Ping => "ping",
            Self::Status => "status",
            Self::Dismiss => "dismiss",
            Self::Quit => "quit",
            Self::Launcher { .. } => "launcher",
            Self::Clipboard { .. } => "clipboard",
            Self::Notifications { .. } => "notifications",
            Self::QuickSettings { .. } => "quick-settings",
            Self::Session { .. } => "session",
            Self::Cheatsheet { .. } => "cheatsheet",
            Self::Osd(_) => "osd",
            Self::Scratch(_) => "scratch",
            Self::Canvas(_) => "canvas",
            Self::Theme(_) => "theme",
            Self::Lock => "lock",
        }
    }
}

// ── responses ─────────────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Response {
    Ok,
    Pong { version: String, protocol: u32, pid: u32 },
    Theme(ThemeName),
    Status(ShellStatus),
    Error(String),
}

impl Response {
    pub fn error(msg: impl Into<String>) -> Self {
        Self::Error(msg.into())
    }

    /// `Err(IpcError::Remote)` for [`Response::Error`], `Ok(self)` otherwise.
    pub fn into_result(self) -> Result<Response, IpcError> {
        match self {
            Self::Error(e) => Err(IpcError::Remote(e)),
            other => Ok(other),
        }
    }
}

/// Snapshot of the shell for tests / `rice status`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct ShellStatus {
    pub version: String,
    pub theme: ThemeName,
    pub niri_connected: bool,
    /// Open modal panel id (`launcher`, `quick-settings`, …), if any.
    pub modal: Option<String>,
    pub surfaces: Vec<SurfaceStatus>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SurfaceStatus {
    /// `rail` | `bar` | `scratchpad` | `overlay-passive` | `overlay-modal`.
    pub kind: String,
    /// niri output name (`DP-1`) when known, else the GPUI display id.
    pub output: String,
    pub width: f32,
    pub height: f32,
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn wire_format_is_stable() {
        let cases: Vec<(Request, &str)> = vec![
            (Request::Ping, r#""ping""#),
            (Request::Osd(OsdRequest::Volume(VolumeChange::Step(5))), r#"{"osd":{"volume":{"step":5}}}"#),
            (Request::Osd(OsdRequest::MicMute), r#"{"osd":"mic-mute"}"#),
            (
                Request::Launcher { op: PanelOp::Toggle, mode: Some(LauncherMode::Calc) },
                r#"{"launcher":{"op":"toggle","mode":"calc"}}"#,
            ),
            (Request::QuickSettings { op: PanelOp::Open }, r#"{"quick-settings":{"op":"open"}}"#),
            (Request::Theme(ThemeRequest::Set(ThemeName::Moss)), r#"{"theme":{"set":"moss"}}"#),
            (Request::Scratch(ScratchOp::Toggle), r#"{"scratch":"toggle"}"#),
            (Request::Canvas(CanvasOp::ZoomIn), r#"{"canvas":"zoom-in"}"#),
        ];
        for (req, json) in cases {
            assert_eq!(serde_json::to_string(&req).unwrap(), json);
            assert_eq!(serde_json::from_str::<Request>(json).unwrap(), req);
        }
        // `op` defaults to toggle.
        assert_eq!(
            serde_json::from_str::<Request>(r#"{"launcher":{}}"#).unwrap(),
            Request::Launcher { op: PanelOp::Toggle, mode: None }
        );
        assert_eq!(serde_json::to_string(&Response::Ok).unwrap(), r#""ok""#);
        assert_eq!(serde_json::to_string(&Response::error("x")).unwrap(), r#"{"error":"x"}"#);
    }
}
