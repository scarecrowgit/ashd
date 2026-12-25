//! The logind service against a mock `org.freedesktop.login1` served over a private
//! peer-to-peer connection (a socketpair) — no bus, no real logind. Every mutating path
//! (power actions, lock, locked hint) is checked here against the mock's call log.

use std::{
    os::unix::net::UnixStream,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_channel::Receiver;
use ashd_svc_logind::{Awake, Command, LogindState, start_on};
use zbus::{Connection, connection::Builder, interface, object_server::SignalEmitter, zvariant::OwnedObjectPath};

type Log = Arc<Mutex<Vec<String>>>;

const SESSION: &str = "/org/freedesktop/login1/session/_333";

/// The inhibitors that are held now, in the order they were taken.
type Locks = Arc<Mutex<Vec<(usize, String)>>>;

struct Manager {
    log: Log,
    locks: Locks,
    /// `Inhibit` of this is refused.
    refuse: Option<&'static str>,
}

#[interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    fn can_suspend(&self) -> String {
        "no".into()
    }
    fn can_hibernate(&self) -> String {
        "na".into()
    }
    fn can_reboot(&self) -> String {
        "yes".into()
    }
    fn can_power_off(&self) -> String {
        "challenge".into()
    }
    fn get_session(&self, id: &str) -> zbus::fdo::Result<OwnedObjectPath> {
        assert_eq!(id, "333");
        Ok(OwnedObjectPath::try_from(SESSION).unwrap())
    }
    #[zbus(name = "ListInhibitors")]
    fn list_inhibitors(&self) -> Vec<(String, String, String, String, u32, u32)> {
        vec![("shutdown".into(), "Octium".into(), "Saving browser state".into(), "block".into(), 1000, 42)]
    }
    fn suspend(&self, interactive: bool) {
        self.log.lock().unwrap().push(format!("Suspend({interactive})"));
    }
    fn hibernate(&self, interactive: bool) {
        self.log.lock().unwrap().push(format!("Hibernate({interactive})"));
    }
    fn reboot(&self, interactive: bool) {
        self.log.lock().unwrap().push(format!("Reboot({interactive})"));
    }
    fn power_off(&self, interactive: bool) {
        self.log.lock().unwrap().push(format!("PowerOff({interactive})"));
    }
    fn inhibit(&self, what: &str, who: &str, _why: &str, mode: &str) -> zbus::fdo::Result<zbus::zvariant::OwnedFd> {
        self.log.lock().unwrap().push(format!("Inhibit({what}, {who}, {mode})"));
        if self.refuse.is_some_and(|r| what.contains(r)) {
            return Err(zbus::fdo::Error::AccessDenied("Permission denied".into()));
        }
        // Like logind: the lock is there as long as the other end is open.
        let (mut reader, writer) = std::io::pipe().unwrap();
        let id = self.log.lock().unwrap().len();
        self.locks.lock().unwrap().push((id, what.into()));
        let locks = self.locks.clone();
        std::thread::spawn(move || {
            let _ = std::io::Read::read(&mut reader, &mut [0u8]);
            locks.lock().unwrap().retain(|(i, _)| *i != id);
        });
        Ok(std::os::fd::OwnedFd::from(writer).into())
    }
    #[zbus(property)]
    fn handle_lid_switch(&self) -> String {
        "suspend-then-hibernate".into()
    }
    #[zbus(property)]
    fn handle_lid_switch_external_power(&self) -> String {
        "suspend".into()
    }
    #[zbus(property)]
    fn handle_lid_switch_docked(&self) -> String {
        "ignore".into()
    }
    #[zbus(signal)]
    async fn prepare_for_sleep(emitter: &SignalEmitter<'_>, start: bool) -> zbus::Result<()>;
}

struct Session {
    log: Log,
    locked: bool,
}

#[interface(name = "org.freedesktop.login1.Session")]
impl Session {
    #[zbus(name = "Lock")]
    fn lock_method(&self) {
        self.log.lock().unwrap().push("Lock".into());
    }
    fn terminate(&self) {
        self.log.lock().unwrap().push("Terminate".into());
    }
    async fn set_locked_hint(&mut self, hint: bool, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) -> zbus::fdo::Result<()> {
        self.log.lock().unwrap().push(format!("SetLockedHint({hint})"));
        self.locked = hint;
        self.locked_hint_changed(&emitter).await?;
        Ok(())
    }
    #[zbus(property)]
    fn locked_hint(&self) -> bool {
        self.locked
    }
    #[zbus(property)]
    fn idle_hint(&self) -> bool {
        false
    }
    #[zbus(signal, name = "Lock")]
    async fn lock_signal(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    #[zbus(signal, name = "Unlock")]
    async fn unlock_signal(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

struct Fixture {
    server: Connection,
    log: Log,
    locks: Locks,
    rx: Receiver<LogindState>,
    handle: ashd_svc_logind::Handle,
}

fn fixture(fake: bool) -> Fixture {
    fixture_refusing(fake, None)
}

fn fixture_refusing(fake: bool, refuse: Option<&'static str>) -> Fixture {
    let log: Log = Log::default();
    let locks: Locks = Locks::default();
    let (a, b) = UnixStream::pair().unwrap();
    let (server, client) = smol::block_on(async {
        let server = Builder::async_io_unix_stream(a)
            .server(zbus::Guid::generate())
            .unwrap()
            .p2p()
            .serve_at("/org/freedesktop/login1", Manager { log: log.clone(), locks: locks.clone(), refuse })
            .unwrap()
            .serve_at(SESSION, Session { log: log.clone(), locked: false })
            .unwrap()
            .build();
        let client = Builder::async_io_unix_stream(b).p2p().build();
        let (s, c) = smol::future::zip(server, client).await;
        (s.unwrap(), c.unwrap())
    });
    let (handle, rx) = start_on(client, Some("333".into()), fake);
    Fixture { server, log, locks, rx, handle }
}

fn wait_for(rx: &Receiver<LogindState>, what: &str, pred: impl Fn(&LogindState) -> bool) -> LogindState {
    smol::block_on(smol::future::or(
        async {
            loop {
                match rx.recv().await {
                    Ok(s) if pred(&s) => return s,
                    Ok(_) => {}
                    Err(_) => panic!("state channel closed waiting for {what}"),
                }
            }
        },
        async {
            smol::Timer::after(Duration::from_secs(10)).await;
            panic!("timed out waiting for: {what}")
        },
    ))
}

fn wait_log(log: &Log, want: &str) {
    for _ in 0..200 {
        if log.lock().unwrap().iter().any(|l| l == want) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("mock never saw `{want}`; saw {:?}", log.lock().unwrap());
}

#[test]
fn state_and_signals() {
    let f = fixture(false);
    let s = wait_for(&f.rx, "available", |s| s.available);
    assert_eq!(s.session_id.as_deref(), Some("333"));
    // this "host" has sleep disabled
    assert!(!s.can_suspend && !s.can_hibernate);
    assert!(s.can_reboot && s.can_power_off, "challenge counts as allowed");
    assert!(!s.locked && !s.idle_hint);

    smol::block_on(async {
        let em = SignalEmitter::new(&f.server, SESSION).unwrap();
        Session::lock_signal(&em).await.unwrap();
        Session::lock_signal(&em).await.unwrap();
        Session::unlock_signal(&em).await.unwrap();
        let em = SignalEmitter::new(&f.server, "/org/freedesktop/login1").unwrap();
        Manager::prepare_for_sleep(&em, true).await.unwrap();
    });
    let s = wait_for(&f.rx, "signals", |s| s.lock_seq == 2 && s.unlock_seq == 1 && s.preparing_for_sleep);
    assert!(s.available);
    smol::block_on(async {
        let em = SignalEmitter::new(&f.server, "/org/freedesktop/login1").unwrap();
        Manager::prepare_for_sleep(&em, false).await.unwrap();
    });
    wait_for(&f.rx, "woke up", |s| !s.preparing_for_sleep);
}

#[test]
fn commands_reach_login1_and_locked_hint_comes_back() {
    let f = fixture(false);
    wait_for(&f.rx, "available", |s| s.available);

    f.handle.suspend();
    wait_log(&f.log, "Suspend(true)");
    f.handle.hibernate();
    wait_log(&f.log, "Hibernate(true)");
    f.handle.reboot();
    wait_log(&f.log, "Reboot(true)");
    f.handle.power_off();
    wait_log(&f.log, "PowerOff(true)");
    f.handle.logout();
    wait_log(&f.log, "Terminate");
    f.handle.lock_session();
    wait_log(&f.log, "Lock");

    f.handle.send(Command::SetLockedHint(true));
    wait_log(&f.log, "SetLockedHint(true)");
    wait_for(&f.rx, "locked", |s| s.locked);
    f.handle.send(Command::SetLockedHint(false));
    wait_for(&f.rx, "unlocked", |s| !s.locked);
}

#[test]
fn inhibitors_are_listed_on_request() {
    let f = fixture(false);
    let s = wait_for(&f.rx, "available", |s| s.available);
    assert!(s.inhibitors.is_empty());
    f.handle.refresh_inhibitors();
    let s = wait_for(&f.rx, "inhibitors", |s| !s.inhibitors.is_empty());
    let i = &s.inhibitors[0];
    assert_eq!((i.who.as_str(), i.mode.as_str(), i.pid), ("Octium", "block", 42));
    assert!(i.affects("shutdown") && !i.affects("sleep") && i.blocks());
}

#[test]
fn fake_power_logs_instead_of_acting() {
    let f = fixture(true);
    wait_for(&f.rx, "available", |s| s.available);
    f.handle.reboot();
    f.handle.power_off();
    f.handle.suspend();
    f.handle.logout();
    f.handle.lock_session();
    // a harmless call afterwards proves the queue was processed in order
    f.handle.send(Command::SetLockedHint(true));
    wait_log(&f.log, "SetLockedHint(true)");
    let log = f.log.lock().unwrap().clone();
    assert_eq!(log, ["SetLockedHint(true)"], "no power action may reach login1 in fake mode");
}

// ── stay awake ────────────────────────────────────────────────────────────────

/// Wait until exactly these inhibitors are held.
fn wait_held(locks: &Locks, want: &[&str]) {
    let now = || locks.lock().unwrap().iter().map(|(_, w)| w.clone()).collect::<Vec<_>>();
    for _ in 0..200 {
        if now() == want {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("held: {:?}, wanted {want:?}", now());
}

const IDLE: &str = "sleep:idle";
const LID: &str = "handle-lid-switch";

#[test]
fn stay_awake_takes_and_gives_back_the_inhibitors() {
    let f = fixture(false);
    let s = wait_for(&f.rx, "available", |s| s.available);
    assert_eq!(s.awake.mode, Awake::Off);
    let lid = s.awake.lid.expect("a lid");
    assert_eq!((lid.battery.as_str(), lid.charger.as_str(), lid.docked.as_str()), ("suspend-then-hibernate", "suspend", "ignore"));
    wait_held(&f.locks, &[]);

    f.handle.set_awake(Awake::Idle);
    wait_for(&f.rx, "awake", |s| s.awake.mode == Awake::Idle);
    wait_held(&f.locks, &[IDLE]);
    wait_log(&f.log, "Inhibit(sleep:idle, ashd, block)");

    f.handle.set_awake(Awake::Lid);
    wait_for(&f.rx, "the lid too", |s| s.awake.mode == Awake::Lid);
    wait_held(&f.locks, &[IDLE, LID]);
    wait_log(&f.log, "Inhibit(handle-lid-switch, ashd, block)");

    f.handle.set_awake(Awake::Idle);
    wait_for(&f.rx, "without the lid", |s| s.awake.mode == Awake::Idle);
    wait_held(&f.locks, &[IDLE]);

    f.handle.set_awake(Awake::Off);
    let s = wait_for(&f.rx, "off", |s| s.awake.mode == Awake::Off);
    assert_eq!((s.awake.answered, s.awake.refused), (4, None));
    wait_held(&f.locks, &[]);
}

#[test]
fn a_refused_inhibitor_leaves_the_switch_off() {
    let f = fixture_refusing(false, Some("idle"));
    f.handle.set_awake(Awake::Idle);
    let s = wait_for(&f.rx, "the answer", |s| s.awake.answered == 1);
    assert_eq!(s.awake.mode, Awake::Off);
    assert_eq!(s.awake.refused.unwrap().why, "The system does not allow it.");
    wait_held(&f.locks, &[]);

    // only the lid: what was asked for as one is not given by halves
    let f = fixture_refusing(false, Some("lid"));
    f.handle.set_awake(Awake::Lid);
    let s = wait_for(&f.rx, "the answer", |s| s.awake.answered == 1);
    assert_eq!((s.awake.mode, s.awake.refused.unwrap().lid), (Awake::Off, true));
    wait_held(&f.locks, &[]);
}

#[test]
fn a_sleep_the_user_asks_for_is_not_held_back() {
    let f = fixture(false);
    f.handle.set_awake(Awake::Lid);
    wait_held(&f.locks, &[IDLE, LID]);
    f.handle.send(Command::Suspend);
    wait_log(&f.log, "Suspend(true)");
    wait_held(&f.locks, &[]);
    // awake again
    smol::block_on(async {
        let iface = f.server.object_server().interface::<_, Manager>("/org/freedesktop/login1").await.unwrap();
        Manager::prepare_for_sleep(iface.signal_emitter(), true).await.unwrap();
        Manager::prepare_for_sleep(iface.signal_emitter(), false).await.unwrap();
    });
    wait_held(&f.locks, &[IDLE, LID]);
}

#[test]
fn the_locks_go_with_the_shell() {
    let f = fixture(false);
    f.handle.set_awake(Awake::Lid);
    wait_held(&f.locks, &[IDLE, LID]);
    drop(f.handle);
    wait_held(&f.locks, &[]);
}

#[test]
fn nothing_is_taken_in_a_test_session() {
    let f = fixture(true);
    f.handle.set_awake(Awake::Idle);
    wait_for(&f.rx, "on", |s| s.awake.mode == Awake::Idle);
    assert!(f.locks.lock().unwrap().is_empty() && !f.log.lock().unwrap().iter().any(|l| l.starts_with("Inhibit")));
}
