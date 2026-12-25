//! Bar geometry (kit/mock Bar.png, BarStates.png, `ashd.css` "Bar") and the fit of the status
//! block. Sizes the rail, the dock or the surface need too are in `metrics::bar`.
//!
//! The status block hugs its content. The dock stands in the middle of the output, so on a
//! narrow screen the block has only [`frame::bar_fit`](ashd_shell_core::frame::bar_fit)`.room()`
//! px: [`fit`] picks the fullest [`Form`] that still fits.

use ashd_tokens::metrics::bar;

/// Every button of the bar reaches from the hairline to the edge of the screen.
pub const BUTTON_H: f32 = bar::BUTTON_H;
/// The clock's cell: its right hairline (inside the width) goes on where the rail's ends.
pub const TIME_W: f32 = bar::TIME_W;
pub const TIME_SIZE: f32 = 15.0;
pub const DATE_GAP: f32 = 16.0;
/// cpu | mem; inside a meter; the line under one: 1.5 px, 11 above the screen edge.
pub const METERS_GAP: f32 = 16.0;
pub const METER_GAP: f32 = 6.0;
pub const METER_LINE_H: f32 = 1.5;
pub const METER_LINE_BOTTOM: f32 = 11.0;
/// Characters a meter's value has room for at least (`min-width: 4ch`): `100%`, `9.9G`.
pub const METER_CHARS: usize = 4;
/// Settings button: between its stats; glyph to text everywhere in the bar.
pub const SETTINGS_GAP: f32 = 14.0;
pub const ICON_GAP: f32 = 6.0;
pub const ICON: f32 = 16.0;
/// The Wi-Fi glyph, drawn over its 16 px box to look as large as the others.
pub const WIFI_ICON: f32 = 20.0;
pub const BATTERY_ICON: f32 = 18.0;
pub const SHIELD_ICON: f32 = 15.0;
/// A track title and a Wi-Fi name are cut at this width; under the other one a title is left out.
pub const NAME_MAX: f32 = 92.0;
pub const TITLE_MIN: f32 = 40.0;
/// Touchpad travel that counts as one wheel notch on the now-playing control.
pub const NOW_PLAYING_SCROLL_PIXELS: f32 = 40.0;

/// End group.
pub const END_ICON: f32 = 18.0;
pub const MAP_COUNT_GAP: f32 = 10.0;
pub const MODE_W: f32 = 34.0;
pub const MODE_H: f32 = 30.0;
pub const MODE_GAP: f32 = 2.0;
pub const SESSION_W: f32 = 40.0;
pub const REC_DOT: f32 = 8.0;

/// Measured widths of everything the status block shows now, px. A text that is not there is 0.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Widths {
    pub date: f32,
    /// `cpu` and `mem` alike: three characters.
    pub caption: f32,
    pub cpu: f32,
    pub mem: f32,
    /// The network's text, and whether it is a name (a Wi-Fi's) that may go.
    pub net: f32,
    pub net_is_name: bool,
    pub shield: bool,
    /// `None`: no sound sink.
    pub volume: Option<f32>,
    /// Percent, and what is beside it (watts, time left).
    pub battery: Option<(f32, f32)>,
    /// The text beside the percent is the time a low battery has left: it stays to the end.
    pub battery_low: bool,
    /// The devices kept in the bar, first the one that stays.
    pub devices: Vec<f32>,
    /// "Stay awake" is on: the width of what stands beside its glyph.
    pub awake: Option<f32>,
    pub layout: f32,
    /// The whole title; `None`: no player.
    pub title: Option<f32>,
    pub unread: f32,
}

/// What the block shows of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Form {
    /// Width the title gets at most, `None`: the glyph alone.
    pub title: Option<f32>,
    pub battery_sub: bool,
    pub net_name: bool,
    pub all_devices: bool,
    pub gap: f32,
    pub date: bool,
    pub captions: bool,
}

impl Form {
    pub const FULL: Form = Form {
        title: Some(NAME_MAX),
        battery_sub: true,
        net_name: true,
        all_devices: true,
        gap: bar::STATUS_GAP,
        date: true,
        captions: true,
    };
}

/// Glyph, gap, text.
fn stat(icon: f32, text: f32) -> f32 {
    icon + if text > 0.0 { ICON_GAP + text } else { 0.0 }
}

/// Width of the status block drawn as `f`.
pub fn width(w: &Widths, f: &Form) -> f32 {
    let meter = |value: f32| value + if f.captions { w.caption + METER_GAP } else { 0.0 };
    let mut stats = vec![
        stat(ICON, if w.net_is_name && !f.net_name { 0.0 } else { w.net }) + if w.shield { ICON_GAP + SHIELD_ICON } else { 0.0 },
    ];
    stats.extend(w.volume.map(|v| stat(ICON, v)));
    stats.extend(w.battery.map(|(percent, sub)| stat(BATTERY_ICON, percent) + if f.battery_sub && sub > 0.0 { ICON_GAP + sub } else { 0.0 }));
    stats.extend(w.devices.iter().take(if f.all_devices { usize::MAX } else { 1 }).map(|d| stat(ICON, *d)));
    let settings = stats.iter().sum::<f32>() + SETTINGS_GAP * (stats.len() - 1) as f32;

    let mut items = vec![
        TIME_W + if f.date { DATE_GAP + w.date } else { 0.0 },
        meter(w.cpu) + METERS_GAP + meter(w.mem),
        settings,
    ];
    items.extend(w.awake.map(|text| stat(ICON, text)));
    if w.layout > 0.0 {
        items.push(w.layout);
    }
    items.extend(w.title.map(|t| stat(ICON, f.title.map_or(0.0, |max| t.min(max)))));
    items.push(stat(ICON, w.unread));
    items.iter().sum::<f32>() + f.gap * (items.len() - 1) as f32
}

/// The fullest form not wider than `room`. What goes, in this order (kit/DECISIONS.md "B: rail
/// and bar"): the track title (cut first), the watts, the Wi-Fi's name (then every device but
/// the first), the gaps 24 -> 16 -> 12, the date, the meters' captions; the time a low battery has
/// left goes last. A row still too wide then pushes the dock out of the middle.
pub fn fit(w: &Widths, room: f32) -> Form {
    let mut f = Form::FULL;
    if width(w, &f) <= room {
        return f;
    }
    f.title = None;
    // (the hundredth is for sums of thirds)
    let left = room - width(w, &f) - ICON_GAP + 0.01;
    if w.title.is_some() && left >= TITLE_MIN {
        f.title = Some(left.floor().min(NAME_MAX));
        return f;
    }
    let steps: [fn(&mut Form, &Widths); 8] = [
        |f, w| f.battery_sub = w.battery_low,
        |f, _| f.net_name = false,
        |f, _| f.all_devices = false,
        |f, _| f.gap = 16.0,
        |f, _| f.gap = 12.0,
        |f, _| f.date = false,
        |f, _| f.captions = false,
        |f, _| f.battery_sub = false,
    ];
    for step in steps {
        if width(w, &f) <= room {
            break;
        }
        step(&mut f, w);
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mono 12 is 7.2 px a character.
    fn ch(n: usize) -> f32 {
        n as f32 * 7.2
    }

    /// Bar.png: 14:51 | Fri 13 Nov, cpu 12%, mem 6.7G, 1G, 62, EN, Night ferry, 3.
    fn desktop() -> Widths {
        Widths {
            date: 58.0,
            caption: ch(3),
            cpu: ch(4),
            mem: ch(4),
            net: ch(2),
            volume: Some(ch(2)),
            layout: ch(2),
            title: Some(63.0),
            unread: ch(1),
            ..Widths::default()
        }
    }

    /// BarStates.png "Laptop", with a title and a VPN: everything there is.
    fn laptop() -> Widths {
        Widths {
            net: ch(4),
            net_is_name: true,
            shield: true,
            battery: Some((ch(3), ch(4))),
            devices: vec![ch(3)],
            title: Some(140.0),
            ..desktop()
        }
    }

    /// The Surface (1664 px) with an 11-app dock: `BarFit::room`.
    const SURFACE: f32 = (1664.0 - 523.0) / 2.0 - 24.0;
    /// The same dock at 1920.
    const DESKTOP: f32 = (1920.0 - 523.0) / 2.0 - 24.0;

    #[test]
    fn the_board_row_is_as_wide_as_drawn() {
        // Bar.png: the count behind the bell ends at x 602
        let w = width(&desktop(), &Form::FULL);
        assert!((w - 602.0).abs() < 3.0, "{w}");
        // BarStates.png "Laptop": 704 - 56, less the gap the mock keeps before an empty title
        let laptop = Widths { shield: false, devices: vec![], title: Some(0.0), ..laptop() };
        let w = width(&laptop, &Form::FULL);
        assert!((w - 642.0).abs() < 3.0, "{w}");
    }

    #[test]
    fn everything_the_boards_draw_fits_at_1920() {
        assert_eq!(fit(&desktop(), DESKTOP), Form::FULL);
        for w in [
            Widths { shield: true, ..desktop() },
            Widths { net: ch(11), ..desktop() },
            Widths { devices: vec![ch(3)], ..desktop() },
        ] {
            assert_eq!(fit(&w, DESKTOP), Form::FULL, "{w:?}");
        }
    }

    #[test]
    fn staying_awake_has_a_place_of_its_own() {
        let plain = width(&desktop(), &Form::FULL);
        let on = |text| width(&Widths { awake: Some(text), ..desktop() }, &Form::FULL) - plain;
        assert_eq!(on(0.0), ICON + bar::STATUS_GAP, "the cup");
        assert!((on(ch(3)) - (ICON + ICON_GAP + ch(3) + bar::STATUS_GAP)).abs() < 0.01, "and \"lid\"");
        assert!(fit(&Widths { awake: Some(ch(3)), ..desktop() }, DESKTOP).date, "the date still fits");
    }

    #[test]
    fn items_go_in_the_decided_order() {
        let w = laptop();
        let full = width(&w, &Form::FULL);
        assert_eq!(fit(&w, full), Form::FULL);
        // the title is cut before it goes
        let f = fit(&w, full - 20.0);
        assert_eq!(f, Form { title: Some(72.0), ..Form::FULL });
        // then one thing after the other, each only when the one before was not enough
        let mut stages = vec![Form { title: None, ..Form::FULL }];
        let mut next = |change: fn(&mut Form)| {
            let mut f = stages[stages.len() - 1];
            change(&mut f);
            stages.push(f);
        };
        next(|f| f.battery_sub = false);
        next(|f| f.net_name = false);
        next(|f| f.gap = 16.0);
        next(|f| f.gap = 12.0);
        next(|f| f.date = false);
        next(|f| f.captions = false);
        for f in stages {
            let got = fit(&w, width(&w, &f));
            // (one device: giving up the others changes nothing)
            assert_eq!(Form { all_devices: true, ..got }, f);
        }
    }

    #[test]
    fn the_surface_keeps_the_block_clear_of_the_dock() {
        for w in [
            laptop(),
            Widths { net: ch(11), net_is_name: false, shield: false, ..laptop() },
            Widths { battery: Some((ch(4), ch(4))), volume: Some(ch(4)), mem: ch(5), unread: ch(3), ..laptop() },
        ] {
            let f = fit(&w, SURFACE);
            assert!(width(&w, &f) <= SURFACE, "{f:?}: {}", width(&w, &f));
        }
    }

    #[test]
    fn a_low_battery_keeps_its_time_and_one_device_stays() {
        let w = Widths { battery_low: true, battery: Some((ch(2), ch(6))), devices: vec![ch(3), ch(2)], ..laptop() };
        let f = fit(&w, SURFACE);
        assert!(f.battery_sub && !f.all_devices, "{f:?}");
        assert!(!fit(&w, 100.0).battery_sub, "nothing left to give up but that");
    }

    #[test]
    fn a_title_that_would_be_a_stump_is_left_out() {
        let w = desktop();
        let bare = width(&w, &Form { title: None, ..Form::FULL });
        assert_eq!(fit(&w, bare + ICON_GAP + TITLE_MIN).title, Some(TITLE_MIN));
        assert_eq!(fit(&w, bare + ICON_GAP + TITLE_MIN - 1.0), Form { title: None, ..Form::FULL });
    }
}
