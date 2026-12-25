//! Does the service manager really keep a descriptor through a restart? Run it in a transient
//! unit (never touches logind):
//!
//! ```sh
//! systemd-run --user --unit=ashd-fdstore-probe -p FileDescriptorStoreMax=4 -p NotifyAccess=main \
//!   -p Restart=on-failure target/debug/examples/fdstore_probe [FILE]
//! systemctl --user restart ashd-fdstore-probe; journalctl --user -u ashd-fdstore-probe
//! ```
//!
//! A memory file with a text of its own goes into the store; the next process prints what it finds
//! there. When FILE exists it takes the descriptor out again instead of leaving it.

use std::{fs::File, io::Write as _, os::{fd::AsFd as _, unix::fs::FileExt as _}};

use ashd_svc_logind::fdstore::{self, FdStore};

fn main() {
    fdstore::inherit();
    let (me, store) = (std::process::id(), FdStore::from_env());
    let found = fdstore::inherited();
    let mut kept = Vec::new();
    if found.is_empty() {
        println!("{me}: the store is empty");
        let fd = rustix::fs::memfd_create("probe", rustix::fs::MemfdFlags::CLOEXEC).expect("memfd");
        let mut f = File::from(fd);
        write!(f, "written by {me}").expect("write");
        store.put("probe", f.as_fd());
        println!("{me}: stored \"probe\" with \"written by {me}\": {}", smol::block_on(store.settled()));
        kept.push(f);
    }
    for (name, fd) in found {
        let f = File::from(fd);
        let mut text = [0u8; 64];
        let n = f.read_at(&mut text, 0).expect("read");
        let inode = std::os::unix::fs::MetadataExt::ino(&f.metadata().expect("stat"));
        println!("{me}: found {name:?}, inode {inode}: \"{}\"", String::from_utf8_lossy(&text[..n]));
        kept.push(f);
    }
    if std::env::args().nth(1).is_some_and(|f| std::path::Path::new(&f).exists()) {
        store.remove("probe");
        println!("{me}: taken out: {}", smol::block_on(store.settled()));
    }
    loop {
        std::thread::park();
    }
}
