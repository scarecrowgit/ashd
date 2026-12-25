//! The Bluetooth devices kept in the bar (BarStates.png "Headphones kept in the bar"): a glyph
//! and a level each, inside the settings button.

use ashd_svc_bluetooth::{BluetoothState, Device, battery};
use ashd_ui::Icon;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub glyph: Icon,
    /// Percent; earbuds show the lower of the two. `None`: the device does not tell.
    pub level: Option<u8>,
    /// At or below 10 % and not charging.
    pub low: bool,
}

fn is_low(d: &Device) -> bool {
    d.connected && !d.charging && d.level().is_some_and(|l| l <= battery::CRITICAL)
}

/// The audio device in use first, unless the user hid it ("Show in status bar" off), then the
/// pinned connected devices, then any other at or below 10 % (also a hidden one).
pub fn items(bt: &BluetoothState) -> Vec<Item> {
    if !bt.available || !bt.powered() {
        return Vec::new();
    }
    let audio = || bt.devices.iter().filter(|d| d.connected && d.is_audio() && bt.shows_in_bar(d));
    let first = audio().find(|d| bt.is_pinned(&d.address)).or_else(|| audio().next());
    let mut out: Vec<&Device> = first.into_iter().collect();
    let pinned = bt.devices.iter().filter(|d| d.connected && bt.is_pinned(&d.address));
    for d in pinned.chain(bt.devices.iter().filter(|d| is_low(d))) {
        if !out.iter().any(|o| o.address == d.address) {
            out.push(d);
        }
    }
    out.into_iter().map(|d| Item { glyph: glyph(d.glyph()), level: d.level().map(|l| l.min(100)), low: is_low(d) }).collect()
}

fn glyph(name: &str) -> Icon {
    let file = |ic: &Icon| ic.path().strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg")) == Some(name);
    Icon::ALL.iter().copied().find(file).unwrap_or(Icon::Bluetooth)
}

#[cfg(test)]
mod tests {
    use ashd_svc_bluetooth::{Buds, DeviceKind, mock::scenario};

    use super::*;

    #[test]
    fn the_headphones_first_then_what_is_pinned_or_low() {
        let s = scenario("batteries").unwrap();
        assert_eq!(
            items(&s),
            vec![Item { glyph: Icon::Headphones, level: Some(82), low: false }, Item { glyph: Icon::Mouse, level: Some(9), low: true }]
        );
    }

    #[test]
    fn nothing_without_audio_a_pin_or_an_empty_device() {
        let mut s = scenario("batteries").unwrap();
        s.pinned.clear();
        for d in s.devices.iter_mut() {
            if d.is_audio() {
                d.connected = false;
            }
            if d.kind == DeviceKind::Mouse {
                d.battery = Some(40);
            }
        }
        assert!(items(&s).is_empty());
        // a pinned keyboard comes in; a low mouse too, by itself
        let kb = s.devices.iter().find(|d| d.kind == DeviceKind::Keyboard).unwrap().address.clone();
        s.pinned.push(kb);
        assert_eq!(items(&s), vec![Item { glyph: Icon::Keyboard, level: Some(58), low: false }]);
        s.adapter.as_mut().unwrap().powered = false;
        assert!(items(&s).is_empty(), "Bluetooth off");
    }

    #[test]
    fn unchecking_an_audio_device_takes_it_out_of_the_bar() {
        let mut s = scenario("batteries").unwrap();
        s.pinned.clear();
        s.hidden = s.devices.iter().filter(|d| d.connected && d.is_audio()).map(|d| d.address.clone()).collect();
        assert!(items(&s).iter().all(|i| i.low), "only the empty mouse is left");
        // a pin wins over a hide
        s.pinned.push(s.hidden[0].clone());
        assert!(!items(&s)[0].low);
    }

    #[test]
    fn earbuds_show_the_lower_level_and_warn_unless_they_charge() {
        let buds = Buds { left: Some(8), right: Some(40), case: None, case_charging: false };
        let d = Device { connected: true, buds: Some(buds), ..Default::default() };
        assert!(is_low(&d) && d.level() == Some(8));
        assert!(!is_low(&Device { charging: true, ..d }), "charging never warns");
    }
}
