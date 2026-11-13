//! Blocking (std-only) niri helpers for the CLI.

use niri_ipc::{Action, Request, Response, socket::Socket};

use crate::NiriError;

fn socket() -> Result<Socket, NiriError> {
    if std::env::var_os(crate::SOCKET_ENV).is_none() {
        return Err(NiriError::NoSocket);
    }
    Ok(Socket::connect()?)
}

/// One request on a fresh connection to `$NIRI_SOCKET`.
pub fn request(req: Request) -> Result<Response, NiriError> {
    socket()?.send(req)?.map_err(NiriError::Niri)
}

pub fn action(action: Action) -> Result<(), NiriError> {
    match request(Request::Action(action))? {
        Response::Handled => Ok(()),
        other => Err(NiriError::Unexpected(Box::new(other))),
    }
}

/// `rice app quit`: close every window whose app id equals the focused window's.
/// Returns the number of windows asked to close (0 if nothing is focused).
pub fn close_focused_app_windows() -> Result<usize, NiriError> {
    let Response::FocusedWindow(focused) = request(Request::FocusedWindow)? else {
        return Err(NiriError::Niri("unexpected reply to FocusedWindow".into()));
    };
    let Some(focused) = focused else { return Ok(0) };
    let Some(app_id) = focused.app_id.clone() else {
        action(Action::CloseWindow { id: Some(focused.id) })?;
        return Ok(1);
    };
    let Response::Windows(windows) = request(Request::Windows)? else {
        return Err(NiriError::Niri("unexpected reply to Windows".into()));
    };
    let ids: Vec<u64> =
        windows.iter().filter(|w| w.app_id.as_deref() == Some(app_id.as_str())).map(|w| w.id).collect();
    for id in &ids {
        action(Action::CloseWindow { id: Some(*id) })?;
    }
    Ok(ids.len())
}
