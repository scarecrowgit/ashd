//! What the OSD shows, as plain data (no GPUI): kinds and the volume bar maths.

/// One OSD variant.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Default sink: icon, bar, value (muted / boost variants).
    Volume,
    /// Default source: "Microphone" and "off" / "on".
    Mic,
    /// First display's brightness: sun, line, value.
    Brightness,
    /// A Bluetooth audio device just connected: its glyph, name and battery, by address.
    Bluetooth(String),
}

/// The 150 % ceiling of the audio service (`ashd_svc_audio::MAX_VOLUME`).
const SCALE_MAX: f32 = ashd_svc_audio::MAX_VOLUME;

/// The value line of the board `Osd`.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    /// The lit share of the line, 0..=1; it ends in a node. `None`: an empty line (muted, or no
    /// device).
    pub fill: Option<f32>,
    /// The 100 % mark (only above 100 %).
    pub tick: Option<f32>,
    /// "62", "128", "off", or "--" when there is no sink.
    pub text: String,
}

/// Bar for `volume` (1.0 = 100 %). Up to 100 % the line is the 0..100 range; boosted, it is
/// 0..150 so the 100 % mark stands two thirds along.
pub fn volume_bar(volume: f32, muted: bool, has_device: bool) -> Bar {
    let volume = if volume.is_finite() { volume.clamp(0.0, SCALE_MAX) } else { 0.0 };
    if muted || !has_device {
        return Bar { fill: None, tick: None, text: if has_device { "off" } else { "--" }.into() };
    }
    let boost = volume > 1.0 + 1e-3;
    Bar {
        fill: Some(if boost { volume / SCALE_MAX } else { volume.min(1.0) }),
        tick: boost.then_some(1.0 / SCALE_MAX),
        text: ((volume * 100.0).round() as i32).to_string(),
    }
}

/// The level of a Bluetooth device: "84%", "L 80% R 75%" for earbuds that tell, nothing for a
/// device that does not say.
pub fn battery_text(battery: Option<u8>, left: Option<u8>, right: Option<u8>) -> Option<String> {
    let side = |name: &str, l: Option<u8>| l.map(|l| format!("{name} {l}%"));
    let sides: Vec<String> = side("L", left).into_iter().chain(side("R", right)).collect();
    if sides.is_empty() { battery.map(|l| format!("{l}%")) } else { Some(sides.join(" ")) }
}

/// The brightness bar: `level` 0..=1 fills the track, the value is the whole percent.
pub fn brightness_bar(level: f32, has_display: bool) -> Bar {
    let level = if level.is_finite() { level.clamp(0.0, 1.0) } else { 0.0 };
    if !has_display {
        return Bar { fill: None, tick: None, text: "--".into() };
    }
    Bar { fill: Some(level), tick: None, text: ((level * 100.0).round() as i32).to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_volume() {
        assert_eq!(volume_bar(0.62, false, true), Bar { fill: Some(0.62), tick: None, text: "62".into() });
        assert_eq!(volume_bar(0.0, false, true).fill, Some(0.0), "the node stands at the beginning");
    }

    /// Board Osd, "Muted": an empty line without a node, and "off".
    #[test]
    fn muted_is_an_empty_line_and_says_off() {
        assert_eq!(volume_bar(0.62, true, true), Bar { fill: None, tick: None, text: "off".into() });
        assert_eq!(volume_bar(1.28, true, true).tick, None);
    }

    /// Board Osd, "Past 100".
    #[test]
    fn boost_scales_to_150_with_a_tick_at_100() {
        let b = volume_bar(1.28, false, true);
        assert_eq!(b.text, "128");
        assert!((b.fill.unwrap() - 1.28 / 1.5).abs() < 1e-6);
        assert!((b.tick.unwrap() - 2.0 / 3.0).abs() < 1e-6);
        let full = volume_bar(1.0, false, true);
        assert!(full.tick.is_none() && full.fill == Some(1.0));
        let top = volume_bar(9.0, false, true);
        assert_eq!((top.fill, top.text.as_str()), (Some(1.0), "150"));
    }

    #[test]
    fn missing_device_and_garbage() {
        assert_eq!(volume_bar(0.4, false, false), Bar { fill: None, tick: None, text: "--".into() });
        assert_eq!(volume_bar(f32::NAN, false, true).fill, Some(0.0));
        assert_eq!(volume_bar(-1.0, false, true).fill, Some(0.0));
    }

    #[test]
    fn brightness_bar_is_a_plain_percentage() {
        assert_eq!(brightness_bar(0.4, true), Bar { fill: Some(0.4), tick: None, text: "40".into() });
        assert_eq!(brightness_bar(1.7, true).text, "100");
        assert_eq!(brightness_bar(-1.0, true).fill, Some(0.0));
        assert_eq!(brightness_bar(f32::NAN, true).text, "0");
        assert_eq!(brightness_bar(0.5, false), Bar { fill: None, tick: None, text: "--".into() });
    }

    #[test]
    fn batteries_in_words() {
        assert_eq!(battery_text(Some(84), None, None).as_deref(), Some("84%"));
        assert_eq!(battery_text(Some(75), Some(80), Some(75)).as_deref(), Some("L 80% R 75%"));
        assert_eq!(battery_text(None, None, Some(60)).as_deref(), Some("R 60%"));
        assert_eq!(battery_text(None, None, None), None);
    }
}
