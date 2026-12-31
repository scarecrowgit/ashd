//! The service loop: backend selection, the read-only tick loop and the NetworkManager
//! loop.
//!
//! **Signals.** NetworkManager's signals are drained by a separate task (the *pump*) the
//! whole time the backend runs, and only turned into flags for the loop. They must never
//! wait for the loop: zbus delivers a connection's messages in order through one reader, and
//! a full signal queue stops that reader, method replies included. The loop used to read
//! the signal stream only between D-Bus calls, so a burst of more than the queue's 32
//! signals while it was waiting for a reply (resume from suspend: every device, access point
//! and address changes at once) stopped the reader for good: the reply never came, the loop
//! waited forever, nothing was logged and the published state froze where it was.
//!
//! **Failures.** Every call has a deadline (`CALL_TIMEOUT` on the system bus, `READ_TIMEOUT`
//! for a whole snapshot); a failed read ends the NetworkManager loop with an error, which is
//! logged once per kind (`Warned`) and retried after `RETRY` on a fresh connection.

use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use futures_lite::{Stream, StreamExt as _};
use smol::future::or;
use zbus::{Connection, Message, MessageStream};

use crate::{
    Options,
    engine::{Core, Tick},
    model::{Command, NetworkState, SAMPLE_INTERVAL, SLOW_INTERVAL},
    nm::{self, Commands, NmSnapshot, Overlay},
    sysfs,
};

/// Deadline of one D-Bus call on the system bus.
const CALL_TIMEOUT: Duration = Duration::from_secs(5);
/// Deadline of a whole NetworkManager snapshot (dozens of calls).
const READ_TIMEOUT: Duration = Duration::from_secs(15);
/// Pause before the backend is chosen again after NetworkManager left or failed.
const RETRY: Duration = Duration::from_millis(500);
/// Signals arrive in bursts (access point strengths, a device walking through its
/// states): one re-read per burst.
const COALESCE: Duration = Duration::from_millis(200);
/// `RequestScan` at most this often (NetworkManager refuses quicker ones anyway).
pub(crate) const SCAN_MIN_GAP: Duration = Duration::from_secs(10);
/// The signal queue of the pump (it drains it continuously; this is only slack).
const SIGNAL_QUEUE: usize = 256;

const DBUS: &str = "org.freedesktop.DBus";
const LOGIN1: &str = "org.freedesktop.login1";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";

/// The system bus with a deadline on every call.
async fn system_bus() -> zbus::Result<Connection> {
    zbus::connection::Builder::system()?.method_timeout(CALL_TIMEOUT).build().await
}

/// Run `fut` with a deadline.
async fn deadline<T>(limit: Duration, fut: impl Future<Output = zbus::Result<T>>) -> zbus::Result<T> {
    or(fut, async {
        smol::Timer::after(limit).await;
        Err(zbus::Error::InputOutput(Arc::new(std::io::Error::new(std::io::ErrorKind::TimedOut, "NetworkManager did not answer in time"))))
    })
    .await
}

// ── signal pump ──────────────────────────────────────────────────────────────

/// Something of NetworkManager changed: re-read it.
pub(crate) const SIG_DIRTY: u8 = 1;
/// NetworkManager left the bus.
pub(crate) const SIG_NM_GONE: u8 = 2;
/// NetworkManager (re)appeared on the bus.
pub(crate) const SIG_NM_BACK: u8 = 4;
/// The machine resumed from suspend.
pub(crate) const SIG_RESUMED: u8 = 8;
/// The connection is gone (the signal streams ended).
pub(crate) const SIG_CLOSED: u8 = 16;
/// The machine is about to suspend.
pub(crate) const SIG_SLEEP: u8 = 32;

/// What a signal means for the loop.
pub(crate) fn classify(msg: &Message) -> u8 {
    let h = msg.header();
    match (h.interface().map(|i| i.as_str()), h.member().map(|m| m.as_str())) {
        (Some(DBUS), Some("NameOwnerChanged")) => match msg.body().deserialize::<(String, String, String)>() {
            Ok((name, _, new)) if name == nm::NM => {
                if new.is_empty() {
                    SIG_NM_GONE
                } else {
                    SIG_NM_BACK
                }
            }
            _ => 0,
        },
        (Some("org.freedesktop.login1.Manager"), Some("PrepareForSleep")) => match msg.body().deserialize::<bool>() {
            // Going to sleep: nothing to read (NetworkManager's own signals follow).
            Ok(true) => SIG_SLEEP,
            Ok(false) => SIG_RESUMED,
            _ => 0,
        },
        _ => SIG_DIRTY,
    }
}

/// Signals collected by a background task, handed to the loop as flags.
struct Pump {
    flags: Arc<AtomicU8>,
    wake: Receiver<()>,
    _task: smol::Task<()>,
}

impl Pump {
    /// Everything that was seen since the last call.
    fn take(&self) -> u8 {
        self.flags.swap(0, Ordering::AcqRel)
    }

    async fn wait(&self) {
        // The sender lives in the task; a closed channel means it ended (flags say why).
        let _ = self.wake.recv().await;
    }
}

type Signals = std::pin::Pin<Box<dyn Stream<Item = zbus::Result<Message>> + Send>>;

/// Start draining these match rules.
async fn pump(conn: &Connection, rules: Vec<zbus::MatchRule<'static>>) -> zbus::Result<Pump> {
    let mut merged: Option<Signals> = None;
    for rule in rules {
        let s = MessageStream::for_match_rule(rule, conn, Some(SIGNAL_QUEUE)).await?;
        merged = Some(match merged {
            None => Box::pin(s),
            Some(m) => Box::pin(m.or(s)),
        });
    }
    let mut signals = merged.unwrap_or_else(|| Box::pin(futures_lite::stream::pending()));
    let flags = Arc::new(AtomicU8::new(0));
    let (tx, wake) = async_channel::bounded(1);
    let f = flags.clone();
    let task = smol::spawn(async move {
        while let Some(m) = signals.next().await {
            let bits = m.as_ref().map(classify).unwrap_or(0);
            if bits != 0 {
                f.fetch_or(bits, Ordering::AcqRel);
                let _ = tx.try_send(());
            }
        }
        f.fetch_or(SIG_CLOSED, Ordering::AcqRel);
        let _ = tx.try_send(());
    });
    Ok(Pump { flags, wake, _task: task })
}

/// Every signal NetworkManager sends (property changes of the manager, devices, access
/// points, active connections and settings, devices and access points coming and going)
/// whatever the object path: after a resume or a restart the objects are new ones.
fn nm_rule() -> zbus::Result<zbus::MatchRule<'static>> {
    Ok(zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(nm::NM)?.path_namespace(NM_PATH)?.build())
}

/// NetworkManager leaving / joining the bus.
fn owner_rule() -> zbus::Result<zbus::MatchRule<'static>> {
    Ok(zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(DBUS)?
        .interface(DBUS)?
        .member("NameOwnerChanged")?
        .arg(0, nm::NM)?
        .build())
}

/// logind's suspend / resume.
fn sleep_rule() -> zbus::Result<zbus::MatchRule<'static>> {
    Ok(zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(LOGIN1)?
        .interface("org.freedesktop.login1.Manager")?
        .member("PrepareForSleep")?
        .build())
}

// ── failure logging ──────────────────────────────────────────────────────────

/// Logs a failure once per kind until things work again (then once more on recovery), so a
/// NetworkManager that stays away does not flood the journal.
#[derive(Default)]
pub(crate) struct Warned {
    kinds: HashSet<String>,
}

impl Warned {
    /// Returns whether this was logged at warn level (the first of its kind).
    pub(crate) fn failed(&mut self, kind: &str, what: &dyn std::fmt::Display) -> bool {
        if self.kinds.insert(kind.to_string()) {
            tracing::warn!("network: {what} (retrying every {} ms; further `{kind}` failures are logged at debug level)", RETRY.as_millis());
            true
        } else {
            tracing::debug!("network: {what}");
            false
        }
    }

    /// Returns whether there was something to recover from.
    pub(crate) fn recovered(&mut self) -> bool {
        if self.kinds.is_empty() {
            return false;
        }
        tracing::info!("network: NetworkManager answers again after: {}", self.kinds.iter().cloned().collect::<Vec<_>>().join(", "));
        self.kinds.clear();
        true
    }
}

/// A short, stable name for a failure: the D-Bus error name, or the I/O error kind.
pub(crate) fn error_kind(e: &zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(name, _, _) => name.to_string(),
        zbus::Error::FDO(f) => format!("fdo:{}", format!("{f:?}").split(['(', ' ']).next().unwrap_or("?")),
        zbus::Error::InputOutput(io) => format!("io:{:?}", io.kind()),
        other => format!("{other:?}").split(['(', ' ', '{']).next().unwrap_or("?").to_string(),
    }
}

/// The connection itself is suspect (timed out, broken): make a new one.
fn connection_failed(e: &zbus::Error) -> bool {
    matches!(e, zbus::Error::InputOutput(_))
}

/// How the NetworkManager backend gets its bus.
pub enum NmMode {
    /// Look for NetworkManager on the system bus, now and every 30 s.
    Auto,
    /// Never use NetworkManager.
    Off,
    /// Use this connection (a peer-to-peer one to a mock, in tests).
    Connection(Connection),
}

enum Exit {
    /// The command channel closed: the shell is gone.
    Closed,
    /// NetworkManager appeared / disappeared: pick the backend again.
    Rechoose,
    /// The bus connection broke: make a new one, then pick the backend again.
    Reconnect,
}

fn wall() -> (String, u64) {
    let now = chrono::Local::now();
    (now.format("%Y-%m-%d").to_string(), now.timestamp().max(0) as u64)
}

pub(crate) async fn run(commands: Receiver<Command>, state: Sender<NetworkState>, opts: Options) {
    let fake = opts.fake_commands;
    if let Some(name) = opts.mock.as_deref() {
        crate::mock::run(name, commands, state).await;
        return;
    }
    let mut core = match opts.addrs {
        Some(a) => Core::new(opts.paths, a, opts.usage_file),
        None => Core::new(opts.paths, Box::new(sysfs::system_addrs), opts.usage_file),
    };
    let mut sampling = false;
    let mut nm_conn: Option<Connection> = match &opts.nm {
        NmMode::Connection(c) => Some(c.clone()),
        _ => None,
    };
    let auto = matches!(opts.nm, NmMode::Auto);
    let mut warned = Warned::default();
    let mut live = Live::default();
    loop {
        // Pick a backend.
        if auto && nm_conn.is_none() {
            nm_conn = match system_bus().await {
                Ok(c) => Some(c),
                Err(e) => {
                    warned.failed("system-bus", &format_args!("no system bus: {e}"));
                    None
                }
            };
        }
        let use_nm = match &nm_conn {
            // A given (peer-to-peer) connection has no bus to ask: it is NetworkManager.
            Some(_) if matches!(opts.nm, NmMode::Connection(_)) => true,
            Some(c) if matches!(opts.nm, NmMode::Auto) => nm::present(c).await,
            _ => false,
        };
        let exit = if use_nm {
            let c = nm_conn.clone().expect("checked above");
            match run_nm(&c, &commands, &state, &mut core, &mut sampling, &mut live, &mut warned, fake, opts.safe_apply).await {
                Ok(exit) => exit,
                Err(e) => {
                    warned.failed(&error_kind(&e), &format_args!("reading NetworkManager failed: {e}"));
                    // Fall back to the read-only picture; try NM again shortly.
                    if connection_failed(&e) { Exit::Reconnect } else { Exit::Rechoose }
                }
            }
        } else {
            run_readonly(&commands, &state, &mut core, &mut sampling, auto.then_some(&nm_conn)).await
        };
        match exit {
            Exit::Closed => {
                core.usage.flush();
                return;
            }
            Exit::Rechoose | Exit::Reconnect => {
                if matches!(exit, Exit::Reconnect) && auto {
                    nm_conn = None;
                }
                // Brief pause so a flapping NM cannot spin the loop.
                smol::Timer::after(RETRY).await;
            }
        }
    }
}

/// Wait for a command or the deadline.
async fn next_event(commands: &Receiver<Command>, wake: Instant) -> Option<Option<Command>> {
    or(
        async { Some(commands.recv().await.ok()) },
        async {
            smol::Timer::at(wake).await;
            None
        },
    )
    .await
}

async fn run_readonly(
    commands: &Receiver<Command>,
    state: &Sender<NetworkState>,
    core: &mut Core,
    sampling: &mut bool,
    nm_watch: Option<&Option<Connection>>,
) -> Exit {
    let mut last = NetworkState::default();
    let mut last_probe = Instant::now();
    let publish = |core: &mut Core, sampling: bool, last: &mut NetworkState| {
        let (date, unix) = wall();
        let s = core.tick(&Tick { now: Instant::now(), date: &date, unix, sampling });
        if s != *last {
            *last = s.clone();
            let _ = state.force_send(s);
        }
    };
    publish(core, *sampling, &mut last);
    // NetworkManager (re)starting is noticed at once, not at the next 30 s probe.
    let owner = match nm_watch {
        Some(Some(c)) => match owner_rule() {
            Ok(rule) => pump(c, vec![rule]).await.ok(),
            Err(_) => None,
        },
        _ => None,
    };
    let mut wake = Instant::now() + interval(*sampling);
    loop {
        let ev = match &owner {
            Some(p) => {
                or(next_event(commands, wake), async {
                    p.wait().await;
                    Some(Some(Command::Refresh))
                })
                .await
            }
            None => next_event(commands, wake).await,
        };
        if let Some(p) = &owner {
            let bits = p.take();
            if bits & SIG_NM_BACK != 0 {
                return Exit::Rechoose;
            }
            if bits & SIG_CLOSED != 0 {
                return Exit::Reconnect;
            }
        }
        match ev {
            Some(None) => return Exit::Closed,
            Some(Some(cmd)) => {
                match cmd {
                    Command::SetSampling(on) => *sampling = on,
                    Command::Refresh => {}
                    other => {
                        tracing::warn!("network: {other:?} needs NetworkManager (read-only backend)");
                        let mut s = last.clone();
                        s.error = Some("needs NetworkManager".into());
                        let _ = state.force_send(s);
                        continue;
                    }
                }
                publish(core, *sampling, &mut last);
                wake = Instant::now() + interval(*sampling);
            }
            None => {
                publish(core, *sampling, &mut last);
                wake += interval(*sampling);
                if wake < Instant::now() {
                    wake = Instant::now() + interval(*sampling);
                }
                // Cheap check for NetworkManager arriving later (one D-Bus call).
                if let Some(conn) = nm_watch
                    && last_probe.elapsed() >= Duration::from_secs(30)
                {
                    last_probe = Instant::now();
                    match conn {
                        Some(c) if nm::present(c).await => return Exit::Rechoose,
                        Some(_) => {}
                        // No system bus when we started: try to connect again.
                        None => return Exit::Rechoose,
                    }
                }
            }
        }
    }
}

fn interval(sampling: bool) -> Duration {
    if sampling { SAMPLE_INTERVAL } else { SLOW_INTERVAL }
}

/// Bookkeeping that only the service knows.
#[derive(Default)]
struct Live {
    ov: Overlay,
    connecting_since: Option<Instant>,
    /// The device was seen on its way into `ov.connecting`.
    connecting_seen: bool,
    scan_until: Option<Instant>,
    last_scan: i64,
    /// The trial profile created by `ApplyStatic` (deleted on revert).
    trial_path: Option<String>,
    revert_uuid: Option<String>,
    /// When `RequestScan` was last sent (rate limit, `SCAN_MIN_GAP`).
    scan_requested: Option<Instant>,
}

impl Live {
    fn start_connecting(&mut self, ssid: &str, now: Instant) {
        self.stop_connecting();
        self.ov.failed = None;
        self.ov.failed_ssid = None;
        self.ov.connecting = Some(ssid.into());
        self.connecting_since = Some(now);
    }

    fn stop_connecting(&mut self) {
        self.ov.connecting = None;
        self.connecting_since = None;
        self.connecting_seen = false;
    }
}

const REFUSED: &str = "could not connect — wrong password?";
const SCAN_MAX: Duration = Duration::from_secs(8);
const CONNECT_MAX: Duration = Duration::from_secs(45);

#[allow(clippy::too_many_arguments)]
async fn run_nm(
    conn: &Connection,
    commands: &Receiver<Command>,
    state: &Sender<NetworkState>,
    core: &mut Core,
    sampling: &mut bool,
    live: &mut Live,
    warned: &mut Warned,
    fake: bool,
    safe_apply: Duration,
) -> zbus::Result<Exit> {
    // Subscribe first, then read: a change between the two is not lost.
    let mut rules = vec![nm_rule()?];
    if conn.is_bus() {
        rules.push(owner_rule()?);
        rules.push(sleep_rule()?);
    }
    let signals = pump(conn, rules).await?;
    let mut nm_snap: NmSnapshot = deadline(READ_TIMEOUT, nm::read_snapshot(conn)).await?;
    warned.recovered();
    let mut last = NetworkState::default();
    let mut last_read = Instant::now();

    let mut dirty = false;
    let publish = |core: &mut Core, nm_snap: &NmSnapshot, live: &Live, sampling: bool, last: &mut NetworkState| {
        let (date, unix) = wall();
        let mut s = core.tick(&Tick { now: Instant::now(), date: &date, unix, sampling });
        nm::overlay(&mut s, nm_snap, &live.ov);
        if s != *last {
            *last = s.clone();
            let _ = state.force_send(s);
        }
    };
    publish(core, &nm_snap, live, *sampling, &mut last);
    let mut wake = Instant::now() + interval(*sampling);

    loop {
        enum Ev {
            Cmd(Option<Command>),
            Sig,
            Timer,
        }
        let ev = or(
            or(async { Ev::Cmd(commands.recv().await.ok()) }, async {
                signals.wait().await;
                Ev::Sig
            }),
            async {
                smol::Timer::at(wake).await;
                Ev::Timer
            },
        )
        .await;

        let now = Instant::now();
        let mut refresh_nm = false;
        match ev {
            Ev::Cmd(None) => return Ok(Exit::Closed),
            Ev::Sig => {
                let bits = signals.take();
                if bits & SIG_CLOSED != 0 {
                    return Ok(Exit::Reconnect);
                }
                if bits & (SIG_SLEEP | SIG_RESUMED) != 0 {
                    core.quiet_links(now);
                }
                if bits & SIG_NM_GONE != 0 {
                    tracing::info!("network: NetworkManager left the bus");
                    return Ok(Exit::Rechoose);
                }
                if bits & (SIG_NM_BACK | SIG_RESUMED) != 0 {
                    // New objects everywhere: read at once.
                    dirty = true;
                    wake = now;
                } else if bits & SIG_DIRTY != 0 {
                    // Coalesce bursts (access point strengths change constantly).
                    dirty = true;
                    wake = wake.min(now + COALESCE);
                }
                if wake > now {
                    continue;
                }
                refresh_nm = true;
                dirty = false;
            }
            Ev::Cmd(Some(cmd)) => match cmd {
                Command::SetSampling(on) => *sampling = on,
                Command::Refresh => refresh_nm = true,
                cmd if fake => {
                    tracing::warn!(target: "ashd_svc_network::fake", "ASHD_NESTED: would run {cmd:?}");
                    continue;
                }
                cmd => {
                    execute(cmd, conn, &nm_snap, live, now, safe_apply).await;
                    refresh_nm = true;
                    dirty = false;
                }
            },
            Ev::Timer => {
                // Signals are the source of truth; the slow poll is a safety net that runs
                // whatever the sampling rate.
                refresh_nm = dirty || last_read.elapsed() >= SLOW_INTERVAL;
                dirty = false;
            }
        }

        // The safe-apply countdown ran out: put the previous profile back.
        if let Some(p) = live.ov.pending_apply.clone()
            && now >= p.deadline
        {
            revert(conn, &nm_snap, live).await;
            refresh_nm = true;
        }
        if live.scan_until.is_some_and(|t| now >= t) {
            live.scan_until = None;
            live.ov.scanning = false;
        }
        if refresh_nm {
            nm_snap = deadline(READ_TIMEOUT, nm::read_snapshot(conn)).await?;
            last_read = Instant::now();
            settle(live, &nm_snap, now);
        }
        publish(core, &nm_snap, live, *sampling, &mut last);

        wake = now + interval(*sampling);
        if let Some(p) = &live.ov.pending_apply {
            wake = wake.min(p.deadline);
        }
        if let Some(t) = live.scan_until {
            wake = wake.min(t).min(now + Duration::from_secs(1));
        }
    }
}

/// Clear transient markers that the new snapshot resolves.
fn settle(live: &mut Live, nm: &NmSnapshot, now: Instant) {
    if let Some(w) = &nm.wifi {
        if w.last_scan != live.last_scan {
            if live.last_scan != 0 {
                live.scan_until = None;
                live.ov.scanning = false;
            }
            live.last_scan = w.last_scan;
        }
        let on = nm.connection_of(w);
        // Joined after all: what went wrong with it before is over.
        if w.state == nm::DEV_ACTIVATED && on.is_some() && on == live.ov.failed_ssid.as_deref() {
            live.ov.failed = None;
            live.ov.failed_ssid = None;
        }
        let Some(ssid) = live.ov.connecting.clone() else { return };
        let ours = on == Some(ssid.as_str());
        live.connecting_seen |= ours && matches!(w.state, nm::DEV_PREPARE..=nm::DEV_SECONDARIES);
        let since = live.connecting_since.unwrap_or(now);
        let failed = match w.state {
            nm::DEV_ACTIVATED if ours => None,
            nm::DEV_FAILED if ours || on.is_none() => Some(REFUSED),
            // It was being joined and now it is not. "Failed" lasts only a moment, so the next
            // thing that is read may be the network NetworkManager went back to.
            _ if live.connecting_seen && !ours => Some(REFUSED),
            _ if now.duration_since(since) > CONNECT_MAX => Some("connection timed out"),
            // The network before this one may still be up, or on its way down.
            _ => return,
        };
        live.stop_connecting();
        if let Some(why) = failed {
            live.ov.failed = Some(why.into());
            live.ov.failed_ssid = Some(ssid);
        }
    }
}

async fn revert(conn: &Connection, nm_snap: &NmSnapshot, live: &mut Live) {
    let cmds = Commands { conn, nm: nm_snap };
    if let Some(uuid) = live.revert_uuid.take()
        && let Err(e) = cmds.activate_profile(&uuid).await
    {
        tracing::warn!("network: revert failed: {e}");
        live.ov.error = Some(e);
    }
    if let Some(trial) = live.trial_path.take() {
        cmds.delete_path(&trial).await;
    }
    live.ov.pending_apply = None;
}

async fn execute(cmd: Command, conn: &Connection, nm_snap: &NmSnapshot, live: &mut Live, now: Instant, safe_apply: Duration) {
    let cmds = Commands { conn, nm: nm_snap };
    live.ov.error = None;
    let result: Result<(), String> = match cmd {
        Command::SetSampling(_) | Command::Refresh => Ok(()),
        Command::ConnectDevice { ifname } => cmds.connect_device(&ifname).await,
        Command::DisconnectDevice { ifname } => cmds.disconnect_device(&ifname).await,
        Command::ActivateProfile { uuid } => cmds.activate_profile(&uuid).await,
        Command::Reapply { ifname } => {
            // Re-activate whatever is active on the device: a fresh DHCP exchange.
            match nm_snap.devices.iter().find(|d| d.ifname == ifname).and_then(|d| d.active_uuid.clone()) {
                Some(uuid) => cmds.activate_profile(&uuid).await,
                None => cmds.connect_device(&ifname).await,
            }
        }
        Command::ForgetProfile { uuid } => {
            let id = nm_snap.profiles.iter().find(|(_, p)| p.uuid == uuid).map(|(_, p)| p.id.as_str());
            if id.is_some() && id == live.ov.connecting.as_deref() {
                live.stop_connecting();
            }
            if id.is_some() && id == live.ov.failed_ssid.as_deref() {
                live.ov.failed = None;
                live.ov.failed_ssid = None;
            }
            cmds.forget_profile(&uuid).await
        }
        Command::ApplyStatic(cfg) => {
            let previous = nm_snap.devices.iter().find(|d| d.ifname == cfg.ifname).and_then(|d| d.active_uuid.clone());
            match cmds.apply_static(&cfg).await {
                Ok(path) => {
                    live.trial_path = Some(path);
                    live.revert_uuid = previous.clone();
                    let prev_name = previous
                        .as_deref()
                        .and_then(|u| nm_snap.profiles.iter().find(|(_, p)| p.uuid == u))
                        .map(|(_, p)| p.id.clone());
                    live.ov.pending_apply = Some(nm::pending(&cfg.name, prev_name, now, safe_apply));
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        Command::KeepApply => {
            live.ov.pending_apply = None;
            live.trial_path = None;
            live.revert_uuid = None;
            Ok(())
        }
        Command::RevertApply => {
            revert(conn, nm_snap, live).await;
            Ok(())
        }
        Command::WifiSetEnabled(on) => {
            // Turned off in the middle of an attempt: nothing failed.
            if !on {
                live.stop_connecting();
            }
            cmds.wifi_set_enabled(on).await
        }
        Command::WifiScan => {
            // Opening the list asks for a scan; reopening it at once must not hammer
            // NetworkManager (the list is re-read either way).
            if live.scan_requested.is_some_and(|t| now.duration_since(t) < SCAN_MIN_GAP) {
                tracing::debug!("network: scan requested {:?} ago, not again yet", live.scan_requested.map(|t| now.duration_since(t)));
                Ok(())
            } else {
                live.scan_requested = Some(now);
                match cmds.wifi_scan().await {
                    Ok(()) => {
                        live.ov.scanning = true;
                        live.scan_until = Some(now + SCAN_MAX);
                        Ok(())
                    }
                    // NetworkManager's own rate limit / a scan already running: not an error
                    // worth showing, the list follows the scan that is going on.
                    Err(e) if e.contains("not allowed") || e.contains("in progress") => {
                        tracing::debug!("network: scan refused: {e}");
                        Ok(())
                    }
                    Err(e) => Err(e),
                }
            }
        }
        Command::WifiConnect { ssid, password } => {
            live.start_connecting(&ssid, now);
            let r = cmds.wifi_connect(&ssid, password.as_ref()).await;
            // `password` (Zeroizing) is dropped here.
            if r.is_err() {
                live.stop_connecting();
            }
            r
        }
        Command::WifiConnectHidden { ssid, password } => {
            live.start_connecting(&ssid, now);
            let r = cmds.wifi_connect_hidden(&ssid, password.as_ref()).await;
            if r.is_err() {
                live.stop_connecting();
            }
            r
        }
        Command::SetVpn { name, on } => cmds.set_vpn(&name, on).await,
        Command::WifiDisconnect => {
            live.stop_connecting();
            cmds.wifi_disconnect().await
        }
    };
    if let Err(e) = result {
        tracing::warn!("network: command failed: {e}");
        live.ov.error = Some(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// wlan0 in `state`, on the connection `on`.
    fn wifi_at(state: u32, on: Option<&str>) -> NmSnapshot {
        NmSnapshot {
            devices: vec![nm::NmDevice { path: "/d/2".into(), ifname: "wlan0".into(), dtype: nm::DEVICE_TYPE_WIFI, state, active_id: on.map(Into::into), active_uuid: on.map(|o| format!("u-{o}")) }],
            wifi: Some(nm::NmWifi { device_path: "/d/2".into(), ifname: "wlan0".into(), state, ..Default::default() }),
            ..Default::default()
        }
    }

    fn joining(ssid: &str, now: Instant) -> Live {
        Live { ov: Overlay { connecting: Some(ssid.into()), ..Default::default() }, connecting_since: Some(now), ..Default::default() }
    }

    #[test]
    fn a_refused_network_is_a_failure_also_when_another_one_takes_over() {
        // The device is in "failed" only for a moment: the next thing that is read can already
        // be the network NetworkManager went back to.
        for (state, on) in [(nm::DEV_FAILED, Some("cafe")), (nm::DEV_ACTIVATED, Some("SVETA")), (nm::DEV_PREPARE, Some("SVETA")), (nm::DEV_DISCONNECTED, None)] {
            let now = Instant::now();
            let mut live = joining("cafe", now);
            settle(&mut live, &wifi_at(nm::DEV_NEED_AUTH, Some("cafe")), now);
            assert_eq!((live.ov.connecting.as_deref(), &live.ov.failed), (Some("cafe"), &None));
            settle(&mut live, &wifi_at(state, on), now);
            assert!(live.ov.connecting.is_none(), "{state} {on:?}");
            assert!(live.ov.failed.is_some(), "{state} {on:?}: the failure was lost");
            assert_eq!(live.ov.failed_ssid.as_deref(), Some("cafe"));
            // It stays until the network lets us in.
            settle(&mut live, &wifi_at(nm::DEV_ACTIVATED, Some("SVETA")), now);
            assert!(live.ov.failed.is_some());
            settle(&mut live, &wifi_at(nm::DEV_ACTIVATED, Some("cafe")), now);
            assert_eq!((&live.ov.failed, &live.ov.failed_ssid), (&None, &None));
        }
    }

    #[test]
    fn the_network_before_does_not_end_the_attempt() {
        let now = Instant::now();
        let mut live = joining("cafe", now);
        // Asked, but the device still is, or was, on the old one.
        for (state, on) in [(nm::DEV_ACTIVATED, Some("SVETA")), (110, Some("SVETA")), (nm::DEV_DISCONNECTED, None), (nm::DEV_PREPARE, Some("cafe"))] {
            settle(&mut live, &wifi_at(state, on), now);
            assert_eq!((live.ov.connecting.as_deref(), &live.ov.failed), (Some("cafe"), &None), "{state} {on:?}");
        }
        settle(&mut live, &wifi_at(nm::DEV_ACTIVATED, Some("cafe")), now);
        assert_eq!((&live.ov.connecting, &live.ov.failed), (&None, &None));
    }

    fn signal(path: &str, iface: &str, member: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> Message {
        Message::signal(path, iface, member).unwrap().build(body).unwrap()
    }

    #[test]
    fn signals_are_classified() {
        let props: std::collections::HashMap<&str, zbus::zvariant::Value<'_>> = std::collections::HashMap::new();
        let pc = signal("/org/freedesktop/NetworkManager/AccessPoint/7", "org.freedesktop.DBus.Properties", "PropertiesChanged", &("org.freedesktop.NetworkManager.AccessPoint", props, Vec::<&str>::new()));
        assert_eq!(classify(&pc), SIG_DIRTY);
        let added = signal("/org/freedesktop/NetworkManager/Devices/3", "org.freedesktop.NetworkManager.Device.Wireless", "AccessPointAdded", &(zbus::zvariant::ObjectPath::try_from("/org/freedesktop/NetworkManager/AccessPoint/9").unwrap(),));
        assert_eq!(classify(&added), SIG_DIRTY);
        let owner = |new: &str| signal("/org/freedesktop/DBus", DBUS, "NameOwnerChanged", &(nm::NM, ":1.4", new));
        assert_eq!(classify(&owner("")), SIG_NM_GONE);
        assert_eq!(classify(&owner(":1.99")), SIG_NM_BACK);
        let other = signal("/org/freedesktop/DBus", DBUS, "NameOwnerChanged", &("org.bluez", "", ":1.5"));
        assert_eq!(classify(&other), 0);
        let sleep = |going: bool| signal("/org/freedesktop/login1", "org.freedesktop.login1.Manager", "PrepareForSleep", &(going,));
        assert_eq!(classify(&sleep(true)), SIG_SLEEP);
        assert_eq!(classify(&sleep(false)), SIG_RESUMED);
    }

    #[test]
    fn failures_warn_once_per_kind_until_recovery() {
        let mut w = Warned::default();
        assert!(!w.recovered(), "nothing to recover from");
        assert!(w.failed("io:TimedOut", &"first"));
        assert!(!w.failed("io:TimedOut", &"again"), "the same kind is not repeated");
        assert!(w.failed("org.freedesktop.DBus.Error.ServiceUnknown", &"other kind"));
        assert!(w.recovered());
        assert!(w.failed("io:TimedOut", &"after recovery it is news again"));
    }

    #[test]
    fn error_kinds_are_short_and_stable() {
        let io = zbus::Error::InputOutput(Arc::new(std::io::Error::new(std::io::ErrorKind::TimedOut, "x")));
        assert_eq!(error_kind(&io), "io:TimedOut");
        assert!(connection_failed(&io));
        let fdo = zbus::Error::FDO(Box::new(zbus::fdo::Error::ServiceUnknown("gone".into())));
        assert_eq!(error_kind(&fdo), "fdo:ServiceUnknown");
        assert!(!connection_failed(&fdo));
    }

    #[test]
    fn deadline_turns_a_hang_into_an_error() {
        let r: zbus::Result<()> = smol::block_on(deadline(Duration::from_millis(20), std::future::pending()));
        assert_eq!(error_kind(&r.unwrap_err()), "io:TimedOut");
    }
}
