use std::{
    fs, io,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
};

use async_channel::Sender;
use futures_lite::{AsyncBufReadExt, AsyncWriteExt, io::BufReader};
use smol::Async;

use crate::{Request, Response, socket_path};

/// One request from a client, waiting for its answer.
///
/// Dropping it without calling [`Incoming::respond`] answers the client with
/// `Response::Error("dropped")`, so a panel that forgets to answer never hangs the CLI.
#[derive(Debug)]
pub struct Incoming {
    pub request: Request,
    reply: Sender<Response>,
}

impl Incoming {
    pub fn respond(self, response: Response) {
        let _ = self.reply.try_send(response);
    }
}

/// The listening socket. Bind it early (fail fast if another shell runs), then drive
/// [`Server::run`] on any executor: `cx.background_spawn(server.run(tx))` in the shell.
pub struct Server {
    listener: Async<UnixListener>,
    path: PathBuf,
}

impl Server {
    /// Bind [`socket_path`].
    pub fn bind_default() -> io::Result<Self> {
        Self::bind(socket_path())
    }

    /// Bind `path`, creating its parent directory (mode 0700). A stale socket file (no
    /// listener) is replaced; a live one is `AddrInUse` — another shell is running.
    pub fn bind(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
        if path.exists() {
            if UnixStream::connect(&path).is_ok() {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    format!("{} is served by another rice-shell", path.display()),
                ));
            }
            fs::remove_file(&path)?;
        }
        let listener = Async::new(UnixListener::bind(&path)?)?;
        Ok(Self { listener, path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Accept connections forever, forwarding each request to `tx`. Connections are
    /// handled concurrently on smol's global executor. Returns when `tx` is closed.
    pub async fn run(self, tx: Sender<Incoming>) {
        loop {
            if tx.is_closed() {
                return;
            }
            match self.listener.accept().await {
                Ok((stream, _)) => {
                    let tx = tx.clone();
                    smol::spawn(async move {
                        if let Err(e) = handle(stream, tx).await {
                            tracing::debug!("ipc connection: {e}");
                        }
                    })
                    .detach();
                }
                Err(e) => {
                    tracing::warn!("ipc accept: {e}");
                    smol::Timer::after(std::time::Duration::from_millis(100)).await;
                }
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

async fn handle(stream: Async<UnixStream>, tx: Sender<Incoming>) -> io::Result<()> {
    let mut writer = stream.clone()?;
    let mut lines = BufReader::new(stream).lines();
    use futures_lite::StreamExt as _;
    while let Some(line) = lines.next().await {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Request>(&line) {
            Err(e) => Response::error(format!("bad request: {e}")),
            Ok(request) => {
                let (reply, rx) = async_channel::bounded(1);
                if tx.send(Incoming { request, reply }).await.is_err() {
                    Response::error("rice-shell is shutting down")
                } else {
                    rx.recv().await.unwrap_or_else(|_| Response::error("request dropped by the shell"))
                }
            }
        };
        let mut out = serde_json::to_string(&response).map_err(io::Error::other)?;
        out.push('\n');
        writer.write_all(out.as_bytes()).await?;
        writer.flush().await?;
    }
    Ok(())
}

trait AsyncCloneExt: Sized {
    fn clone(&self) -> io::Result<Self>;
}

impl AsyncCloneExt for Async<UnixStream> {
    fn clone(&self) -> io::Result<Self> {
        Async::new(self.get_ref().try_clone()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Client, IpcError, ThemeRequest};

    #[test]
    fn roundtrip_over_socket() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rice/shell.sock");
        let server = Server::bind(&path).unwrap();
        assert_eq!(
            Server::bind(&path).err().map(|e| e.kind()),
            Some(io::ErrorKind::AddrInUse),
            "second shell must not steal the socket"
        );
        let (tx, rx) = async_channel::unbounded::<Incoming>();
        smol::spawn(server.run(tx)).detach();
        // The "shell": answer pings, drop everything else.
        std::thread::spawn(move || {
            smol::block_on(async move {
                while let Ok(inc) = rx.recv().await {
                    match inc.request {
                        Request::Ping => inc.respond(Response::Pong {
                            version: "t".into(),
                            protocol: crate::PROTOCOL_VERSION,
                            pid: 1,
                        }),
                        _ => drop(inc),
                    }
                }
            })
        });

        let mut client = Client::connect_to(&path).unwrap();
        for _ in 0..3 {
            assert!(matches!(client.request(&Request::Ping).unwrap(), Response::Pong { protocol: 1, .. }));
        }
        let r = client.request(&Request::Theme(ThemeRequest::Get)).unwrap();
        assert!(matches!(r.into_result(), Err(IpcError::Remote(_))));
        assert!(matches!(
            Client::connect_to(dir.path().join("nope.sock")),
            Err(IpcError::NotRunning(_))
        ));
    }
}
