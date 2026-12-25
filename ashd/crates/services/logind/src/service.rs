//! The login1 session: proxies, event merging, command execution.

use std::future::Future;

use async_channel::{Receiver, Sender};
use futures_lite::StreamExt as _;
use smol::{LocalExecutor, future::or};
use zbus::{Connection, zvariant::OwnedObjectPath};

use crate::{
    Command, Inhibitor, LogindState, RETRY_MAX, RETRY_MIN,
    awake::{Giver, Keeper, LidSwitch},
};

#[zbus::proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
pub(crate) trait Manager {
    fn can_suspend(&self) -> zbus::Result<String>;
    fn can_hibernate(&self) -> zbus::Result<String>;
    fn can_reboot(&self) -> zbus::Result<String>;
    fn can_power_off(&self) -> zbus::Result<String>;
    fn get_session(&self, id: &str) -> zbus::Result<OwnedObjectPath>;
    #[zbus(name = "GetSessionByPID")]
    fn get_session_by_pid(&self, pid: u32) -> zbus::Result<OwnedObjectPath>;
    fn list_inhibitors(&self) -> zbus::Result<Vec<(String, String, String, String, u32, u32)>>;
    fn suspend(&self, interactive: bool) -> zbus::Result<()>;
    fn hibernate(&self, interactive: bool) -> zbus::Result<()>;
    fn reboot(&self, interactive: bool) -> zbus::Result<()>;
    fn power_off(&self, interactive: bool) -> zbus::Result<()>;
    fn inhibit(&self, what: &str, who: &str, why: &str, mode: &str) -> zbus::Result<zbus::zvariant::OwnedFd>;
    #[zbus(property(emits_changed_signal = "false"))]
    fn handle_lid_switch(&self) -> zbus::Result<String>;
    #[zbus(property(emits_changed_signal = "false"))]
    fn handle_lid_switch_external_power(&self) -> zbus::Result<String>;
    #[zbus(property(emits_changed_signal = "false"))]
    fn handle_lid_switch_docked(&self) -> zbus::Result<String>;
    #[zbus(signal)]
    fn prepare_for_sleep(&self, start: bool) -> zbus::Result<()>;
}

#[zbus::proxy(interface = "org.freedesktop.login1.Session", default_service = "org.freedesktop.login1")]
trait Session {
    fn lock(&self) -> zbus::Result<()>;
    fn terminate(&self) -> zbus::Result<()>;
    fn set_locked_hint(&self, hint: bool) -> zbus::Result<()>;
    #[zbus(property)]
    fn locked_hint(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn idle_hint(&self) -> zbus::Result<bool>;
    #[zbus(signal, name = "Lock")]
    fn lock_signal(&self) -> zbus::Result<()>;
    #[zbus(signal, name = "Unlock")]
    fn unlock_signal(&self) -> zbus::Result<()>;
}

pub(crate) struct Config {
    pub session_id: Option<String>,
    pub fake_power: bool,
    pub keeper: Keeper,
    /// The kernel knows a lid switch.
    pub lid: bool,
}

enum End {
    Closed,
    Lost,
}

pub(crate) async fn run<F, Fut>(commands: Receiver<Command>, state: Sender<LogindState>, mut cfg: Config, mut connect: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = zbus::Result<Connection>>,
{
    let mut backoff = RETRY_MIN;
    if cfg.fake_power {
        // no logind needed for what is only logged
        let lid = cfg.keeper.mock_lid();
        cfg.keeper.set_lid(lid);
        cfg.keeper.restore(&Giver::Fake).await;
    }
    let away = |k: &Keeper| LogindState { awake: k.state(), ..Default::default() };
    let _ = state.force_send(away(&cfg.keeper));
    loop {
        while let Ok(cmd) = commands.try_recv() {
            if let Command::SetAwake(want) = cmd {
                cfg.keeper.waiting = Some(want);
            }
        }
        let end = match connect().await {
            Ok(conn) => match session(&conn, &commands, &state, &mut cfg).await {
                Ok(end) => {
                    backoff = RETRY_MIN;
                    end
                }
                Err(e) => {
                    tracing::debug!("logind: {e}");
                    End::Lost
                }
            },
            Err(e) => {
                tracing::debug!("logind: cannot connect: {e}");
                End::Lost
            }
        };
        cfg.keeper.catch_up(if cfg.fake_power { &Giver::Fake } else { &Giver::Nobody }).await;
        let _ = state.force_send(away(&cfg.keeper));
        if matches!(end, End::Closed) {
            return;
        }
        let closed = or(
            async {
                smol::Timer::after(backoff).await;
                false
            },
            async {
                while let Ok(cmd) = commands.recv().await {
                    if offline(cmd, &mut cfg).await {
                        let _ = state.force_send(away(&cfg.keeper));
                    }
                }
                true
            },
        )
        .await;
        if closed {
            return;
        }
        backoff = (backoff * 2).min(RETRY_MAX);
    }
}

/// Without logind only "stay awake" has an answer: in the test session, and to say why not.
async fn offline(cmd: Command, cfg: &mut Config) -> bool {
    let Command::SetAwake(want) = cmd else { return false };
    let giver = if cfg.fake_power { Giver::Fake } else { Giver::Nobody };
    cfg.keeper.set(want, &giver).await;
    true
}

/// What logind does when the lid closes.
async fn read_lid(mgr: &ManagerProxy<'_>) -> LidSwitch {
    LidSwitch {
        battery: mgr.handle_lid_switch().await.unwrap_or_default(),
        charger: mgr.handle_lid_switch_external_power().await.unwrap_or_default(),
        docked: mgr.handle_lid_switch_docked().await.unwrap_or_default(),
    }
}

enum Ev {
    Cmd(Command),
    CmdsClosed,
    Lock,
    Unlock,
    Sleep(bool),
    Locked(bool),
    Idle(bool),
    /// A stream ended: the bus connection is gone.
    Gone,
}

fn can(answer: &str) -> bool {
    matches!(answer, "yes" | "challenge")
}

async fn read_caps(mgr: &ManagerProxy<'_>, st: &mut LogindState) {
    st.can_suspend = mgr.can_suspend().await.is_ok_and(|a| can(&a));
    st.can_hibernate = mgr.can_hibernate().await.is_ok_and(|a| can(&a));
    st.can_reboot = mgr.can_reboot().await.is_ok_and(|a| can(&a));
    st.can_power_off = mgr.can_power_off().await.is_ok_and(|a| can(&a));
}

async fn read_inhibitors(mgr: &ManagerProxy<'_>) -> Vec<Inhibitor> {
    match mgr.list_inhibitors().await {
        Ok(v) => v
            .into_iter()
            .map(|(what, who, why, mode, uid, pid)| Inhibitor { what, who, why, mode, uid, pid })
            .collect(),
        Err(e) => {
            tracing::debug!("logind: ListInhibitors: {e}");
            Vec::new()
        }
    }
}

async fn session(conn: &Connection, commands: &Receiver<Command>, state: &Sender<LogindState>, cfg: &mut Config) -> zbus::Result<End> {
    let mgr = ManagerProxy::new(conn).await?;
    let fake = cfg.fake_power;
    let giver = if fake { Giver::Fake } else { Giver::Logind(&mgr) };
    if !fake {
        // First of all: the machine may be about to sleep.
        cfg.keeper.set_lid(if cfg.lid { Some(read_lid(&mgr).await) } else { None });
        cfg.keeper.restore(&giver).await;
    }
    cfg.keeper.catch_up(&giver).await;
    let path = match &cfg.session_id {
        Some(id) => mgr.get_session(id).await?,
        None => mgr.get_session_by_pid(std::process::id()).await?,
    };
    let sess = SessionProxy::builder(conn).path(path)?.build().await?;

    let mut st = LogindState {
        available: true,
        session_id: cfg.session_id.clone(),
        locked: sess.locked_hint().await.unwrap_or(false),
        idle_hint: sess.idle_hint().await.unwrap_or(false),
        awake: cfg.keeper.state(),
        ..Default::default()
    };
    read_caps(&mgr, &mut st).await;

    // Merge every source into one channel; forwarders run on a local executor so no
    // extra threads are spawned.
    let (tx, rx) = async_channel::unbounded::<Ev>();
    let ex = LocalExecutor::new();
    let mut lock_s = sess.receive_lock_signal().await?;
    let mut unlock_s = sess.receive_unlock_signal().await?;
    let mut sleep_s = mgr.receive_prepare_for_sleep().await?;
    let mut locked_s = sess.receive_locked_hint_changed().await;
    let mut idle_s = sess.receive_idle_hint_changed().await;
    // A logind that starts again reads its inhibitors back from disk, but does not count the lid's
    // when the process that took it is gone (the shell before this one): connect again, which takes
    // the locks anew.
    let owner = if conn.is_bus() {
        let bus = zbus::fdo::DBusProxy::new(conn).await?;
        Some(bus.receive_name_owner_changed_with_args(&[(0, "org.freedesktop.login1")]).await?)
    } else {
        None
    };
    ex.spawn({
        let tx = tx.clone();
        async move {
            while lock_s.next().await.is_some() {
                let _ = tx.send(Ev::Lock).await;
            }
            let _ = tx.send(Ev::Gone).await;
        }
    })
    .detach();
    ex.spawn({
        let tx = tx.clone();
        async move {
            while unlock_s.next().await.is_some() {
                let _ = tx.send(Ev::Unlock).await;
            }
            let _ = tx.send(Ev::Gone).await;
        }
    })
    .detach();
    ex.spawn({
        let tx = tx.clone();
        async move {
            while let Some(sig) = sleep_s.next().await {
                if let Ok(args) = sig.args() {
                    let _ = tx.send(Ev::Sleep(args.start)).await;
                }
            }
            let _ = tx.send(Ev::Gone).await;
        }
    })
    .detach();
    ex.spawn({
        let tx = tx.clone();
        async move {
            while let Some(c) = locked_s.next().await {
                if let Ok(v) = c.get().await {
                    let _ = tx.send(Ev::Locked(v)).await;
                }
            }
        }
    })
    .detach();
    ex.spawn({
        let tx = tx.clone();
        async move {
            while let Some(c) = idle_s.next().await {
                if let Ok(v) = c.get().await {
                    let _ = tx.send(Ev::Idle(v)).await;
                }
            }
        }
    })
    .detach();
    if let Some(mut owner) = owner {
        let tx = tx.clone();
        ex.spawn(async move {
            while let Some(c) = owner.next().await {
                if c.args().is_ok_and(|a| a.new_owner().is_some()) {
                    break;
                }
            }
            let _ = tx.send(Ev::Gone).await;
        })
        .detach();
    }
    let commands = commands.clone();
    ex.spawn({
        let tx = tx.clone();
        async move {
            while let Ok(c) = commands.recv().await {
                let _ = tx.send(Ev::Cmd(c)).await;
            }
            let _ = tx.send(Ev::CmdsClosed).await;
        }
    })
    .detach();
    drop(tx);

    let _ = state.force_send(st.clone());
    let main = async {
        loop {
            let Ok(ev) = rx.recv().await else { return End::Lost };
            match ev {
                Ev::CmdsClosed => return End::Closed,
                Ev::Gone => return End::Lost,
                Ev::Lock => st.lock_seq += 1,
                Ev::Unlock => st.unlock_seq += 1,
                Ev::Sleep(start) => {
                    st.preparing_for_sleep = start;
                    if !start {
                        cfg.keeper.resume(&giver).await;
                        st.awake = cfg.keeper.state();
                        read_caps(&mgr, &mut st).await;
                    }
                }
                Ev::Locked(v) => st.locked = v,
                Ev::Idle(v) => st.idle_hint = v,
                Ev::Cmd(Command::RefreshInhibitors) => st.inhibitors = read_inhibitors(&mgr).await,
                Ev::Cmd(Command::SetAwake(want)) => {
                    cfg.keeper.set(want, &giver).await;
                    st.awake = cfg.keeper.state();
                }
                Ev::Cmd(cmd) => {
                    let sleep = matches!(cmd, Command::Suspend | Command::Hibernate);
                    if sleep {
                        cfg.keeper.release().await;
                    }
                    let done = execute(cmd, &mgr, &sess, fake).await;
                    // A sleep that comes about ends with `PrepareForSleep(false)`.
                    if !sleep || (done && !fake) {
                        continue;
                    }
                    cfg.keeper.resume(&giver).await;
                    st.awake = cfg.keeper.state();
                }
            }
            let _ = state.force_send(st.clone());
        }
    };
    Ok(ex.run(main).await)
}

/// `true`: logind took it (or it was only logged).
async fn execute(cmd: Command, mgr: &ManagerProxy<'_>, sess: &SessionProxy<'_>, fake: bool) -> bool {
    // `SetLockedHint` is state bookkeeping for ashd-lock, not a power action.
    if fake && !matches!(cmd, Command::SetLockedHint(_)) {
        tracing::warn!(target: "ashd_svc_logind::fake", "ASHD_FAKE_POWER: would run {cmd:?}");
        return true;
    }
    let result = match cmd {
        Command::LockSession => sess.lock().await,
        Command::SetLockedHint(v) => sess.set_locked_hint(v).await,
        Command::Suspend => mgr.suspend(true).await,
        Command::Hibernate => mgr.hibernate(true).await,
        Command::Reboot => mgr.reboot(true).await,
        Command::PowerOff => mgr.power_off(true).await,
        Command::Logout => sess.terminate().await,
        // answered in the loop
        Command::RefreshInhibitors | Command::SetAwake(_) => Ok(()),
    };
    if let Err(e) = &result {
        tracing::warn!("logind: {cmd:?} failed: {e}");
    }
    result.is_ok()
}
