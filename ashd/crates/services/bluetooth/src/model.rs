//! The plain data the UI needs.

use std::{collections::BTreeMap, time::Instant};

pub use crate::battery::BatterySample;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Adapter {
    /// D-Bus object path (`/org/bluez/hci0`).
    pub path: String,
    pub address: String,
    pub alias: String,
    pub powered: bool,
    pub discovering: bool,
    pub discoverable: bool,
    pub pairable: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceKind {
    Headphones,
    Headset,
    Speaker,
    Keyboard,
    Mouse,
    Gamepad,
    Phone,
    Computer,
    Watch,
    Tablet,
    #[default]
    Other,
}

/// What the service is doing to a device right now (spinner row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    Connecting,
    Disconnecting,
    Pairing,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    /// D-Bus object path, the key of every device command.
    pub path: String,
    pub address: String,
    /// `Name` (the device's own).
    pub name: String,
    /// `Alias` (the user's label, defaults to the name).
    pub alias: String,
    /// BlueZ icon name (`audio-headset`, `input-keyboard`, …).
    pub icon: Option<String>,
    pub class: Option<u32>,
    pub kind: DeviceKind,
    pub paired: bool,
    pub trusted: bool,
    pub connected: bool,
    pub blocked: bool,
    pub rssi: Option<i16>,
    /// From `org.bluez.Battery1` (or UPower). For earbuds with separate levels this is the
    /// lower of the two buds.
    pub battery: Option<u8>,
    pub busy: Option<Busy>,
    /// The battery is charging (UPower knows; BlueZ does not say).
    pub charging: bool,
    /// Separate levels of earbuds and their case, when the device exposes them.
    pub buds: Option<Buds>,
    /// What the link is used for, when known: `A2DP · AAC · 34 ms`, `HID · low energy`.
    pub profile: Option<String>,
}

/// Levels of true-wireless earbuds: left, right, case.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buds {
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
    pub case_charging: bool,
}

impl Buds {
    /// The lower of the two buds (what "the" level of the device is).
    pub fn level(&self) -> Option<u8> {
        match (self.left, self.right) {
            (Some(l), Some(r)) => Some(l.min(r)),
            (l, r) => l.or(r),
        }
    }
}

impl Device {
    /// What to show: the alias, else the name, else the address.
    pub fn label(&self) -> &str {
        [self.alias.as_str(), self.name.as_str(), self.address.as_str()].into_iter().find(|s| !s.is_empty()).unwrap_or("")
    }

    /// Headphones, headsets and speakers: the devices audio goes to.
    pub fn is_audio(&self) -> bool {
        matches!(self.kind, DeviceKind::Headphones | DeviceKind::Headset | DeviceKind::Speaker) || self.buds.is_some()
    }

    /// Row order in quick settings among connected devices: audio, input, controllers, the rest.
    pub fn type_rank(&self) -> u8 {
        match self.kind {
            _ if self.is_audio() => 0,
            DeviceKind::Keyboard | DeviceKind::Mouse | DeviceKind::Tablet => 1,
            DeviceKind::Gamepad => 2,
            _ => 3,
        }
    }

    /// The ashd icon of the device (`assets/icons/<name>.svg`): `headphones`, `earbuds`,
    /// `mouse`, `keyboard`, `gamepad`, `phone`, … (`bluetooth` for the rest).
    pub fn glyph(&self) -> &'static str {
        if self.buds.is_some() {
            return "earbuds";
        }
        match self.kind {
            DeviceKind::Headphones | DeviceKind::Headset => "headphones",
            DeviceKind::Speaker => "vol",
            DeviceKind::Keyboard => "keyboard",
            DeviceKind::Mouse | DeviceKind::Tablet => "mouse",
            DeviceKind::Gamepad => "gamepad",
            DeviceKind::Phone => "phone",
            DeviceKind::Computer => "monitor",
            DeviceKind::Watch | DeviceKind::Other => "bluetooth",
        }
    }

    /// The battery level to judge the device by (the lower bud for earbuds).
    pub fn level(&self) -> Option<u8> {
        self.buds.and_then(|b| b.level()).or(self.battery)
    }

    /// A short name for the status bar, at most `max` characters: `WH-1000XM5` → `XM5`,
    /// `Galaxy Buds2` → `Buds2`, `Keychron K3` → `K3`.
    pub fn short_name(&self, max: usize) -> String {
        short_name(self.label(), max)
    }
}

/// See [`Device::short_name`]: the last word; a model number keeps its trailing letters and
/// digits (`1000XM5` → `XM5`); anything still too long is cut.
pub fn short_name(label: &str, max: usize) -> String {
    let word = label.split([' ', '-', '_']).rfind(|w| !w.is_empty()).unwrap_or("");
    let count = word.chars().count();
    if count <= max {
        return word.to_string();
    }
    // `1000XM5`: the suffix that starts where a letter follows a digit
    let chars: Vec<char> = word.chars().collect();
    if let Some(i) = (1..chars.len()).rev().find(|&i| chars[i].is_alphabetic() && chars[i - 1].is_ascii_digit()) {
        let tail: String = chars[i..].iter().collect();
        if tail.chars().count() <= max {
            return tail;
        }
    }
    chars.into_iter().take(max).collect()
}

/// A request from the pairing agent that needs the user (or only shows a code).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingKind {
    /// Numeric comparison: "does the other device show 482913?" → accept / reject.
    Confirm { passkey: u32 },
    /// Type this on the other device; `entered` digits so far.
    DisplayPasskey { passkey: u32, entered: u16 },
    DisplayPin { pin: String },
    RequestPin,
    RequestPasskey,
    /// A device that is not the one the user started pairing with asks to pair / connect.
    Authorize,
    AuthorizeService { uuid: String },
}

impl PairingKind {
    /// The request waits for an answer (as opposed to just showing a code).
    pub fn needs_answer(&self) -> bool {
        !matches!(self, Self::DisplayPasskey { .. } | Self::DisplayPin { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingRequest {
    /// Increments per request; answers must carry it.
    pub seq: u64,
    pub path: String,
    pub address: String,
    pub name: String,
    pub kind: PairingKind,
}

/// The user's answer to a [`PairingRequest`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingReply {
    Accept,
    Reject,
    Pin(String),
    Passkey(u32),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BluetoothState {
    /// BlueZ is on the bus and has an adapter. When false the UI hides everything.
    pub available: bool,
    pub adapter: Option<Adapter>,
    /// Connected first, then paired, then by signal strength.
    pub devices: Vec<Device>,
    pub pairing: Option<PairingRequest>,
    /// Last command failure ("Failed to connect: Page Timeout").
    pub error: Option<String>,
    /// Discovery stops by itself at this instant ([`SCAN_SECS`] after it started).
    pub scan_deadline: Option<Instant>,
    /// Battery levels of the last 24 h per device address, oldest first (kept in memory by
    /// the service, a sample whenever the level or the charging state changes).
    pub history: BTreeMap<String, Vec<BatterySample>>,
    /// Addresses the user turned "Show in status bar" on for (any kind of device).
    pub pinned: Vec<String>,
    /// Addresses the user turned it off for: audio devices show in the bar unless listed here.
    pub hidden: Vec<String>,
}

impl BluetoothState {
    pub fn powered(&self) -> bool {
        self.adapter.as_ref().is_some_and(|a| a.powered)
    }
    pub fn scanning(&self) -> bool {
        self.adapter.as_ref().is_some_and(|a| a.discovering)
    }
    pub fn connected_count(&self) -> usize {
        self.devices.iter().filter(|d| d.connected).count()
    }
    /// The tile's second line: `off`, `on`, `2 devices`.
    pub fn tile_subtitle(&self) -> String {
        if !self.powered() {
            return "off".into();
        }
        match self.connected_count() {
            0 => "on".into(),
            1 => "1 device".into(),
            n => format!("{n} devices"),
        }
    }
    pub fn device(&self, path: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.path == path)
    }
    pub fn is_pinned(&self, address: &str) -> bool {
        self.pinned.iter().any(|a| a.eq_ignore_ascii_case(address))
    }
    pub fn is_hidden(&self, address: &str) -> bool {
        self.hidden.iter().any(|a| a.eq_ignore_ascii_case(address))
    }
    /// "Show in status bar" as the checkbox shows it: pinned, or an audio device the user
    /// did not hide (audio devices show by default, everything else only when pinned).
    pub fn shows_in_bar(&self, d: &Device) -> bool {
        self.is_pinned(&d.address) || (d.is_audio() && !self.is_hidden(&d.address))
    }
    pub fn history_of(&self, address: &str) -> &[BatterySample] {
        self.history.get(address).map(Vec::as_slice).unwrap_or(&[])
    }
    /// The connected audio device the status bar shows first (connected audio devices are
    /// sorted before the rest by the service; the pinned one wins among them).
    pub fn active_audio(&self) -> Option<&Device> {
        let audio = || self.devices.iter().filter(|d| d.connected && d.is_audio());
        audio().find(|d| self.is_pinned(&d.address)).or_else(|| audio().next())
    }
}

/// Discovery is stopped after this many seconds.
pub const SCAN_SECS: u64 = 30;
/// A pairing prompt nobody answers is rejected after this many seconds.
pub const PROMPT_SECS: u64 = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    SetPowered(bool),
    StartDiscovery,
    StopDiscovery,
    Connect { path: String },
    Disconnect { path: String },
    /// Pair, then trust and connect. The user started this: "just works" is accepted.
    Pair { path: String },
    SetTrusted { path: String, trusted: bool },
    /// Forget the device (remove the pairing).
    Remove { path: String },
    PairingReply { seq: u64, reply: PairingReply },
    Refresh,
    /// Show (or stop showing) the device in the status bar's flip slot. Kept by the service
    /// (in memory), not sent to BlueZ.
    /// "Show in status bar" on / off: pins or hides the device, and saves the choice.
    SetPinned { address: String, pinned: bool },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_for_the_bar() {
        assert_eq!(short_name("WH-1000XM5", 5), "XM5");
        assert_eq!(short_name("Galaxy Buds2", 5), "Buds2");
        assert_eq!(short_name("Keychron K3", 5), "K3");
        assert_eq!(short_name("DualSense", 5), "DualS");
        assert_eq!(short_name("AirPods Pro", 5), "Pro");
        assert_eq!(short_name("", 5), "");
        assert_eq!(short_name("ABCDEFG123XYZ9", 5), "XYZ9");
    }

    #[test]
    fn audio_and_type_order() {
        let d = |kind| Device { kind, ..Default::default() };
        assert!(d(DeviceKind::Headphones).is_audio() && d(DeviceKind::Speaker).is_audio());
        assert!(!d(DeviceKind::Mouse).is_audio());
        let ranks: Vec<u8> = [DeviceKind::Headset, DeviceKind::Keyboard, DeviceKind::Gamepad, DeviceKind::Phone].map(|k| d(k).type_rank()).to_vec();
        assert_eq!(ranks, [0, 1, 2, 3]);
        let buds = Device { buds: Some(Buds { left: Some(64), right: Some(61), case: Some(30), case_charging: true }), battery: Some(99), ..Default::default() };
        assert!(buds.is_audio());
        assert_eq!(buds.level(), Some(61));
    }
}
