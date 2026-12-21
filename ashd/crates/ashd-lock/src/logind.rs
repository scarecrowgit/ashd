//! logind over the system bus (zbus 5, on its own thread): `CanSuspend` for the footer,
//! `Session.SetLockedHint`, and the confirmed power buttons. A second thread watches
//! for the machine waking and the lid opening and reports both as a wake, which starts
//! the face check (`flow.rs`; nothing else starts it without input). Sources, merged by
//! [`WakeFilter`] into one report per resume:
//!
//! - logind `PrepareForSleep(false)`;
//! - time spent suspended since the locker started (`/proc/uptime` is CLOCK_BOOTTIME,
//!   `Instant` CLOCK_MONOTONIC; the difference grows only while suspended), checked every
//!   3 s and right after subscribing. The shell starts the locker on
//!   `PrepareForSleep(true)`, so the machine may sleep before the match rule is in place
//!   and the resume signal is missed; the clock gap still shows it;
//! - `LidClosed` true → false, polled every 3 s (logind does not signal it).
//!
//! Watching is read-only, also nested (where `DBUS_SYSTEM_BUS_ADDRESS` can point it at a
//! private bus with a fake logind).
//!
//! In the nested test session (`ASHD_NESTED=1`) every *write* is a dry run that is only
//! logged: the system bus is the real machine's, and a test must never reboot it or flip
//! the real session's LockedHint.

use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

use ashd_lockui::PowerAction;
use zbus::Connection;

const DEST: &str = "org.freedesktop.login1";
const MANAGER_PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    SetLockedHint(bool),
    Power(PowerAction),
}

/// Handle to the logind thread; commands are fire-and-forget.
pub struct Logind {
    tx: mpsc::Sender<Command>,
    wake: Option<smithay_client_toolkit::reexports::calloop::channel::Channel<()>>,
}

impl Logind {
    /// Wake / lid-open events, for the event loop (once).
    pub fn take_wake(&mut self) -> Option<smithay_client_toolkit::reexports::calloop::channel::Channel<()>> {
        self.wake.take()
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }

    /// Let queued commands (LockedHint(false)) run before the process exits; at most `timeout`.
    pub fn finish(self, thread: std::thread::JoinHandle<()>, timeout: std::time::Duration) {
        drop(self.tx);
        let deadline = std::time::Instant::now() + timeout;
        while !thread.is_finished() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

/// A suspend shorter than this is not seen in the clock gap (the signal still reports it).
const MIN_SLEEP: Duration = Duration::from_secs(2);
/// Reports closer together than this are one resume (signal, clock gap and lid poll all
/// see the same one).
const SAME_WAKE: Duration = Duration::from_secs(5);

/// What the wake watcher saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// `PrepareForSleep(false)`.
    Resumed,
    LidOpened,
    /// Total time suspended since the locker started (clock gap).
    Slept(Duration),
}

/// Turns observations into wake reports: one per resume, whichever source sees it first.
#[derive(Debug, Default)]
pub struct WakeFilter {
    slept: Duration,
    last: Option<Instant>,
}

impl WakeFilter {
    /// Whether `seen` (at monotonic time `now`) is a new wake.
    pub fn observe(&mut self, seen: Seen, now: Instant) -> bool {
        let woke = match seen {
            Seen::Resumed | Seen::LidOpened => true,
            Seen::Slept(total) => {
                let jumped = total >= self.slept + MIN_SLEEP;
                self.slept = self.slept.max(total);
                jumped
            }
        };
        if !woke || self.last.is_some_and(|t| now.saturating_duration_since(t) < SAME_WAKE) {
            return false;
        }
        self.last = Some(now);
        true
    }
}

/// CLOCK_BOOTTIME in seconds (first field of `/proc/uptime`).
fn boottime() -> Option<f64> {
    parse_uptime(&std::fs::read_to_string("/proc/uptime").ok()?)
}

fn parse_uptime(text: &str) -> Option<f64> {
    text.split_whitespace().next()?.parse().ok()
}

/// Clocks at the locker's start, to measure time spent suspended since.
#[derive(Clone, Copy)]
struct Origin {
    boot: f64,
    mono: Instant,
}

impl Origin {
    fn now() -> Option<Self> {
        Some(Self { boot: boottime()?, mono: Instant::now() })
    }

    fn slept(&self) -> Option<Duration> {
        let boot = boottime()? - self.boot;
        Some(Duration::from_secs_f64((boot - self.mono.elapsed().as_secs_f64()).max(0.0)))
    }
}

/// Start the thread. `on_can_suspend` is called once with logind's answer.
pub fn start(dry_run: bool, on_can_suspend: impl FnOnce(bool) + Send + 'static) -> (Logind, std::thread::JoinHandle<()>) {
    // Taken before anything slow (GPU, lock): a suspend after this point is seen.
    let origin = Origin::now();
    let (tx, rx) = mpsc::channel::<Command>();
    let handle = std::thread::Builder::new()
        .name("ashd-lock-logind".into())
        .spawn(move || smol::block_on(run(rx, dry_run, on_can_suspend)))
        .expect("spawn logind thread");
    let (wake_tx, wake_rx) = smithay_client_toolkit::reexports::calloop::channel::channel::<()>();
    if let Err(e) = std::thread::Builder::new()
        .name("ashd-lock-wake".into())
        .spawn(move || smol::block_on(watch_wake(origin, move || wake_tx.send(()).is_ok())))
    {
        tracing::warn!("logind: no wake watcher ({e})");
    }
    (Logind { tx, wake: Some(wake_rx) }, handle)
}

/// Report resumes and lid openings until `on_wake` returns false (the lock is gone).
async fn watch_wake(origin: Option<Origin>, on_wake: impl Fn() -> bool) {
    use smol::stream::StreamExt as _;
    let mut filter = WakeFilter::default();
    let slept = || origin.as_ref().and_then(Origin::slept).map(Seen::Slept);
    let conn = match Connection::system().await {
        Ok(c) => c,
        Err(e) => {
            tracing::debug!("logind wake watcher: no system bus ({e}); only the clock gap is watched");
            loop {
                smol::Timer::after(Duration::from_secs(3)).await;
                if let Some(seen) = slept()
                    && filter.observe(seen, Instant::now())
                {
                    tracing::info!("woke up (slept {seen:?})");
                    if !on_wake() {
                        return;
                    }
                }
            }
        }
    };
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(DEST)
        .and_then(|b| b.interface(MANAGER))
        .and_then(|b| b.member("PrepareForSleep"))
        .map(|b| b.build());
    let mut signals = match rule {
        Ok(rule) => match zbus::MessageStream::for_match_rule(rule, &conn, Some(8)).await {
            Ok(s) => Some(s),
            Err(e) => {
                tracing::warn!("logind: cannot watch PrepareForSleep ({e})");
                None
            }
        },
        Err(e) => {
            tracing::warn!("logind: bad match rule ({e})");
            None
        }
    };
    let mut lid_was_closed = lid_closed(&conn).await;
    // Slept between the start and the match rule (the resume signal is gone)?
    let mut pending = slept();
    loop {
        if let Some(seen) = pending.take()
            && filter.observe(seen, Instant::now())
        {
            tracing::info!("woke up ({seen:?})");
            if !on_wake() {
                return;
            }
        }
        let signal = async {
            match signals.as_mut() {
                Some(s) => s.next().await,
                None => std::future::pending().await,
            }
        };
        let tick = async {
            smol::Timer::after(std::time::Duration::from_secs(3)).await;
            None
        };
        pending = match smol::future::or(async { Some(signal.await) }, tick).await {
            // PrepareForSleep(false): resumed.
            Some(Some(Ok(msg))) => msg.body().deserialize::<bool>().is_ok_and(|start| !start).then_some(Seen::Resumed),
            Some(Some(Err(_))) => None,
            Some(None) => {
                signals = None;
                None
            }
            None => {
                let now = lid_closed(&conn).await;
                let opened = lid_was_closed == Some(true) && now == Some(false);
                lid_was_closed = now;
                if opened { Some(Seen::LidOpened) } else { slept() }
            }
        };
    }
}

async fn lid_closed(c: &Connection) -> Option<bool> {
    let reply = c
        .call_method(Some(DEST), MANAGER_PATH, Some("org.freedesktop.DBus.Properties"), "Get", &(MANAGER, "LidClosed"))
        .await
        .ok()?;
    let v = reply.body().deserialize::<zbus::zvariant::OwnedValue>().ok()?;
    bool::try_from(v).ok()
}

async fn run(rx: mpsc::Receiver<Command>, dry_run: bool, on_can_suspend: impl FnOnce(bool)) {
    let conn = match Connection::system().await {
        Ok(c) => Some(c),
        Err(e) => {
            tracing::warn!("logind: no system bus ({e}); power buttons and LockedHint disabled");
            None
        }
    };
    let can_suspend = match &conn {
        Some(c) => can(c, "CanSuspend").await,
        None => false,
    };
    on_can_suspend(can_suspend);
    let session = match &conn {
        Some(c) => session_path(c).await,
        None => None,
    };
    // Commands arrive from the UI thread; blocking here is fine (dedicated thread, zbus
    // drives the connection on its own executor thread).
    for cmd in rx {
        if dry_run {
            tracing::info!("logind (dry run, ASHD_NESTED=1): would {cmd:?}");
            continue;
        }
        let Some(c) = &conn else { continue };
        let r = match cmd {
            Command::SetLockedHint(v) => match &session {
                Some(path) => c.call_method(Some(DEST), path.as_str(), Some(SESSION), "SetLockedHint", &(v,)).await.map(drop),
                None => Ok(()),
            },
            Command::Power(a) => {
                let method = match a {
                    PowerAction::Suspend => "Suspend",
                    PowerAction::Reboot => "Reboot",
                    PowerAction::PowerOff => "PowerOff",
                };
                tracing::info!("logind: {method}");
                c.call_method(Some(DEST), MANAGER_PATH, Some(MANAGER), method, &(false,)).await.map(drop)
            }
        };
        if let Err(e) = r {
            tracing::warn!("logind {cmd:?} failed: {e}");
        }
    }
}

async fn can(c: &Connection, method: &str) -> bool {
    match c.call_method(Some(DEST), MANAGER_PATH, Some(MANAGER), method, &()).await {
        Ok(reply) => {
            let answer = reply.body().deserialize::<String>().unwrap_or_default();
            tracing::debug!("logind {method}: {answer}");
            answer == "yes" || answer == "challenge"
        }
        Err(e) => {
            tracing::debug!("logind {method}: {e}");
            false
        }
    }
}

/// Our session object: `XDG_SESSION_ID` if set, else the caller's session (`auto`).
async fn session_path(c: &Connection) -> Option<String> {
    if let Ok(id) = std::env::var("XDG_SESSION_ID")
        && !id.is_empty()
        && let Ok(reply) = c.call_method(Some(DEST), MANAGER_PATH, Some(MANAGER), "GetSession", &(id.as_str(),)).await
        && let Ok(path) = reply.body().deserialize::<zbus::zvariant::OwnedObjectPath>()
    {
        return Some(path.to_string());
    }
    Some("/org/freedesktop/login1/session/auto".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    #[test]
    fn one_report_per_resume_whichever_source_sees_it() {
        let t0 = Instant::now();
        let mut f = WakeFilter::default();
        assert!(!f.observe(Seen::Slept(Duration::ZERO), t0), "awake since the start");
        assert!(!f.observe(Seen::Slept(Duration::from_millis(30)), t0 + 3 * S), "clock jitter");
        // resume: the signal first, then the clock gap and the lid poll see it too
        assert!(f.observe(Seen::Resumed, t0 + 6 * S));
        assert!(!f.observe(Seen::Slept(600 * S), t0 + 8 * S));
        assert!(!f.observe(Seen::LidOpened, t0 + 9 * S));
        // a later resume seen only in the clock gap (signal missed)
        assert!(f.observe(Seen::Slept(900 * S), t0 + 30 * S));
        assert!(!f.observe(Seen::Slept(900 * S), t0 + 33 * S), "the same total is old news");
        // the lid alone (no suspend configured)
        assert!(f.observe(Seen::LidOpened, t0 + 60 * S));
    }

    #[test]
    fn slept_before_the_signal_was_subscribed() {
        // The locker started on PrepareForSleep(true), the machine slept before the match
        // rule was in place: the first check after subscribing reports it.
        let t0 = Instant::now();
        let mut f = WakeFilter::default();
        assert!(f.observe(Seen::Slept(1200 * S), t0));
        assert!(!f.observe(Seen::Resumed, t0 + S), "a late signal is the same resume");
    }

    #[test]
    fn a_short_suspend_needs_the_signal() {
        let t0 = Instant::now();
        let mut f = WakeFilter::default();
        assert!(!f.observe(Seen::Slept(S), t0));
        assert!(f.observe(Seen::Resumed, t0 + S));
    }

    #[test]
    fn uptime_is_parsed() {
        assert_eq!(parse_uptime("12345.67 54321.00\n"), Some(12345.67));
        assert_eq!(parse_uptime(""), None);
        assert!(boottime().is_some_and(|b| b > 0.0), "/proc/uptime readable");
        let o = Origin::now().unwrap();
        assert!(o.slept().unwrap() < MIN_SLEEP, "nobody suspends during a unit test");
    }
}
