use std::{
    io::{BufRead, BufReader, ErrorKind, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

use crate::{IpcError, Request, Response, socket_path};

/// Blocking client (std only — usable from the CLI without any runtime).
pub struct Client {
    path: PathBuf,
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Client {
    /// Per-request read/write timeout. The shell answers from its main thread; anything
    /// slower than this is a hung shell.
    pub const TIMEOUT: Duration = Duration::from_secs(5);

    /// Connect to [`socket_path`].
    pub fn connect() -> Result<Self, IpcError> {
        Self::connect_to(socket_path())
    }

    pub fn connect_to(path: impl AsRef<Path>) -> Result<Self, IpcError> {
        let path = path.as_ref().to_path_buf();
        let stream = match UnixStream::connect(&path) {
            Ok(s) => s,
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {
                return Err(IpcError::NotRunning(path));
            }
            Err(e) => return Err(e.into()),
        };
        stream.set_read_timeout(Some(Self::TIMEOUT))?;
        stream.set_write_timeout(Some(Self::TIMEOUT))?;
        let writer = stream.try_clone()?;
        Ok(Self { path, reader: BufReader::new(stream), writer })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Send one request and wait for its response. [`Response::Error`] is returned as
    /// `Ok(Response::Error(..))`; use [`Response::into_result`] to turn it into an error.
    pub fn request(&mut self, req: &Request) -> Result<Response, IpcError> {
        let mut line = serde_json::to_string(req)?;
        line.push('\n');
        self.writer.write_all(line.as_bytes())?;
        self.writer.flush()?;
        let mut buf = String::new();
        if self.reader.read_line(&mut buf)? == 0 {
            return Err(IpcError::Closed);
        }
        Ok(serde_json::from_str(buf.trim_end())?)
    }
}

/// One-shot: connect, send, read, disconnect.
pub fn request(req: &Request) -> Result<Response, IpcError> {
    Client::connect()?.request(req)
}
