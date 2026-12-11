//! The BlueZ session: object cache, signals, agent requests, commands.

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use futures_lite::StreamExt as _;
use smol::{LocalExecutor, future::or};
use zbus::{
    Connection, Message, MessageStream,
    message::Type as MsgType,
    zvariant::{ObjectPath, OwnedObjectPath, Value},
};

use crate::{
    Options,
    agent::{AGENT_PATH, Agent, AgentEv, AgentReq, CAPABILITY},
    derive::{self, ADAPTER, DEVICE, Interfaces, Objects, Props},
    model::{BluetoothState, Busy, Command, PROMPT_SECS, PairingKind, PairingReply, PairingRequest, SCAN_SECS},
};

pub const BLUEZ: &str = "org.bluez";
const OBJMAN: &str = "org.freedesktop.DBus.ObjectManager";
const PROPS: &str = "org.freedesktop.DBus.Properties";

/// Where the connection comes from.
pub enum Source {
    /// The system bus, reconnecting with back-off.
    System,
    /// One given connection (a peer-to-peer one to a mock, in tests). No reconnection.
    Conn(Connection),
}

enum End {
    Closed,
    Lost,
}

/// The service: the BlueZ session (or the mock) behind a relay that keeps what outlives a
/// session — the 24 h battery history and the status-bar pins — and stamps it on every
/// snapshot.
pub(crate) async fn run(commands: Receiver<Command>, state: Sender<BluetoothState>, opts: Options) {
    let (inner_tx, inner_rx) = async_channel::unbounded::<Command>();
    let (snap_tx, snap_rx) = async_channel::bounded::<BluetoothState>(1);
    let prefs = opts.prefs.clone();
    let inner = run_inner(inner_rx, snap_tx, opts);
    let relay = async move {
        let mut extras = Extras::load(prefs);
        let mut last: Option<BluetoothState> = None;
        loop {
            enum E {
                Cmd(Command),
                Snap(Box<BluetoothState>),
                Closed,
            }
            let e = or(async { commands.recv().await.map_or(E::Closed, E::Cmd) }, async {
                snap_rx.recv().await.map_or(E::Closed, |s| E::Snap(Box::new(s)))
            })
            .await;
            match e {
                E::Cmd(Command::SetPinned { address, pinned }) => {
                    extras.set_pinned(&address, pinned, last.as_ref());
                    if let Some(s) = &last {
                        let _ = state.force_send(extras.stamp(s.clone()));
                    }
                }
                E::Cmd(c) => {
                    let _ = inner_tx.send(c).await;
                }
                E::Snap(s) => {
                    extras.observe(&s, crate::battery::unix_now());
                    let _ = state.force_send(extras.stamp((*s).clone()));
                    last = Some(*s);
                }
                E::Closed => return,
            }
        }
    };
    // Both end by themselves: the relay when the shell drops the handle (which closes the
    // inner commands) or when the inner side is done (after its last snapshot went out).
    futures_lite::future::zip(inner, relay).await;
}

/// "Show in status bar" choices as saved in [`crate::PREFS_FILE`].
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Prefs {
    pinned: Vec<String>,
    hidden: Vec<String>,
}

/// History (for the life of the shell, across BlueZ restarts) and the status-bar choices
/// (saved to disk, so they outlive the shell).
#[derive(Default)]
struct Extras {
    history: std::collections::BTreeMap<String, Vec<crate::battery::BatterySample>>,
    /// `None` while there is no saved file and the user changed nothing: the source's own
    /// pins (a mock scenario's) show.
    prefs: Option<Prefs>,
    path: Option<std::path::PathBuf>,
    seeded: bool,
}

impl Extras {
    fn load(path: Option<std::path::PathBuf>) -> Self {
        let prefs = path.as_deref().and_then(|p| match std::fs::read(p) {
            Ok(bytes) => serde_json::from_slice::<Prefs>(&bytes)
                .inspect_err(|e| tracing::warn!("bluetooth: {}: {e}; ignoring it", p.display()))
                .ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                tracing::warn!("bluetooth: {}: {e}", p.display());
                None
            }
        });
        Self { prefs, path, ..Self::default() }
    }

    fn observe(&mut self, s: &BluetoothState, now: u64) {
        // a canned scenario brings a made-up past
        if !self.seeded && !s.history.is_empty() {
            self.history = s.history.clone();
        }
        self.seeded |= s.available;
        for d in &s.devices {
            if d.connected
                && let Some(level) = d.level()
            {
                crate::battery::record(&mut self.history, &d.address, level, d.charging, now);
            }
        }
    }

    /// On: pinned (and no longer hidden). Off: hidden (and no longer pinned); for a
    /// non-audio device that is the same as not pinned, and it keeps a device that later
    /// turns out to be audio out of the bar too. Saved at once.
    fn set_pinned(&mut self, address: &str, on: bool, last: Option<&BluetoothState>) {
        let p = self.prefs.get_or_insert_with(|| last.map(|s| Prefs { pinned: s.pinned.clone(), hidden: s.hidden.clone() }).unwrap_or_default());
        p.pinned.retain(|a| !a.eq_ignore_ascii_case(address));
        p.hidden.retain(|a| !a.eq_ignore_ascii_case(address));
        if on { &mut p.pinned } else { &mut p.hidden }.push(address.to_string());
        if let Some(path) = &self.path {
            let json = serde_json::to_vec_pretty(p).unwrap_or_default();
            if let Err(e) = ashd_tokens::state::write_atomic(path, &json) {
                tracing::warn!("bluetooth: saving {}: {e}", path.display());
            }
        }
    }

    fn stamp(&self, mut s: BluetoothState) -> BluetoothState {
        s.history = self.history.clone();
        if let Some(p) = &self.prefs {
            s.pinned = p.pinned.clone();
            s.hidden = p.hidden.clone();
        }
        s
    }
}

async fn run_inner(commands: Receiver<Command>, state: Sender<BluetoothState>, opts: Options) {
    if let Some(name) = opts.mock.as_deref() {
        crate::mock::run(name, commands, state).await;
        return;
    }
    let fake = opts.fake_commands;
    let mut once = match opts.source {
        Source::Conn(c) => Some(c),
        Source::System => None,
    };
    let system = once.is_none();
    let mut backoff = Duration::from_millis(500);
    let _ = state.force_send(BluetoothState::default());
    loop {
        while commands.try_recv().is_ok() {}
        let conn = if system { Connection::system().await } else { once.take().ok_or_else(|| zbus::Error::Failure("no more connections".into())) };
        let end = match conn {
            Ok(conn) => match session(&conn, &commands, &state, fake).await {
                Ok(end) => {
                    backoff = Duration::from_millis(500);
                    end
                }
                Err(e) => {
                    tracing::debug!("bluetooth: {e}");
                    End::Lost
                }
            },
            Err(e) => {
                tracing::debug!("bluetooth: cannot connect: {e}");
                End::Lost
            }
        };
        let _ = state.force_send(BluetoothState::default());
        if matches!(end, End::Closed) || !system {
            return;
        }
        // BlueZ may simply not be installed: look again now and then, cheaply.
        let closed = or(
            async {
                smol::Timer::after(backoff).await;
                false
            },
            async {
                while commands.recv().await.is_ok() {}
                true
            },
        )
        .await;
        if closed {
            return;
        }
        backoff = (backoff * 2).min(Duration::from_secs(30));
    }
}

enum Ev {
    Cmd(Command),
    CmdsClosed,
    Msg(Message),
    Agent(AgentEv),
    /// BlueZ went away (owner lost) or the connection dropped.
    Gone,
    /// BlueZ (re)appeared: reload everything.
    Reload,
    Done(Done),
    /// UPower's devices changed: read them again.
    Upower,
}

/// A finished background operation.
struct Done {
    /// Device it was about; also the `busy` key.
    path: Option<String>,
    what: &'static str,
    result: Result<(), String>,
    kind: DoneKind,
}

enum DoneKind {
    Plain,
    Discovery,
    Pair,
}

struct Session {
    objects: Objects,
    busy: HashMap<String, Busy>,
    pairing: Option<(PairingRequest, Sender<PairingReply>, Instant)>,
    pair_seq: u64,
    /// Devices the user started pairing with: "just works" is accepted for these only.
    initiated: HashSet<String>,
    pairs_in_flight: usize,
    scan_deadline: Option<Instant>,
    error: Option<String>,
    /// UPower's devices (empty without UPower or on a peer-to-peer connection).
    upower: Vec<ashd_svc_upower::UpDevice>,
}

impl Session {
    fn state(&self) -> BluetoothState {
        let mut s = derive::state_with(&self.objects, &self.busy, &self.upower);
        s.pairing = self.pairing.as_ref().map(|(p, _, _)| p.clone());
        s.error = self.error.clone();
        s.scan_deadline = self.scan_deadline;
        s
    }

    fn device_name(&self, path: &str) -> (String, String) {
        let p = self.objects.get(path).and_then(|i| i.get(DEVICE));
        let text = |k: &str| p.and_then(|p| p.get(k)).and_then(|v| v.downcast_ref::<&str>().ok().map(str::to_string));
        let address = text("Address").unwrap_or_default();
        let name = text("Alias").or_else(|| text("Name")).unwrap_or_else(|| address.clone());
        (address, name)
    }

    fn adapter_path(&self) -> Option<String> {
        derive::adapter_of(&self.objects).map(|a| a.path)
    }

    fn handle_message(&mut self, msg: &Message) {
        let header = msg.header();
        let (Some(path), Some(member)) = (header.path().map(|p| p.to_string()), header.member().map(|m| m.to_string())) else { return };
        let body = msg.body();
        match member.as_str() {
            "PropertiesChanged" => {
                if let Ok((iface, changed, invalidated)) = body.deserialize::<(String, Props, Vec<String>)>()
                    && path.starts_with("/org/bluez")
                {
                    derive::apply_changed(&mut self.objects, &path, &iface, changed, &invalidated);
                }
            }
            "InterfacesAdded" => {
                if let Ok((p, ifs)) = body.deserialize::<(OwnedObjectPath, Interfaces)>()
                    && p.as_str().starts_with("/org/bluez")
                {
                    self.objects.entry(p.to_string()).or_default().extend(ifs);
                }
            }
            "InterfacesRemoved" => {
                if let Ok((p, names)) = body.deserialize::<(OwnedObjectPath, Vec<String>)>() {
                    let key = p.to_string();
                    if let Some(entry) = self.objects.get_mut(&key) {
                        for n in names {
                            entry.remove(&n);
                        }
                        if entry.is_empty() {
                            self.objects.remove(&key);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

async fn call(conn: &Connection, path: &str, iface: &str, method: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> Result<Message, String> {
    let p = ObjectPath::try_from(path).map_err(|e| e.to_string())?;
    conn.call_method(Some(BLUEZ), p, Some(iface), method, body).await.map_err(|e| e.to_string())
}

async fn set_prop(conn: &Connection, path: &str, iface: &str, name: &str, value: Value<'_>) -> Result<(), String> {
    call(conn, path, PROPS, "Set", &(iface, name, value)).await.map(|_| ())
}

async fn load(conn: &Connection) -> zbus::Result<Objects> {
    let reply = conn.call_method(Some(BLUEZ), "/", Some(OBJMAN), "GetManagedObjects", &()).await?;
    let all: HashMap<OwnedObjectPath, Interfaces> = reply.body().deserialize()?;
    Ok(all.into_iter().map(|(p, i)| (p.to_string(), i)).collect())
}

/// Strip the D-Bus noise from an error for the status line.
fn short_error(e: &str) -> String {
    // `org.freedesktop.DBus.Error.Failed: Page Timeout` → `Page Timeout`
    let msg = e.rsplit(": ").next().unwrap_or(e);
    let msg = msg.trim_matches(|c| c == '"' || c == '\'' || c == ' ');
    if msg.is_empty() { e.to_string() } else { msg.to_string() }
}

fn spawn_op<F>(ex: &LocalExecutor<'_>, tx: &Sender<Ev>, path: Option<String>, what: &'static str, kind: DoneKind, fut: F)
where
    F: Future<Output = Result<(), String>> + 'static,
{
    let tx = tx.clone();
    ex.spawn(async move {
        let result = fut.await;
        let _ = tx.send(Ev::Done(Done { path, what, result, kind })).await;
    })
    .detach();
}

async fn session(conn: &Connection, commands: &Receiver<Command>, state: &Sender<BluetoothState>, fake: bool) -> zbus::Result<End> {
    let objects = load(conn).await?;
    let (tx, rx) = async_channel::unbounded::<Ev>();
    let ex = LocalExecutor::new();

    // The agent object is served from the start, but only registered with BlueZ while a
    // pairing the user started is in flight.
    let (agent_tx, agent_rx) = async_channel::unbounded::<AgentEv>();
    conn.object_server().at(AGENT_PATH, Agent { events: agent_tx }).await?;
    ex.spawn({
        let tx = tx.clone();
        async move {
            while let Ok(e) = agent_rx.recv().await {
                if tx.send(Ev::Agent(e)).await.is_err() {
                    break;
                }
            }
        }
    })
    .detach();

    // Signals: restrict to BlueZ's sender on a real bus (peer-to-peer has no names).
    let on_bus = conn.unique_name().is_some();
    let mut props_rule = zbus::MatchRule::builder().msg_type(MsgType::Signal).interface(PROPS)?.member("PropertiesChanged")?.path_namespace("/org/bluez")?;
    let mut objman_rule = zbus::MatchRule::builder().msg_type(MsgType::Signal).interface(OBJMAN)?.path("/")?;
    if on_bus {
        props_rule = props_rule.sender(BLUEZ)?;
        objman_rule = objman_rule.sender(BLUEZ)?;
    }
    let props_s = MessageStream::for_match_rule(props_rule.build(), conn, Some(256)).await?;
    let objman_s = MessageStream::for_match_rule(objman_rule.build(), conn, Some(64)).await?;
    for mut s in [props_s, objman_s] {
        let tx = tx.clone();
        ex.spawn(async move {
            while let Some(m) = s.next().await {
                if let Ok(m) = m
                    && tx.send(Ev::Msg(m)).await.is_err()
                {
                    return;
                }
            }
            let _ = tx.send(Ev::Gone).await;
        })
        .detach();
    }
    // UPower: its peripheral devices add the charging state; any change of theirs (or a
    // device coming / going) re-reads the list.
    if on_bus {
        let rules = [
            zbus::MatchRule::builder().msg_type(MsgType::Signal).sender(ashd_svc_upower::UPOWER)?.interface(PROPS)?.member("PropertiesChanged")?.path_namespace(ashd_svc_upower::DEVICES_PATH)?.build(),
            zbus::MatchRule::builder().msg_type(MsgType::Signal).sender(ashd_svc_upower::UPOWER)?.interface(ashd_svc_upower::UPOWER)?.path(ashd_svc_upower::PATH)?.build(),
        ];
        for rule in rules {
            let Ok(mut st) = MessageStream::for_match_rule(rule, conn, Some(32)).await else { continue };
            let tx = tx.clone();
            ex.spawn(async move {
                while let Some(m) = st.next().await {
                    if m.is_ok() && tx.send(Ev::Upower).await.is_err() {
                        return;
                    }
                }
            })
            .detach();
        }
    }
    if on_bus {
        let dbus = zbus::fdo::DBusProxy::new(conn).await?;
        let mut owner = dbus.receive_name_owner_changed_with_args(&[(0, BLUEZ)]).await?;
        ex.spawn({
            let tx = tx.clone();
            async move {
                while let Some(sig) = owner.next().await {
                    let ev = match sig.args() {
                        Ok(a) if a.new_owner.is_some() => Ev::Reload,
                        _ => Ev::Gone,
                    };
                    let _ = tx.send(ev).await;
                }
            }
        })
        .detach();
    }
    ex.spawn({
        let tx = tx.clone();
        let commands = commands.clone();
        async move {
            while let Ok(c) = commands.recv().await {
                if tx.send(Ev::Cmd(c)).await.is_err() {
                    return;
                }
            }
            let _ = tx.send(Ev::CmdsClosed).await;
        }
    })
    .detach();

    let mut s = Session {
        objects,
        busy: HashMap::new(),
        pairing: None,
        pair_seq: 0,
        initiated: HashSet::new(),
        pairs_in_flight: 0,
        scan_deadline: None,
        error: None,
        upower: if on_bus { ashd_svc_upower::devices(conn).await.unwrap_or_default() } else { Vec::new() },
    };
    let mut last = s.state();
    let _ = state.force_send(last.clone());

    let main = async {
        loop {
            // Wake for the next deadline (discovery auto-stop, unanswered prompt).
            let next = [s.scan_deadline, s.pairing.as_ref().map(|(_, _, d)| *d)].into_iter().flatten().min();
            let ev = or(async { rx.recv().await.ok() }, async {
                match next {
                    Some(t) => smol::Timer::at(t).await,
                    None => std::future::pending().await,
                };
                None
            })
            .await;
            let mut batch = Vec::new();
            let mut upower_dirty = false;
            if let Some(e) = ev {
                batch.push(e);
                // Coalesce bursts (RSSI updates while scanning).
                while let Ok(e) = rx.try_recv() {
                    batch.push(e);
                }
            }
            for e in batch {
                match e {
                    Ev::CmdsClosed => return End::Closed,
                    Ev::Gone => return End::Lost,
                    Ev::Reload => match load(conn).await {
                        Ok(o) => s.objects = o,
                        Err(_) => return End::Lost,
                    },
                    Ev::Msg(m) => s.handle_message(&m),
                    Ev::Agent(a) => on_agent(&mut s, a),
                    Ev::Done(d) => on_done(&mut s, conn, &ex, &tx, d),
                    Ev::Cmd(c) => on_command(&mut s, conn, &ex, &tx, c, fake).await,
                    Ev::Upower => upower_dirty = true,
                }
            }
            if upower_dirty {
                s.upower = ashd_svc_upower::devices(conn).await.unwrap_or_default();
            }
            let now = Instant::now();
            if s.scan_deadline.is_some_and(|t| now >= t) {
                s.scan_deadline = None;
                if let Some(a) = s.adapter_path() {
                    let conn = conn.clone();
                    spawn_op(&ex, &tx, None, "stop scan", DoneKind::Plain, async move { call(&conn, &a, "org.bluez.Adapter1", "StopDiscovery", &()).await.map(|_| ()) });
                }
            }
            if s.pairing.as_ref().is_some_and(|(_, _, d)| now >= *d) {
                s.pairing = None;
            }
            let cur = s.state();
            if cur != last {
                last = cur.clone();
                let _ = state.force_send(cur);
            }
        }
    };
    Ok(ex.run(main).await)
}

fn on_agent(s: &mut Session, ev: AgentEv) {
    let AgentEv::Request { device, req, reply } = ev else {
        s.pairing = None;
        return;
    };
    let (address, name) = s.device_name(&device);
    let kind = match req {
        AgentReq::RequestAuthorization | AgentReq::AuthorizeService { .. } if s.initiated.contains(&device) => {
            // "Just works" for the device the user is pairing with.
            let _ = reply.try_send(PairingReply::Accept);
            return;
        }
        AgentReq::RequestAuthorization => PairingKind::Authorize,
        AgentReq::AuthorizeService { uuid } => PairingKind::AuthorizeService { uuid },
        AgentReq::RequestConfirmation { passkey } => PairingKind::Confirm { passkey },
        AgentReq::DisplayPasskey { passkey, entered } => PairingKind::DisplayPasskey { passkey, entered },
        AgentReq::DisplayPinCode { pin } => PairingKind::DisplayPin { pin },
        AgentReq::RequestPinCode => PairingKind::RequestPin,
        AgentReq::RequestPasskey => PairingKind::RequestPasskey,
    };
    // A display update replaces the previous display prompt of the same device and keeps
    // its number.
    let seq = match &s.pairing {
        Some((p, _, _)) if !kind.needs_answer() && !p.kind.needs_answer() && p.path == device => p.seq,
        _ => {
            s.pair_seq += 1;
            s.pair_seq
        }
    };
    s.pairing = Some((PairingRequest { seq, path: device, address, name, kind }, reply, Instant::now() + Duration::from_secs(PROMPT_SECS)));
}

fn on_done(s: &mut Session, conn: &Connection, ex: &LocalExecutor<'_>, tx: &Sender<Ev>, d: Done) {
    if let Some(p) = &d.path {
        s.busy.remove(p);
    }
    match d.kind {
        DoneKind::Discovery if d.result.is_ok() => s.scan_deadline = Some(Instant::now() + Duration::from_secs(SCAN_SECS)),
        DoneKind::Pair => {
            s.pairs_in_flight = s.pairs_in_flight.saturating_sub(1);
            if let Some(p) = &d.path {
                s.initiated.remove(p);
            }
            // Display prompts end with the pairing.
            if s.pairing.as_ref().is_some_and(|(p, _, _)| !p.kind.needs_answer()) {
                s.pairing = None;
            }
            if s.pairs_in_flight == 0 {
                let conn = conn.clone();
                spawn_op(ex, tx, None, "unregister agent", DoneKind::Plain, async move {
                    call(&conn, "/org/bluez", "org.bluez.AgentManager1", "UnregisterAgent", &(ObjectPath::try_from(AGENT_PATH).map_err(|e| e.to_string())?,))
                        .await
                        .map(|_| ())
                });
            }
        }
        _ => {}
    }
    match d.result {
        Ok(()) => s.error = None,
        Err(e) => {
            // The agent unregistering after a rejected pairing is not worth a message.
            if d.what != "unregister agent" && d.what != "stop scan" {
                let e = short_error(&e);
                tracing::warn!("bluetooth: {} failed: {e}", d.what);
                s.error = Some(format!("{}: {e}", d.what));
            }
        }
    }
}

async fn on_command(s: &mut Session, conn: &Connection, ex: &LocalExecutor<'_>, tx: &Sender<Ev>, cmd: Command, fake: bool) {
    match &cmd {
        Command::Refresh => {
            if let Ok(o) = load(conn).await {
                s.objects = o;
            }
            return;
        }
        Command::PairingReply { seq, reply } => {
            if s.pairing.as_ref().is_some_and(|(p, _, _)| p.seq == *seq)
                && let Some((_, answer, _)) = s.pairing.take()
            {
                let _ = answer.try_send(reply.clone());
            }
            return;
        }
        _ if fake => {
            tracing::warn!(target: "ashd_svc_bluetooth::fake", "ASHD_NESTED: would run {cmd:?}");
            return;
        }
        _ => {}
    }
    s.error = None;
    let conn = conn.clone();
    let adapter = s.adapter_path();
    match cmd {
        Command::SetPowered(on) => {
            let Some(a) = adapter else { return };
            spawn_op(ex, tx, None, "power", DoneKind::Plain, async move { set_prop(&conn, &a, ADAPTER, "Powered", Value::from(on)).await });
        }
        Command::StartDiscovery => {
            let Some(a) = adapter else { return };
            spawn_op(ex, tx, None, "scan", DoneKind::Discovery, async move { call(&conn, &a, "org.bluez.Adapter1", "StartDiscovery", &()).await.map(|_| ()) });
        }
        Command::StopDiscovery => {
            let Some(a) = adapter else { return };
            s.scan_deadline = None;
            spawn_op(ex, tx, None, "stop scan", DoneKind::Plain, async move { call(&conn, &a, "org.bluez.Adapter1", "StopDiscovery", &()).await.map(|_| ()) });
        }
        Command::Connect { path } => {
            s.busy.insert(path.clone(), Busy::Connecting);
            let p = path.clone();
            spawn_op(ex, tx, Some(path), "connect", DoneKind::Plain, async move { call(&conn, &p, DEVICE, "Connect", &()).await.map(|_| ()) });
        }
        Command::Disconnect { path } => {
            s.busy.insert(path.clone(), Busy::Disconnecting);
            let p = path.clone();
            spawn_op(ex, tx, Some(path), "disconnect", DoneKind::Plain, async move { call(&conn, &p, DEVICE, "Disconnect", &()).await.map(|_| ()) });
        }
        Command::SetTrusted { path, trusted } => {
            spawn_op(ex, tx, None, "trust", DoneKind::Plain, async move { set_prop(&conn, &path, DEVICE, "Trusted", Value::from(trusted)).await });
        }
        Command::Remove { path } => {
            let Some(a) = adapter else { return };
            spawn_op(ex, tx, None, "forget", DoneKind::Plain, async move {
                let p = ObjectPath::try_from(path.as_str()).map_err(|e| e.to_string())?;
                call(&conn, &a, "org.bluez.Adapter1", "RemoveDevice", &(p,)).await.map(|_| ())
            });
        }
        Command::Pair { path } => {
            s.busy.insert(path.clone(), Busy::Pairing);
            s.initiated.insert(path.clone());
            s.pairs_in_flight += 1;
            let p = path.clone();
            spawn_op(ex, tx, Some(path), "pair", DoneKind::Pair, async move {
                let agent = ObjectPath::try_from(AGENT_PATH).map_err(|e| e.to_string())?;
                // "AlreadyExists" (registered by an earlier pairing in flight) is fine.
                let _ = call(&conn, "/org/bluez", "org.bluez.AgentManager1", "RegisterAgent", &(agent.clone(), CAPABILITY)).await;
                let _ = call(&conn, "/org/bluez", "org.bluez.AgentManager1", "RequestDefaultAgent", &(agent,)).await;
                call(&conn, &p, DEVICE, "Pair", &()).await?;
                // Paired by the user's own action: trust and connect as well.
                set_prop(&conn, &p, DEVICE, "Trusted", Value::from(true)).await?;
                call(&conn, &p, DEVICE, "Connect", &()).await.map(|_| ())
            });
        }
        Command::PairingReply { .. } | Command::Refresh | Command::SetPinned { .. } => {}
    }
}

#[cfg(test)]
mod prefs_tests {
    use super::*;

    #[test]
    fn status_bar_choices_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("ashd-bt-prefs-{}", std::process::id()));
        let path = dir.join(crate::PREFS_FILE);
        let _ = std::fs::remove_dir_all(&dir);
        let mut e = Extras::load(Some(path.clone()));
        assert!(e.prefs.is_none(), "no file: the source's own pins apply");
        e.set_pinned("AA:BB", true, None);
        e.set_pinned("CC:DD", false, None);
        e.set_pinned("aa:bb", false, None); // same device, other case: moves to hidden
        let back = Extras::load(Some(path)).prefs.unwrap();
        assert_eq!(back, Prefs { pinned: vec![], hidden: vec!["CC:DD".into(), "aa:bb".into()] });
        let s = Extras::load(Some(dir.join(crate::PREFS_FILE))).stamp(BluetoothState::default());
        assert!(s.is_hidden("AA:BB") && !s.is_pinned("AA:BB"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
