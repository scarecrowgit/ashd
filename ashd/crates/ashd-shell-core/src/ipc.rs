//! IPC server wiring and request dispatch.
//!
//! Order: shell-level requests (ping, status, quit, dismiss, theme, lock) are answered
//! here; everything else is offered to panels — modal singletons first, then the
//! instances on the focused display — and the first `Some(response)` wins. A few
//! requests have a shell-level fallback when no panel claims them (`scratch`).

use gpui::{App, AppContext as _, WeakEntity};
use ashd_ipc::{CaffeineOp, Incoming, Request, Response, ScratchOp, Server, ThemeRequest};

use ashd_svc_logind::Awake;

use crate::Shell;

pub(crate) fn serve(server: Server, shell: WeakEntity<Shell>, cx: &mut App) {
    tracing::info!("ipc listening on {}", server.path().display());
    let (tx, rx) = async_channel::unbounded::<Incoming>();
    cx.background_spawn(server.run(tx)).detach();
    cx.spawn(async move |cx| {
        while let Ok(incoming) = rx.recv().await {
            let response = cx.update(|cx| dispatch(&shell, &incoming.request, cx));
            incoming.respond(response);
        }
    })
    .detach();
}

/// Answer one request on the main thread. Public for tests and for panels that want to
/// re-dispatch (e.g. a bar button that behaves like `ashd launcher`).
pub fn dispatch(shell: &WeakEntity<Shell>, request: &Request, cx: &mut App) -> Response {
    let Some(shell) = shell.upgrade() else { return Response::error("shell is shutting down") };
    tracing::debug!("ipc request {}", request.name());
    let handle = crate::ShellHandle(shell.downgrade());
    let response = match request {
        Request::Ping => Response::Pong {
            version: env!("CARGO_PKG_VERSION").into(),
            protocol: ashd_ipc::PROTOCOL_VERSION,
            pid: std::process::id(),
        },
        Request::Status => handle.status(cx),
        Request::Quit => {
            handle.shutdown(cx);
            Response::Ok
        }
        Request::Dismiss => {
            handle.close_modal(cx);
            Response::Ok
        }
        Request::Theme(ThemeRequest::Get) => Response::Theme(ashd_ui::current_theme_name(cx)),
        Request::Theme(ThemeRequest::Set(name)) => {
            ashd_ui::set_theme(*name, true, cx);
            Response::Theme(*name)
        }
        Request::Theme(ThemeRequest::Cycle) => {
            let next = ashd_ui::current_theme_name(cx).next();
            ashd_ui::set_theme(next, true, cx);
            Response::Theme(next)
        }
        Request::NotificationCount => {
            let Some(s) = handle.entity() else { return Response::error("shell is shutting down") };
            let n = s.read(cx).services.notifications.state.read(cx);
            Response::NotificationCount { count: n.notifications.len() as u32, dnd: n.dnd }
        }
        Request::Caffeine(op) if *op != CaffeineOp::Show => {
            let Some(s) = handle.entity() else { return Response::error("shell is shutting down") };
            let logind = s.read(cx).services.logind.clone();
            let now = logind.state.read(cx).awake.clone();
            if let Some(mode) = awake_after(*op, now.mode) {
                logind.handle.set_awake(mode);
            }
            Response::Caffeine { on: now.mode.on(), lid: now.mode == Awake::Lid, refused: now.refused.map(|r| r.why), answered: now.answered }
        }
        Request::Lock => {
            handle.spawn(["ashd-lock"], cx);
            Response::Ok
        }
        other => offer_to_panels(&shell, other, cx).unwrap_or_else(|| fallback(&handle, other, cx)),
    };
    handle.refresh_overlays(cx);
    response
}

/// The mode a request asks for when the present one is `now`; `None`: it only asks.
fn awake_after(op: CaffeineOp, now: Awake) -> Option<Awake> {
    Some(match op {
        // (what is more than was asked for stays)
        CaffeineOp::On { lid } => now.max(if lid { Awake::Lid } else { Awake::Idle }),
        CaffeineOp::Off { lid: false } => Awake::Off,
        CaffeineOp::Off { lid: true } => now.min(Awake::Idle),
        CaffeineOp::Toggle { lid: false } => if now.on() { Awake::Off } else { Awake::Idle },
        CaffeineOp::Toggle { lid: true } => if now == Awake::Lid { Awake::Off } else { Awake::Lid },
        CaffeineOp::Status | CaffeineOp::Show => return None,
    })
}

fn offer_to_panels(shell: &gpui::Entity<Shell>, request: &Request, cx: &mut App) -> Option<Response> {
    let (modal, local) = {
        let s = shell.read(cx);
        let focused = s.focused_display(cx);
        let local: Vec<_> =
            focused.and_then(|id| s.displays.get(&id)).map(|d| d.panels.clone()).unwrap_or_default();
        (s.modal_panels.clone(), local)
    };
    modal.iter().chain(local.iter()).find_map(|p| p.on_request(request, cx))
}

fn fallback(handle: &crate::ShellHandle, request: &Request, cx: &mut App) -> Response {
    match request {
        Request::Scratch(op) => {
            let visible = handle.entity().map(|s| s.read(cx).scratch_visible).unwrap_or(false);
            // The scratchpad panel answers every op itself; this is the panel-less
            // fallback: only the surface can be shown or hidden, windows cannot.
            let want = match op {
                ScratchOp::Open => true,
                ScratchOp::Close => false,
                ScratchOp::Toggle => !visible,
                ScratchOp::Hide | ScratchOp::Show | ScratchOp::HideWindow(_) | ScratchOp::ShowWindow(_) => {
                    return Response::error("no scratchpad panel is registered; cannot hide or show windows");
                }
            };
            handle.set_scratch_visible(want, cx);
            Response::Ok
        }
        other => Response::error(format!("no panel handles `{}` yet", other.name())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_ashd_caffeine_asks_for() {
        use Awake::{Idle, Lid, Off};
        let table = |op| [Off, Idle, Lid].map(|now| awake_after(op, now).unwrap());
        assert_eq!(table(CaffeineOp::On { lid: false }), [Idle, Idle, Lid]);
        assert_eq!(table(CaffeineOp::On { lid: true }), [Lid, Lid, Lid]);
        assert_eq!(table(CaffeineOp::Off { lid: false }), [Off, Off, Off]);
        assert_eq!(table(CaffeineOp::Off { lid: true }), [Off, Idle, Idle]);
        assert_eq!(table(CaffeineOp::Toggle { lid: false }), [Idle, Off, Off]);
        assert_eq!(table(CaffeineOp::Toggle { lid: true }), [Lid, Lid, Off]);
        assert_eq!(awake_after(CaffeineOp::Status, Lid), None);
    }
}
