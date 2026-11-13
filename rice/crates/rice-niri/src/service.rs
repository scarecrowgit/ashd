use std::{path::PathBuf, rc::Rc, time::Duration};

use async_channel::{Receiver, Sender};
use futures_lite::{AsyncBufReadExt, AsyncWriteExt, StreamExt, io::BufReader};
use niri_ipc::{Action, Event, Reply, Request, Response};
use smol::{LocalExecutor, Timer, net::unix::UnixStream};

use crate::{NiriError, NiriState, SOCKET_ENV};

enum Cmd {
    Request(Request, Sender<Result<Response, NiriError>>),
}

/// Cheap, cloneable handle to the `rice-niri` thread.
#[derive(Clone)]
pub struct NiriHandle {
    tx: Sender<Cmd>,
}

impl NiriHandle {
    /// Fire-and-forget action (errors are logged). Use from GPUI listeners.
    pub fn send_action(&self, action: Action) {
        let (tx, rx) = async_channel::bounded(1);
        let name = format!("{action:?}");
        if self.tx.try_send(Cmd::Request(Request::Action(action), tx)).is_err() {
            tracing::warn!("niri action {name}: rice-niri thread is gone");
            return;
        }
        smol::spawn(async move {
            if let Ok(Err(e)) = rx.recv().await {
                tracing::warn!("niri action {name}: {e}");
            }
        })
        .detach();
    }

    /// Run an action and wait for niri's answer.
    pub async fn action(&self, action: Action) -> Result<(), NiriError> {
        match self.request(Request::Action(action)).await? {
            Response::Handled => Ok(()),
            other => Err(NiriError::Unexpected(Box::new(other))),
        }
    }

    /// Any niri request (`Request::Outputs`, `Request::FocusedOutput`, …).
    pub async fn request(&self, request: Request) -> Result<Response, NiriError> {
        let (tx, rx) = async_channel::bounded(1);
        self.tx.send(Cmd::Request(request, tx)).await.map_err(|_| NiriError::Gone)?;
        rx.recv().await.map_err(|_| NiriError::Gone)?
    }

    /// A handle whose thread does not exist: every call fails with `NiriError::Gone`.
    /// For tests and for running panels without a compositor.
    pub fn disconnected() -> Self {
        let (tx, _rx) = async_channel::bounded(1);
        Self { tx }
    }
}

/// Start following niri at `$NIRI_SOCKET`. Never fails: without a socket (or while niri
/// is down) the published state has `connected == false` and the thread keeps retrying.
///
/// The receiver yields the latest full [`NiriState`] (bounded(1) + `force_send`: a
/// slow consumer only ever sees the newest snapshot).
pub fn start() -> (NiriHandle, Receiver<NiriState>) {
    start_with(std::env::var_os(SOCKET_ENV).map(PathBuf::from))
}

pub fn start_with(socket: Option<PathBuf>) -> (NiriHandle, Receiver<NiriState>) {
    let (cmd_tx, cmd_rx) = async_channel::unbounded::<Cmd>();
    let (state_tx, state_rx) = async_channel::bounded::<NiriState>(1);
    std::thread::Builder::new()
        .name("rice-niri".into())
        .spawn(move || {
            let ex = Rc::new(LocalExecutor::new());
            let socket = Rc::new(socket);
            ex.spawn(command_loop(socket.clone(), cmd_rx)).detach();
            smol::block_on(ex.run(event_loop(socket, state_tx)));
        })
        .expect("spawn rice-niri thread");
    (NiriHandle { tx: cmd_tx }, state_rx)
}

async fn command_loop(socket: Rc<Option<PathBuf>>, rx: Receiver<Cmd>) {
    while let Ok(Cmd::Request(req, reply)) = rx.recv().await {
        let res = match socket.as_ref() {
            Some(path) => oneshot(path, &req).await,
            None => Err(NiriError::NoSocket),
        };
        let _ = reply.try_send(res);
    }
}

/// One request on a fresh connection.
pub(crate) async fn oneshot(path: &PathBuf, req: &Request) -> Result<Response, NiriError> {
    let stream = UnixStream::connect(path).await?;
    let mut writer = stream.clone();
    let mut line = serde_json::to_string(req)?;
    line.push('\n');
    writer.write_all(line.as_bytes()).await?;
    writer.flush().await?;
    let mut buf = String::new();
    BufReader::new(stream).read_line(&mut buf).await?;
    let reply: Reply = serde_json::from_str(&buf)?;
    reply.map_err(NiriError::Niri)
}

async fn refresh_outputs(path: &PathBuf, state: &mut NiriState) {
    match oneshot(path, &Request::Outputs).await {
        Ok(Response::Outputs(outputs)) => state.outputs = outputs.into_iter().collect(),
        Ok(other) => tracing::warn!("niri outputs: unexpected {other:?}"),
        Err(e) => tracing::warn!("niri outputs: {e}"),
    }
}

fn publish(tx: &Sender<NiriState>, state: &NiriState) {
    // force_send replaces the queued snapshot if the consumer has not taken it yet.
    let _ = tx.force_send(state.clone());
}

async fn event_loop(socket: Rc<Option<PathBuf>>, tx: Sender<NiriState>) {
    let mut state = NiriState::default();
    publish(&tx, &state);
    let Some(path) = socket.as_ref().clone() else {
        tracing::warn!("{SOCKET_ENV} is not set: niri state stays disconnected");
        return;
    };
    let mut backoff = Duration::from_millis(250);
    loop {
        match follow(&path, &mut state, &tx).await {
            Ok(()) => tracing::info!("niri event stream closed"),
            Err(e) => tracing::warn!("niri event stream: {e}"),
        }
        if tx.is_closed() {
            return;
        }
        if state.connected {
            backoff = Duration::from_millis(250);
        }
        state.connected = false;
        publish(&tx, &state);
        Timer::after(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(5));
    }
}

async fn follow(path: &PathBuf, state: &mut NiriState, tx: &Sender<NiriState>) -> Result<(), NiriError> {
    let stream = UnixStream::connect(path).await?;
    let mut writer = stream.clone();
    let mut line = serde_json::to_string(&Request::EventStream)?;
    line.push('\n');
    writer.write_all(line.as_bytes()).await?;
    writer.flush().await?;
    let mut lines = BufReader::new(stream).lines();
    let first = lines.next().await.ok_or(NiriError::Gone)??;
    let reply: Reply = serde_json::from_str(&first)?;
    reply.map_err(NiriError::Niri)?;

    *state = NiriState { connected: true, ..NiriState::default() };
    refresh_outputs(path, state).await;
    publish(tx, state);
    while let Some(line) = lines.next().await {
        let line = line?;
        let event: Event = match serde_json::from_str(&line) {
            Ok(e) => e,
            Err(e) => {
                // A newer niri may send events this niri-ipc copy does not know yet.
                tracing::debug!("niri: skipping unknown event ({e}): {line}");
                continue;
            }
        };
        if state.apply(event) {
            refresh_outputs(path, state).await;
        }
        publish(tx, state);
    }
    Ok(())
}
