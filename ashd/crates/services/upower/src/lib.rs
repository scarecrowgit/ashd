//! UPower (`org.freedesktop.UPower`, system bus): the power devices it knows, as plain
//! data. The laptop battery still comes from sysinfo; this crate exists for the
//! peripherals: the Bluetooth service merges a UPower device into the BlueZ device whose
//! address appears in its native path or serial (`hid-c8:7b:23:42:a1:02-battery`,
//! `ps-controller-battery-c8:7b:…`, `/org/bluez/hci0/dev_C8_7B_…`), which gives it the
//! charging state BlueZ does not have and a level for devices only the kernel reports.
//!
//! No thread of its own: [`devices`] runs on the caller's connection. Unavailability (no
//! UPower on the bus) is an error the caller treats as "no devices".

use std::collections::HashMap;

use zbus::{
    Connection,
    zvariant::{OwnedObjectPath, OwnedValue},
};

pub const UPOWER: &str = "org.freedesktop.UPower";
pub const PATH: &str = "/org/freedesktop/UPower";
pub const DEVICE: &str = "org.freedesktop.UPower.Device";
/// Where device objects live (for a `PropertiesChanged` match rule).
pub const DEVICES_PATH: &str = "/org/freedesktop/UPower/devices";

/// `Type` values (the ones that matter here).
pub mod kind {
    pub const LINE_POWER: u32 = 1;
    pub const BATTERY: u32 = 2;
    pub const MOUSE: u32 = 5;
    pub const KEYBOARD: u32 = 6;
    pub const PHONE: u32 = 8;
    pub const GAMING_INPUT: u32 = 12;
    pub const HEADSET: u32 = 17;
    pub const SPEAKERS: u32 = 18;
    pub const HEADPHONES: u32 = 19;
}

/// `State` values.
pub mod state {
    pub const CHARGING: u32 = 1;
    pub const DISCHARGING: u32 = 2;
    pub const FULLY_CHARGED: u32 = 4;
    pub const PENDING_CHARGE: u32 = 5;
}

/// One `org.freedesktop.UPower.Device`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpDevice {
    pub path: String,
    pub native_path: String,
    pub serial: String,
    pub model: String,
    /// [`kind`].
    pub kind: u32,
    /// [`state`].
    pub state: u32,
    pub percentage: f64,
    pub is_present: bool,
    /// Powers the machine (the laptop battery, the AC adapter): never a peripheral.
    pub power_supply: bool,
}

impl UpDevice {
    /// From the properties of `GetAll(org.freedesktop.UPower.Device)`.
    pub fn from_props(path: &str, p: &HashMap<String, OwnedValue>) -> Self {
        let text = |k: &str| p.get(k).and_then(|v| v.downcast_ref::<&str>().ok().map(str::to_string)).unwrap_or_default();
        let num = |k: &str| p.get(k).and_then(|v| v.downcast_ref::<u32>().ok()).unwrap_or(0);
        let flag = |k: &str| p.get(k).and_then(|v| v.downcast_ref::<bool>().ok()).unwrap_or(false);
        Self {
            path: path.to_string(),
            native_path: text("NativePath"),
            serial: text("Serial"),
            model: text("Model"),
            kind: num("Type"),
            state: num("State"),
            percentage: p.get("Percentage").and_then(|v| v.downcast_ref::<f64>().ok()).unwrap_or(0.0),
            is_present: flag("IsPresent"),
            power_supply: flag("PowerSupply"),
        }
    }

    /// Charging now (a full battery on the charger is not "charging").
    pub fn charging(&self) -> bool {
        matches!(self.state, state::CHARGING | state::PENDING_CHARGE)
    }

    /// The level in whole percent, for a present device that has a battery.
    pub fn level(&self) -> Option<u8> {
        (self.is_present && self.kind != kind::LINE_POWER && self.percentage.is_finite()).then(|| self.percentage.round().clamp(0.0, 100.0) as u8)
    }

    /// The device's native path or serial names Bluetooth address `mac` (any separator,
    /// any case).
    pub fn mentions(&self, mac: &str) -> bool {
        let want = hex_only(mac);
        want.len() == 12 && [&self.native_path, &self.serial].iter().any(|s| hex_only(s).contains(&want))
    }
}

/// Lower-case hex digits of `s`, separators dropped. Non-hex runs break the digit stream
/// (so `dev_C8_7B…` and `c8:7b…` compare equal, but a word does not glue two numbers).
fn hex_only(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_hexdigit() {
            out.push(c.to_ascii_lowercase());
        } else if !matches!(c, ':' | '_' | '-') {
            out.push('|');
        }
    }
    out
}

/// The peripheral (not a power supply) that belongs to Bluetooth address `mac`.
pub fn for_address<'a>(devices: &'a [UpDevice], mac: &str) -> Option<&'a UpDevice> {
    devices.iter().find(|d| !d.power_supply && d.kind != kind::LINE_POWER && d.mentions(mac))
}

/// Every device UPower knows, read over `conn` (the system bus).
pub async fn devices(conn: &Connection) -> zbus::Result<Vec<UpDevice>> {
    let reply = conn.call_method(Some(UPOWER), PATH, Some(UPOWER), "EnumerateDevices", &()).await?;
    let paths: Vec<OwnedObjectPath> = reply.body().deserialize()?;
    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        let reply = conn.call_method(Some(UPOWER), p.as_str(), Some("org.freedesktop.DBus.Properties"), "GetAll", &(DEVICE,)).await?;
        let props: HashMap<String, OwnedValue> = reply.body().deserialize()?;
        out.push(UpDevice::from_props(p.as_str(), &props));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use zbus::zvariant::Value;

    use super::*;

    fn v(x: impl Into<Value<'static>>) -> OwnedValue {
        x.into().try_to_owned().expect("owned")
    }

    fn props(items: Vec<(&str, OwnedValue)>) -> HashMap<String, OwnedValue> {
        items.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
    }

    #[test]
    fn parses_a_peripheral() {
        let d = UpDevice::from_props(
            "/org/freedesktop/UPower/devices/mouse_hid_c8o7bo23o42oa1o02_battery",
            &props(vec![
                ("NativePath", v("hid-c8:7b:23:42:a1:02-battery")),
                ("Model", v("MX Master 3S")),
                ("Type", v(kind::MOUSE)),
                ("State", v(state::DISCHARGING)),
                ("Percentage", v(9.4f64)),
                ("IsPresent", v(true)),
                ("PowerSupply", v(false)),
            ]),
        );
        assert_eq!((d.kind, d.level(), d.charging()), (kind::MOUSE, Some(9), false));
        assert!(d.mentions("C8:7B:23:42:A1:02"));
        assert!(!d.mentions("C8:7B:23:42:A1:03"));
        let charging = UpDevice { state: state::CHARGING, ..d.clone() };
        assert!(charging.charging());
        assert!(!UpDevice { state: state::FULLY_CHARGED, ..d.clone() }.charging());
        assert_eq!(UpDevice { is_present: false, ..d }.level(), None);
    }

    #[test]
    fn matches_bluez_paths_and_skips_the_system_battery() {
        let bluez = UpDevice { native_path: "/org/bluez/hci0/dev_C8_7B_23_40_A1_00".into(), kind: kind::HEADPHONES, is_present: true, percentage: 82.0, ..Default::default() };
        let laptop = UpDevice { native_path: "BAT0".into(), kind: kind::BATTERY, power_supply: true, is_present: true, ..Default::default() };
        let pad = UpDevice { native_path: "ps-controller-battery-c8:7b:23:44:a1:04".into(), kind: kind::GAMING_INPUT, state: state::CHARGING, is_present: true, percentage: 46.0, ..Default::default() };
        let all = [laptop, bluez.clone(), pad.clone()];
        assert_eq!(for_address(&all, "c8:7b:23:40:a1:00"), Some(&bluez));
        assert_eq!(for_address(&all, "C8:7B:23:44:A1:04"), Some(&pad));
        assert_eq!(for_address(&all, "00:00:00:00:00:00"), None);
        assert!(!bluez.mentions("not a mac"));
    }
}
