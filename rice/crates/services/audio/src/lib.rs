//! Audio: PulseAudio / pipewire-pulse sinks and sources, volume and mute. No GPUI.
//!
//! Contract (ARCHITECTURE.md "Services"): `start() -> (Handle, Receiver<AudioState>)`,
//! newest-snapshot channel. Commands are fire-and-forget; the resulting change comes
//! back as a new `AudioState`. Owner: quick settings.
//!
//! Testing: the nested session shares the user's pulse server — reading is fine, but
//! never change volumes from automated tests.

use async_channel::{Receiver, Sender};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DeviceKind {
    #[default]
    Other,
    Speakers,
    Headphones,
    Headset,
    Hdmi,
    Bluetooth,
    Microphone,
}

/// A sink (output) or source (input).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    /// Pulse index (changes when the device is re-added).
    pub index: u32,
    /// Pulse name (stable, used for `set_default`).
    pub name: String,
    /// Human description ("Built-in Audio Analog Stereo").
    pub description: String,
    /// Average channel volume; 1.0 = 100 %, may exceed 1.0 (up to [`MAX_VOLUME`]).
    pub volume: f32,
    pub muted: bool,
    pub is_default: bool,
    pub kind: DeviceKind,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioState {
    /// Connected to the pulse server.
    pub available: bool,
    pub sinks: Vec<Device>,
    pub sources: Vec<Device>,
}

impl AudioState {
    pub fn default_sink(&self) -> Option<&Device> {
        self.sinks.iter().find(|d| d.is_default)
    }
    pub fn default_source(&self) -> Option<&Device> {
        self.sources.iter().find(|d| d.is_default)
    }
}

/// Upper bound for `set_volume` / `step_volume` (150 %).
pub const MAX_VOLUME: f32 = 1.5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    DefaultSink,
    DefaultSource,
    Sink(String),
    Source(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    SetVolume(Target, f32),
    /// Relative change in percent points, clamped to 0..=100 % unless already above.
    StepVolume(Target, i32),
    SetMute(Target, bool),
    ToggleMute(Target),
    /// Make the sink/source with this pulse name the default.
    SetDefault(Target),
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Command>,
}

impl Handle {
    pub fn send(&self, cmd: Command) {
        if self.tx.try_send(cmd).is_err() {
            tracing::debug!("audio service is not running");
        }
    }
    pub fn set_volume(&self, target: Target, volume: f32) {
        self.send(Command::SetVolume(target, volume.clamp(0.0, MAX_VOLUME)));
    }
    pub fn step_volume(&self, target: Target, percent: i32) {
        self.send(Command::StepVolume(target, percent));
    }
    pub fn set_mute(&self, target: Target, muted: bool) {
        self.send(Command::SetMute(target, muted));
    }
    pub fn toggle_mute(&self, target: Target) {
        self.send(Command::ToggleMute(target));
    }
    pub fn set_default(&self, target: Target) {
        self.send(Command::SetDefault(target));
    }
    pub fn disconnected() -> Self {
        Self { tx: async_channel::bounded(1).0 }
    }
}

/// Spawn the `rice-svc-audio` thread (libpulse threaded mainloop + command loop).
pub fn start() -> (Handle, Receiver<AudioState>) {
    let (tx, rx) = async_channel::unbounded();
    let (state_tx, state_rx) = async_channel::bounded(1);
    std::thread::Builder::new()
        .name("rice-svc-audio".into())
        .spawn(move || smol::block_on(run(rx, state_tx)))
        .expect("spawn rice-svc-audio");
    (Handle { tx }, state_rx)
}

async fn run(_commands: Receiver<Command>, state: Sender<AudioState>) {
    // M0 stub (owner: quick settings): connect with libpulse-binding, subscribe to
    // sink/source/server events, publish snapshots with `state.force_send(..)`.
    let _ = state.force_send(AudioState::default());
}
