//! CPU / memory / temperature sampling (status bar meters). No GPUI.
//!
//! Contract (ARCHITECTURE.md "Services"): `start() -> (Handle, Receiver<SysinfoState>)`;
//! the receiver always holds the newest snapshot (bounded(1) + `force_send`).
//! Owner: shell frame.

use std::time::Duration;

use async_channel::{Receiver, Sender};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SysinfoState {
    /// At least one sample has been taken.
    pub ready: bool,
    /// Total CPU usage, 0..=1.
    pub cpu: f32,
    /// Per-core usage, 0..=1.
    pub cpu_per_core: Vec<f32>,
    pub mem_used: u64,
    pub mem_total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    /// Hottest CPU/package sensor, °C.
    pub temp_c: Option<f32>,
    pub load_avg: [f64; 3],
    pub uptime: Duration,
}

impl SysinfoState {
    /// Used memory fraction, 0..=1.
    pub fn mem_fraction(&self) -> f32 {
        if self.mem_total == 0 { 0.0 } else { self.mem_used as f32 / self.mem_total as f32 }
    }
}

pub enum Command {
    SetInterval(Duration),
    RefreshNow,
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Command>,
}

impl Handle {
    /// Sampling interval (default [`DEFAULT_INTERVAL`]).
    pub fn set_interval(&self, interval: Duration) {
        let _ = self.tx.try_send(Command::SetInterval(interval));
    }

    pub fn refresh_now(&self) {
        let _ = self.tx.try_send(Command::RefreshNow);
    }

    /// A handle connected to nothing (tests, `--no-services`).
    pub fn disconnected() -> Self {
        Self { tx: async_channel::bounded(1).0 }
    }
}

pub const DEFAULT_INTERVAL: Duration = Duration::from_secs(2);

/// Spawn the `rice-svc-sysinfo` thread.
pub fn start() -> (Handle, Receiver<SysinfoState>) {
    let (tx, rx) = async_channel::unbounded();
    let (state_tx, state_rx) = async_channel::bounded(1);
    std::thread::Builder::new()
        .name("rice-svc-sysinfo".into())
        .spawn(move || smol::block_on(run(rx, state_tx)))
        .expect("spawn rice-svc-sysinfo");
    (Handle { tx }, state_rx)
}

async fn run(_commands: Receiver<Command>, state: Sender<SysinfoState>) {
    // M0 stub: publishes an empty snapshot. The shell-frame agent implements sampling
    // with the `sysinfo` crate here (keep the thread + channel shape).
    let _ = state.force_send(SysinfoState::default());
}
