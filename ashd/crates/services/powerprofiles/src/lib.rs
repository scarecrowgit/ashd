//! power-profiles-daemon (`net.hadess.PowerProfiles` at `/net/hadess/PowerProfiles`, system
//! bus): which profile is active, which ones this machine offers, whether performance is
//! degraded and which applications hold a profile. Switching sets `ActiveProfile` (polkit
//! `power-profiles-daemon.switch-profile`, allowed for the active session by default).
//!
//! Contract (ARCHITECTURE.md §10): `start() -> (Handle, Receiver<PowerProfilesState>)`, a
//! named thread, newest state wins. No daemon on the bus is `available: false` (re-checked
//! every [`RETRY`]); a change made elsewhere (`powerprofilesctl`, an app's hold) arrives
//! through `PropertiesChanged`.
//!
//! Test seam: `ASHD_POWER_PROFILES_MOCK=<active>[,held][,degraded][,two]` serves a canned
//! state with no bus at all (`absent` = no daemon): `held` adds an application hold, `degraded`
//! sets `PerformanceDegraded = lap-detected`, `two` offers power-saver and balanced only.
//! Switching in the mock changes the state in memory.

use std::{collections::HashMap, time::Duration};

use async_channel::{Receiver, Sender};
use futures_lite::StreamExt as _;
use smol::future::or;
use zbus::{Connection, proxy::CacheProperties, zvariant::OwnedValue};

pub const BUS: &str = "net.hadess.PowerProfiles";
pub const PATH: &str = "/net/hadess/PowerProfiles";
/// How often a missing daemon is looked for again; also the periodic re-read while it is there.
pub const RETRY: Duration = Duration::from_secs(10);
const REFRESH: Duration = Duration::from_secs(60);

#[zbus::proxy(interface = "net.hadess.PowerProfiles", default_service = "net.hadess.PowerProfiles", default_path = "/net/hadess/PowerProfiles")]
trait PowerProfiles {
    #[zbus(property)]
    fn active_profile(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn set_active_profile(&self, value: &str) -> zbus::Result<()>;
    #[zbus(property)]
    fn profiles(&self) -> zbus::Result<Vec<HashMap<String, OwnedValue>>>;
    #[zbus(property)]
    fn performance_degraded(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn active_profile_holds(&self) -> zbus::Result<Vec<HashMap<String, OwnedValue>>>;
}

/// The three profiles power-profiles-daemon knows, in the order a control shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Profile {
    PowerSaver,
    Balanced,
    Performance,
}

impl Profile {
    pub const ALL: [Profile; 3] = [Profile::PowerSaver, Profile::Balanced, Profile::Performance];

    /// The daemon's name (`power-saver`, `balanced`, `performance`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PowerSaver => "power-saver",
            Self::Balanced => "balanced",
            Self::Performance => "performance",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "power-saver" | "saver" | "powersaver" | "power_saver" => Some(Self::PowerSaver),
            "balanced" => Some(Self::Balanced),
            "performance" => Some(Self::Performance),
            _ => None,
        }
    }

    /// Segment text (the board's "Saver | Balanced | Performance").
    pub fn short(self) -> &'static str {
        match self {
            Self::PowerSaver => "Saver",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }

    /// What the profile does, one line.
    pub fn meaning(self) -> &'static str {
        match self {
            Self::PowerSaver => "Slower and cooler: the battery lasts longest",
            Self::Balanced => "Full speed when needed, quiet when idle",
            Self::Performance => "Full speed all the time: more heat, shorter on battery",
        }
    }
}

/// An application holding a profile (`ActiveProfileHolds`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hold {
    pub profile: Option<Profile>,
    pub application_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PowerProfilesState {
    /// The daemon is on the bus (or the mock is on).
    pub available: bool,
    pub active: Option<Profile>,
    /// What this machine offers, in [`Profile::ALL`] order.
    pub profiles: Vec<Profile>,
    /// `PerformanceDegraded` when not empty (`lap-detected`, `high-operating-temperature`).
    pub degraded: Option<String>,
    pub holds: Vec<Hold>,
    /// The last switch that failed (polkit said no …), and a counter that moves with it.
    pub last_error: Option<String>,
    pub error_seq: u64,
}

impl PowerProfilesState {
    /// The next offered profile after the active one, wrapping (saver → balanced →
    /// performance → saver).
    pub fn next(&self) -> Option<Profile> {
        if self.profiles.is_empty() {
            return None;
        }
        let at = self.active.and_then(|a| self.profiles.iter().position(|p| *p == a));
        Some(match at {
            Some(i) => self.profiles[(i + 1) % self.profiles.len()],
            None => self.profiles[0],
        })
    }

    /// The degraded reason in words.
    pub fn degraded_text(&self) -> Option<String> {
        self.degraded.as_deref().map(|r| match r {
            "lap-detected" => "on a lap".to_string(),
            "high-operating-temperature" => "too hot".to_string(),
            other => other.replace('-', " "),
        })
    }
}

fn text(m: &HashMap<String, OwnedValue>, k: &str) -> String {
    m.get(k).and_then(|v| v.downcast_ref::<&str>().ok().map(str::to_string)).unwrap_or_default()
}

/// The offered profiles from `Profiles` (each a dict with a `Profile` key), sorted, deduped.
pub fn parse_profiles(items: &[HashMap<String, OwnedValue>]) -> Vec<Profile> {
    let mut out: Vec<Profile> = items.iter().filter_map(|m| Profile::parse(&text(m, "Profile"))).collect();
    out.sort();
    out.dedup();
    out
}

/// `ActiveProfileHolds`: `Profile`, `Reason`, `ApplicationId`.
pub fn parse_holds(items: &[HashMap<String, OwnedValue>]) -> Vec<Hold> {
    items
        .iter()
        .map(|m| Hold { profile: Profile::parse(&text(m, "Profile")), application_id: text(m, "ApplicationId"), reason: text(m, "Reason") })
        .collect()
}

pub enum Command {
    Set(Profile),
    Cycle,
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Command>,
}

impl Handle {
    pub fn set(&self, profile: Profile) {
        let _ = self.tx.try_send(Command::Set(profile));
    }

    /// Switch to [`PowerProfilesState::next`].
    pub fn cycle(&self) {
        let _ = self.tx.try_send(Command::Cycle);
    }

    /// A handle connected to nothing (tests, `--no-services`).
    pub fn disconnected() -> Self {
        Self { tx: async_channel::bounded(1).0 }
    }
}

/// Spawn the `ashd-svc-powerprofiles` thread.
pub fn start() -> (Handle, Receiver<PowerProfilesState>) {
    let (tx, rx) = async_channel::unbounded();
    let (state_tx, state_rx) = async_channel::bounded(1);
    let mock = std::env::var("ASHD_POWER_PROFILES_MOCK").ok().filter(|v| !v.is_empty());
    std::thread::Builder::new()
        .name("ashd-svc-powerprofiles".into())
        .spawn(move || match mock {
            Some(m) => smol::block_on(run_mock(&m, rx, state_tx)),
            None => smol::block_on(run(rx, state_tx)),
        })
        .expect("spawn ashd-svc-powerprofiles");
    (Handle { tx }, state_rx)
}

/// One-shot calls for the CLI (`ashd power-profile …`): straight to the daemon, no shell
/// needed; a running shell sees the change through `PropertiesChanged`.
pub mod blocking {
    use super::*;

    async fn proxy(conn: &Connection) -> zbus::Result<PowerProfilesProxy<'_>> {
        PowerProfilesProxy::builder(conn).cache_properties(CacheProperties::No).build().await
    }

    /// The daemon's state, or why it cannot be read (no system bus, no daemon).
    pub fn get() -> zbus::Result<PowerProfilesState> {
        smol::block_on(async {
            let conn = Connection::system().await?;
            read(&proxy(&conn).await?, &PowerProfilesState::default()).await
        })
    }

    /// Switch to `p` (polkit decides; a refusal is the error).
    pub fn set(p: Profile) -> zbus::Result<()> {
        smol::block_on(async {
            let conn = Connection::system().await?;
            proxy(&conn).await?.set_active_profile(p.as_str()).await
        })
    }
}

// ── mock ─────────────────────────────────────────────────────────────────────────────────

/// The canned state for `ASHD_POWER_PROFILES_MOCK`.
pub fn mock_state(spec: &str) -> PowerProfilesState {
    let mut parts = spec.split(',').map(str::trim);
    let first = parts.next().unwrap_or("");
    if first == "absent" {
        return PowerProfilesState::default();
    }
    let flags: Vec<&str> = parts.collect();
    let profiles = if flags.contains(&"two") { vec![Profile::PowerSaver, Profile::Balanced] } else { Profile::ALL.to_vec() };
    let active = Profile::parse(first).filter(|p| profiles.contains(p)).or(Some(Profile::Balanced));
    PowerProfilesState {
        available: true,
        active,
        holds: if flags.contains(&"held") {
            vec![Hold { profile: Some(Profile::Performance), application_id: "org.gnome.Builder".into(), reason: "Compiling".into() }]
        } else {
            Vec::new()
        },
        degraded: flags.contains(&"degraded").then(|| "lap-detected".to_string()),
        profiles,
        ..Default::default()
    }
}

async fn run_mock(spec: &str, commands: Receiver<Command>, state: Sender<PowerProfilesState>) {
    let mut st = mock_state(spec);
    loop {
        if state.force_send(st.clone()).is_err() {
            return;
        }
        let Ok(cmd) = commands.recv().await else { return };
        if !st.available {
            continue;
        }
        let want = match cmd {
            Command::Set(p) => Some(p),
            Command::Cycle => st.next(),
        };
        if let Some(p) = want.filter(|p| st.profiles.contains(p)) {
            tracing::info!(target: "ashd::power", "ASHD_POWER_PROFILES_MOCK: profile {}", p.as_str());
            st.active = Some(p);
            st.holds.clear();
        }
    }
}

// ── the daemon ───────────────────────────────────────────────────────────────────────────

async fn read(pp: &PowerProfilesProxy<'_>, prev: &PowerProfilesState) -> zbus::Result<PowerProfilesState> {
    let active = pp.active_profile().await?;
    let profiles = pp.profiles().await.map(|p| parse_profiles(&p)).unwrap_or_else(|_| Profile::ALL.to_vec());
    let degraded = pp.performance_degraded().await.ok().filter(|s| !s.is_empty());
    let holds = pp.active_profile_holds().await.map(|h| parse_holds(&h)).unwrap_or_default();
    Ok(PowerProfilesState {
        available: true,
        active: Profile::parse(&active),
        profiles,
        degraded,
        holds,
        last_error: prev.last_error.clone(),
        error_seq: prev.error_seq,
    })
}

enum Ev {
    Cmd(Command),
    Closed,
    Changed,
    Lost,
    Tick,
}

async fn wait(commands: &Receiver<Command>, changes: Option<&mut zbus::fdo::PropertiesChangedStream>, after: Duration) -> Ev {
    let cmd = async {
        match commands.recv().await {
            Ok(c) => Ev::Cmd(c),
            Err(_) => Ev::Closed,
        }
    };
    let tick = async {
        smol::Timer::after(after).await;
        Ev::Tick
    };
    match changes {
        Some(ch) => {
            let changed = async {
                match ch.next().await {
                    Some(_) => Ev::Changed,
                    None => Ev::Lost,
                }
            };
            or(cmd, or(changed, tick)).await
        }
        None => or(cmd, tick).await,
    }
}

async fn run(commands: Receiver<Command>, state: Sender<PowerProfilesState>) {
    let _ = state.force_send(PowerProfilesState::default());
    loop {
        match Connection::system().await {
            Ok(conn) => match session(&conn, &commands, &state).await {
                Ok(()) => return, // the consumer is gone
                Err(e) => tracing::debug!("powerprofiles: {e}"),
            },
            Err(e) => tracing::debug!("powerprofiles: no system bus: {e}"),
        }
        let _ = state.force_send(PowerProfilesState::default());
        if let Ev::Closed = wait(&commands, None, RETRY).await {
            return;
        }
    }
}

/// One bus connection: `Ok(())` when the consumer went away, `Err` when the bus did.
async fn session(conn: &Connection, commands: &Receiver<Command>, state: &Sender<PowerProfilesState>) -> zbus::Result<()> {
    let pp = PowerProfilesProxy::builder(conn).cache_properties(CacheProperties::No).build().await?;
    let props = zbus::fdo::PropertiesProxy::builder(conn).destination(BUS)?.path(PATH)?.build().await?;
    let mut changes = props.receive_properties_changed().await?;
    let mut st = PowerProfilesState::default();
    loop {
        st = match read(&pp, &st).await {
            Ok(s) => s,
            Err(e) => {
                if st.available {
                    tracing::info!("powerprofiles: daemon gone: {e}");
                }
                PowerProfilesState::default()
            }
        };
        if state.force_send(st.clone()).is_err() {
            return Ok(());
        }
        let after = if st.available { REFRESH } else { RETRY };
        match wait(commands, Some(&mut changes), after).await {
            Ev::Closed => return Ok(()),
            Ev::Lost => return Err(zbus::Error::Failure("PropertiesChanged stream ended".into())),
            Ev::Changed | Ev::Tick => {}
            Ev::Cmd(cmd) => {
                if !st.available {
                    continue;
                }
                let want = match cmd {
                    Command::Set(p) => Some(p),
                    Command::Cycle => st.next(),
                };
                if let Some(p) = want
                    && let Err(e) = pp.set_active_profile(p.as_str()).await
                {
                    tracing::warn!("powerprofiles: cannot switch to {}: {e}", p.as_str());
                    st.last_error = Some(e.to_string());
                    st.error_seq += 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use zbus::zvariant::Value;

    use super::*;

    fn dict(items: &[(&str, &str)]) -> HashMap<String, OwnedValue> {
        items.iter().map(|(k, v)| (k.to_string(), Value::from(*v).try_to_owned().unwrap())).collect()
    }

    #[test]
    fn parses_the_daemon_properties() {
        // as on the Surface Laptop 4 (ppd 0.30, intel_pstate + platform_profile)
        let profiles = vec![
            dict(&[("Profile", "power-saver"), ("CpuDriver", "intel_pstate"), ("Driver", "multiple")]),
            dict(&[("Profile", "performance"), ("Driver", "multiple")]),
            dict(&[("Profile", "balanced"), ("Driver", "multiple")]),
            dict(&[("Profile", "turbo-ludicrous")]),
        ];
        assert_eq!(parse_profiles(&profiles), Profile::ALL.to_vec());
        let holds = vec![dict(&[("Profile", "performance"), ("Reason", "Compiling"), ("ApplicationId", "org.gnome.Builder")])];
        assert_eq!(
            parse_holds(&holds),
            vec![Hold { profile: Some(Profile::Performance), application_id: "org.gnome.Builder".into(), reason: "Compiling".into() }]
        );
    }

    #[test]
    fn profile_names_round_trip() {
        for p in Profile::ALL {
            assert_eq!(Profile::parse(p.as_str()), Some(p));
        }
        assert_eq!(Profile::parse("Saver"), Some(Profile::PowerSaver));
        assert_eq!(Profile::parse("eco"), None);
    }

    #[test]
    fn cycle_wraps_over_what_is_offered() {
        let mut st = mock_state("balanced");
        assert_eq!(st.next(), Some(Profile::Performance));
        st.active = Some(Profile::Performance);
        assert_eq!(st.next(), Some(Profile::PowerSaver));
        let two = mock_state("balanced,two");
        assert_eq!(two.next(), Some(Profile::PowerSaver), "no performance on this machine");
        assert_eq!(PowerProfilesState::default().next(), None);
        let unknown = PowerProfilesState { active: None, ..mock_state("balanced") };
        assert_eq!(unknown.next(), Some(Profile::PowerSaver));
    }

    #[test]
    fn mock_specs() {
        assert!(!mock_state("absent").available);
        let st = mock_state("power-saver,held,degraded");
        assert_eq!(st.active, Some(Profile::PowerSaver));
        assert_eq!(st.holds.len(), 1);
        assert_eq!(st.degraded_text().as_deref(), Some("on a lap"));
        assert_eq!(mock_state("performance,two").active, Some(Profile::Balanced), "not offered: balanced");
    }

    #[test]
    fn mock_service_switches() {
        let (tx, rx) = async_channel::unbounded();
        let (stx, srx) = async_channel::bounded(1);
        std::thread::spawn(move || smol::block_on(run_mock("balanced", rx, stx)));
        let h = Handle { tx };
        assert_eq!(smol::block_on(srx.recv()).unwrap().active, Some(Profile::Balanced));
        h.set(Profile::PowerSaver);
        assert_eq!(smol::block_on(srx.recv()).unwrap().active, Some(Profile::PowerSaver));
        h.cycle();
        assert_eq!(smol::block_on(srx.recv()).unwrap().active, Some(Profile::Balanced));
    }
}
