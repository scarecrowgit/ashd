//! systemd's file descriptor store (`FileDescriptorStoreMax=` of our unit): a copy of a descriptor
//! that the user manager holds while this process is replaced. It is what lets an inhibitor lock
//! live through a restart of the shell: logind takes a lock for given back only when the last copy
//! is closed.
//!
//! The protocol of `sd_notify(3)` and `sd_listen_fds(3)`: datagrams to `$NOTIFY_SOCKET`, a
//! descriptor attached; the stored ones come back as descriptors 3, 4, … named by
//! `$LISTEN_FDNAMES`, and stay stored until they are removed. Without a notify socket (a run by
//! hand, the test session) everything here does nothing.
//!
//! The manager drops what is stored when the unit stops for good
//! (`FileDescriptorStorePreserve=restart`, the default).

use std::{
    ffi::OsString,
    io,
    os::{
        fd::{AsFd as _, BorrowedFd, FromRawFd as _, OwnedFd, RawFd},
        unix::{ffi::OsStrExt as _, net::UnixStream},
    },
    sync::Mutex,
    time::Duration,
};

use rustix::net::{AddressFamily, SendAncillaryBuffer, SendAncillaryMessage, SendFlags, SocketAddrUnix, SocketFlags, SocketType};

/// How long the manager gets to work through what it was sent.
const BARRIER: Duration = Duration::from_secs(2);

/// The way to the store of our unit.
#[derive(Debug, Default)]
pub struct FdStore {
    socket: Option<OwnedFd>,
}

impl FdStore {
    /// `$NOTIFY_SOCKET`, when the unit has a store (`$FDSTORE`, set by systemd 254 and later).
    pub fn from_env() -> Self {
        let max = std::env::var("FDSTORE").ok().and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
        match std::env::var_os("NOTIFY_SOCKET").filter(|_| max > 0) {
            Some(path) => Self::at(&path).unwrap_or_else(|e| {
                tracing::warn!("no fd store at {}: {e}", path.display());
                Self::default()
            }),
            None => Self::default(),
        }
    }

    /// The notify socket at `path` (`@name`: an abstract one).
    pub fn at(path: &OsString) -> io::Result<Self> {
        let bytes = path.as_bytes();
        let addr = match bytes.strip_prefix(b"@") {
            Some(name) => SocketAddrUnix::new_abstract_name(name)?,
            None => SocketAddrUnix::new(bytes)?,
        };
        let socket = rustix::net::socket_with(AddressFamily::UNIX, SocketType::DGRAM, SocketFlags::CLOEXEC, None)?;
        rustix::net::connect(&socket, &addr)?;
        Ok(Self { socket: Some(socket) })
    }

    pub fn is_there(&self) -> bool {
        self.socket.is_some()
    }

    fn send(&self, text: &str, fd: Option<BorrowedFd<'_>>) -> bool {
        let Some(socket) = &self.socket else { return false };
        let fds: Vec<BorrowedFd<'_>> = fd.into_iter().collect();
        let mut space = [std::mem::MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut with = SendAncillaryBuffer::new(&mut space);
        if !fds.is_empty() {
            with.push(SendAncillaryMessage::ScmRights(&fds));
        }
        match rustix::net::sendmsg(socket, &[io::IoSlice::new(text.as_bytes())], &mut with, SendFlags::NOSIGNAL) {
            Ok(_) => true,
            Err(e) => {
                tracing::warn!("fd store: {}: {e}", text.replace('\n', " "));
                false
            }
        }
    }

    /// Keep a copy of `fd` as `name`, in the place of what was kept under it. (Should its other end
    /// go away, the manager drops the copy by itself.)
    pub fn put(&self, name: &str, fd: BorrowedFd<'_>) {
        self.remove(name);
        self.send(&format!("FDSTORE=1\nFDNAME={name}"), Some(fd));
    }

    pub fn remove(&self, name: &str) {
        self.send(&format!("FDSTOREREMOVE=1\nFDNAME={name}"), None);
    }

    /// Wait until the manager has done what it was told: it closes the end we send it when it gets
    /// there. `false`: it did not in time.
    pub async fn settled(&self) -> bool {
        if !self.is_there() {
            return true;
        }
        let Ok((ours, theirs)) = UnixStream::pair() else { return false };
        if !self.send("BARRIER=1", Some(theirs.as_fd())) {
            return false;
        }
        drop(theirs);
        let Ok(mut ours) = smol::Async::new(ours) else { return false };
        let closed = async {
            use futures_lite::AsyncReadExt as _;
            ours.read(&mut [0u8]).await.is_ok_and(|n| n == 0)
        };
        let late = async {
            smol::Timer::after(BARRIER).await;
            tracing::warn!("fd store: the service manager does not answer");
            false
        };
        smol::future::or(closed, late).await
    }
}

/// Which descriptors `$LISTEN_*` hands to process `me`: `(number, name)`.
fn listed(me: u32, pid: Option<&str>, count: Option<&str>, names: Option<&str>) -> Vec<(RawFd, String)> {
    const FIRST: RawFd = 3;
    if pid.and_then(|p| p.parse::<u32>().ok()) != Some(me) {
        return Vec::new();
    }
    let n = count.and_then(|c| c.parse::<RawFd>().ok()).filter(|n| (0..=1024).contains(n)).unwrap_or(0);
    let mut names = names.unwrap_or_default().split(':');
    (0..n).map(|i| (FIRST + i, names.next().unwrap_or_default().to_string())).collect()
}

static INHERITED: Mutex<Option<Vec<(String, OwnedFd)>>> = Mutex::new(None);

/// Take over what the store gives back to this process. Call it first thing in `main`: until then
/// a child would inherit the descriptors too, and a copy in a stray child keeps a lock for ever.
pub fn inherit() {
    let mut all = INHERITED.lock().unwrap_or_else(|e| e.into_inner());
    if all.is_some() {
        return;
    }
    let var = |k| std::env::var(k).ok();
    let listed = listed(std::process::id(), var("LISTEN_PID").as_deref(), var("LISTEN_FDS").as_deref(), var("LISTEN_FDNAMES").as_deref());
    let mut got = Vec::new();
    for (fd, name) in listed {
        // SAFETY: the service manager opened these for this process (`LISTEN_PID` is ours), nothing
        // else in it knows them, and the `None` above lets this happen only once.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        if let Err(e) = rustix::io::fcntl_setfd(&fd, rustix::io::FdFlags::CLOEXEC) {
            tracing::warn!("fd store: {name:?} came back broken: {e}");
            // not a descriptor at all: closing it would be an error as well
            std::mem::forget(fd);
            continue;
        }
        got.push((name, fd));
    }
    *all = Some(got);
}

/// What [`inherit`] took over; it is given out once.
pub fn inherited() -> Vec<(String, OwnedFd)> {
    inherit();
    INHERITED.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(std::mem::take).unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{
        os::unix::net::UnixDatagram,
        path::PathBuf,
        sync::{
            Arc, Mutex,
            atomic::{AtomicU32, Ordering},
        },
    };

    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};

    use super::*;

    /// A service manager with a store, on a socket of its own.
    pub(crate) struct Manager {
        dir: PathBuf,
        pub store: Arc<Mutex<Vec<(String, OwnedFd)>>>,
        /// The datagrams, `;` for the line ends, `+fd` where one was attached.
        pub log: Arc<Mutex<Vec<String>>>,
    }

    impl Manager {
        pub(crate) fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!("ashd-fdstore-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(&dir).unwrap();
            let socket = UnixDatagram::bind(dir.join("notify")).unwrap();
            let m = Self { dir, store: Arc::default(), log: Arc::default() };
            let (store, log) = (m.store.clone(), m.log.clone());
            std::thread::spawn(move || {
                loop {
                    let mut buf = [0u8; 4096];
                    let mut space = [std::mem::MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(4))];
                    let mut anc = RecvAncillaryBuffer::new(&mut space);
                    let Ok(got) = rustix::net::recvmsg(&socket, &mut [io::IoSliceMut::new(&mut buf)], &mut anc, RecvFlags::CMSG_CLOEXEC) else { return };
                    let fds: Vec<OwnedFd> =
                        anc.drain().filter_map(|a| if let RecvAncillaryMessage::ScmRights(f) = a { Some(f.collect::<Vec<_>>()) } else { None }).flatten().collect();
                    let text = String::from_utf8(buf[..got.bytes].to_vec()).unwrap();
                    log.lock().unwrap().push(text.replace('\n', ";") + if fds.is_empty() { "" } else { "+fd" });
                    let name = text.lines().find_map(|l| l.strip_prefix("FDNAME=")).unwrap_or("stored").to_string();
                    if text.lines().any(|l| l == "FDSTOREREMOVE=1") {
                        store.lock().unwrap().retain(|(n, _)| *n != name);
                    } else if text.lines().any(|l| l == "FDSTORE=1") {
                        store.lock().unwrap().extend(fds.into_iter().map(|f| (name.clone(), f)));
                    }
                    // (`BARRIER=1`: its descriptor is closed here)
                }
            });
            m
        }

        pub(crate) fn client(&self) -> FdStore {
            FdStore::at(&self.dir.join("notify").into_os_string()).unwrap()
        }

        pub(crate) fn names(&self) -> Vec<String> {
            self.store.lock().unwrap().iter().map(|(n, _)| n.clone()).collect()
        }

        /// The start of the next process: copies of what is stored, which stays stored.
        pub(crate) fn hand_over(&self) -> Vec<(String, OwnedFd)> {
            self.store.lock().unwrap().iter().map(|(n, f)| (n.clone(), f.try_clone().unwrap())).collect()
        }
    }

    impl Drop for Manager {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn a_descriptor_goes_with_its_name_and_comes_out_again() {
        let m = Manager::new();
        let s = m.client();
        let (mut reader, writer) = io::pipe().unwrap();
        s.put("awake-lid", writer.as_fd());
        assert!(smol::block_on(s.settled()));
        assert_eq!(*m.log.lock().unwrap(), ["FDSTOREREMOVE=1;FDNAME=awake-lid", "FDSTORE=1;FDNAME=awake-lid+fd", "BARRIER=1+fd"]);
        assert_eq!(m.names(), ["awake-lid"]);
        // It is the same pipe: ours is closed, and it is still open.
        drop(writer);
        {
            let kept = m.hand_over().remove(0).1;
            io::Write::write_all(&mut std::fs::File::from(kept), b"x").unwrap();
        }
        let mut byte = [0u8];
        assert_eq!((io::Read::read(&mut reader, &mut byte).unwrap(), byte), (1, *b"x"));
        s.remove("awake-lid");
        assert!(smol::block_on(s.settled()), "after this the manager's copy is closed");
        assert!(m.names().is_empty());
        assert_eq!(io::Read::read(&mut reader, &mut byte).unwrap(), 0, "nobody holds it any more");
    }

    #[test]
    fn a_new_one_takes_the_place_of_the_old() {
        let m = Manager::new();
        let s = m.client();
        let (_r1, w1) = io::pipe().unwrap();
        let (_r2, w2) = io::pipe().unwrap();
        s.put("awake-idle", w1.as_fd());
        s.put("awake-idle", w2.as_fd());
        smol::block_on(s.settled());
        assert_eq!(m.names(), ["awake-idle"]);
    }

    #[test]
    fn without_a_manager_nothing_happens() {
        let s = FdStore::default();
        let (_r, w) = io::pipe().unwrap();
        s.put("x", w.as_fd());
        s.remove("x");
        assert!(!s.is_there() && smol::block_on(s.settled()));
        assert!(FdStore::at(&"/nonexistent/notify".into()).is_err());
    }

    #[test]
    fn what_systemd_lists_is_for_the_process_it_names() {
        let l = |pid, n, names| listed(42, pid, n, names);
        assert_eq!(l(Some("42"), Some("2"), Some("awake-idle:awake-lid")), [(3, "awake-idle".into()), (4, "awake-lid".into())]);
        assert!(l(Some("41"), Some("2"), Some("a:b")).is_empty(), "inherited from a parent's environment");
        assert!(l(None, Some("2"), None).is_empty());
        assert_eq!(l(Some("42"), Some("2"), Some("one")), [(3, "one".into()), (4, String::new())]);
        assert!(l(Some("42"), Some("-1"), None).is_empty() && l(Some("42"), Some("junk"), None).is_empty() && l(Some("42"), None, None).is_empty());
    }
}
