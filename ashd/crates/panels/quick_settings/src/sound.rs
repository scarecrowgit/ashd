//! The Sound page: what plays and what listens, and what the audio devices share with the
//! Bluetooth ones (the battery at the right end, "Sound goes here").

use gpui::{AnyElement, Context, IntoElement as _, ParentElement as _, SharedString, Styled as _, Window, px};
use ashd_svc_audio::{Device, DeviceKind, Target};
use ashd_svc_bluetooth::{self as bt, BluetoothState};
use ashd_ui::{kit, theme};

use crate::{QuickSettingsPanel, rows::{foot, sec, sec_label}};

/// Is `audio` the sound of the Bluetooth device `d`? The sound servers put its address into the
/// name: `bluez_output.38_18_4C_AA_10_02.1`, `bluez_input.38:18:4C:AA:10:02`.
pub(crate) fn is_of(audio: &Device, d: &bt::Device) -> bool {
    let name = audio.name.to_ascii_uppercase().replace(':', "_");
    !d.address.is_empty() && name.contains(&d.address.to_ascii_uppercase().replace(':', "_"))
}

/// The right end of a device: the battery of a Bluetooth one, "USB", "display", else its port.
pub(crate) fn detail(audio: &Device, blue: &BluetoothState) -> Option<String> {
    if let Some(d) = blue.devices.iter().find(|d| d.connected && is_of(audio, d)) {
        return Some(d.level().map_or_else(|| "Bluetooth".into(), |l| format!("{l}%")));
    }
    if audio.kind == DeviceKind::Bluetooth {
        return Some("Bluetooth".into());
    }
    if audio.kind == DeviceKind::Hdmi {
        return Some("display".into());
    }
    if audio.bus.as_deref() == Some("usb") {
        return Some("USB".into());
    }
    audio.port.clone().filter(|p| *p != audio.description)
}

impl QuickSettingsPanel {
    pub(crate) fn sound_page(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let audio = self.ctx.services.audio.state.read(cx).clone();
        let blue = self.ctx.services.bluetooth.state.read(cx).clone();
        if !audio.available {
            return vec![sec().pt(px(4.)).pb(px(8.)).child(kit::body("No sound server is running.", cx).text_color(theme(cx).fg_muted)).into_any_element()];
        }
        let mut out = Vec::new();
        let lists = [("Plays on", "out", &audio.sinks, "Nothing to play on."), ("Listens to", "in", &audio.sources, "No microphone.")];
        for (g, (name, id, list, none)) in lists.into_iter().enumerate() {
            let head = sec_label(name, None, cx);
            let mut block = sec().when_first(g).child(head);
            if list.is_empty() {
                block = block.child(kit::meta(none, cx));
            }
            for (ix, d) in list.iter().enumerate() {
                let target = if id == "out" { Target::Sink(d.name.clone()) } else { Target::Source(d.name.clone()) };
                let mut row = kit::choice(SharedString::from(format!("{id}-{ix}")), d.description.clone(), d.is_default)
                    .on_choose(cx.listener(move |this, _, _, _| this.ctx.services.audio.handle.set_default(target.clone())));
                if let Some(text) = detail(d, &blue) {
                    row = row.trailing(kit::num(text, cx).text_color(theme(cx).subtle));
                }
                block = block.child(row);
            }
            out.push(block.into_any_element());
        }
        out.push(
            foot(cx)
                .mt(px(8.))
                .child(kit::link("open-mixer", "Open pavucontrol").on_click(cx.listener(|this, _, _, cx| this.run(["pavucontrol"], cx))))
                .into_any_element(),
        );
        out
    }
}

/// The first section of a page stands closer to the header (4 px).
trait First {
    fn when_first(self, g: usize) -> Self;
}

impl First for gpui::Div {
    fn when_first(self, g: usize) -> Self {
        if g == 0 { self.pt(px(4.)) } else { self }
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_bluetooth::mock::scenario;

    use super::*;

    fn dev(name: &str) -> Device {
        Device { name: name.into(), description: "x".into(), ..Default::default() }
    }

    #[test]
    fn what_stands_at_the_right_end() {
        let blue = scenario("batteries").unwrap();
        let hp = blue.devices.iter().find(|d| d.label() == "WH-1000XM5").unwrap();
        let pulse = dev(&format!("bluez_output.{}.1", hp.address.replace(':', "_")));
        let wire = dev(&format!("bluez_input.{}", hp.address.to_lowercase()));
        assert!(is_of(&pulse, hp) && is_of(&wire, hp));
        assert_eq!(detail(&pulse, &blue).as_deref(), Some("82%"));
        assert_eq!(detail(&Device { kind: DeviceKind::Hdmi, ..dev("hdmi") }, &blue).as_deref(), Some("display"));
        assert_eq!(detail(&Device { bus: Some("usb".into()), ..dev("dac") }, &blue).as_deref(), Some("USB"));
        assert_eq!(detail(&Device { port: Some("Speakers".into()), ..dev("pci") }, &blue).as_deref(), Some("Speakers"));
        assert_eq!(detail(&dev("null"), &blue), None, "nothing is made up");
        // a device without an address matches nothing
        assert!(!is_of(&dev("anything"), &bt::Device::default()));
    }
}
