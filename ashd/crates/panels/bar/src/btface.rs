//! The flip slot's Bluetooth face (board "Status bar — flip slot"): the active audio
//! device (glyph, short name, battery glyph, percent; earbuds L / R), the pinned devices and
//! every device at or below 10 % in `err`, laid out inside the CPU / MEM slot so nothing to
//! the right moves. [`model`] and [`fit`] are plain data; [`face`] draws it.

use ashd_svc_bluetooth::{BluetoothState, Device, battery};
use ashd_ui::{Icon, Theme, battery::glyph_width, battery_level, icon};
use gpui::{Div, ParentElement as _, Styled as _, div, px};

use crate::{caps, geom};

/// The short name of the audio device: at most this many characters (`XM5`, `Buds2`).
pub const NAME_MAX: usize = 5;
/// Gaps: glyph → name / level, name → battery, battery glyph → percent, item → item,
/// L → R of earbuds, side label → glyph.
pub const GLYPH_GAP: f32 = geom::NET_GAP;
pub const NAME_GAP: f32 = 6.0;
pub const PCT_GAP: f32 = 4.0;
pub const ITEM_GAP: f32 = 10.0;
pub const SIDE_GAP: f32 = 8.0;
pub const SIDE_LABEL_GAP: f32 = 4.0;
/// Battery glyphs: 20 × 9 for the device with a name, 18 × 9 for the rest and the buds.
pub const MAIN_W: f32 = 20.0;
pub const SMALL_W: f32 = 18.0;
pub const GLYPH_H: f32 = 9.0;

/// What one item shows of its battery.
#[derive(Clone, Debug, PartialEq)]
pub enum Levels {
    One { level: u8, charging: bool },
    Buds { left: Option<u8>, right: Option<u8> },
    None,
}

/// One device in the face.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// The ashd icon name (`headphones`, `earbuds`, `mouse` …).
    pub glyph: &'static str,
    pub name: Option<String>,
    pub levels: Levels,
    /// Joined because it is at or below 10 % (drawn in `err`).
    pub alert: bool,
}

/// The face's content.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub items: Vec<Item>,
    /// The face exists: a Bluetooth audio device the user did not hide is connected, or a
    /// pinned device is.
    pub available: bool,
    /// A device is at or below 10 % (the pager's alert dot while the system face shows).
    pub low: bool,
}

fn is_low(d: &Device) -> bool {
    d.connected && !d.charging && d.level().is_some_and(|l| l <= battery::CRITICAL)
}

fn levels(d: &Device) -> Levels {
    match (d.buds, d.battery) {
        (Some(b), _) if b.left.is_some() || b.right.is_some() => Levels::Buds { left: b.left, right: b.right },
        (_, Some(level)) => Levels::One { level, charging: d.charging },
        _ => Levels::None,
    }
}

/// The face for `bt`: the active audio device first (named) unless the user hid it ("Show
/// in status bar" off), then the pinned connected devices, then any other device at or
/// below 10 % (an alert shows even for a hidden device).
pub fn model(bt: &BluetoothState) -> Model {
    if !bt.available || !bt.powered() {
        return Model::default();
    }
    // audio devices the user did not hide (the pinned one first), not just the active one
    let audio_shown = || bt.devices.iter().filter(|d| d.connected && d.is_audio() && bt.shows_in_bar(d));
    let audio = audio_shown().find(|d| bt.is_pinned(&d.address)).or_else(|| audio_shown().next());
    let pinned: Vec<&Device> = bt.devices.iter().filter(|d| d.connected && bt.is_pinned(&d.address)).collect();
    let available = audio.is_some() || !pinned.is_empty();
    let mut out: Vec<&Device> = audio.into_iter().collect();
    for d in pinned.into_iter().chain(bt.devices.iter().filter(|d| is_low(d))) {
        if !out.iter().any(|o| o.address == d.address) {
            out.push(d);
        }
    }
    let items = out
        .iter()
        .enumerate()
        .map(|(i, d)| Item {
            glyph: d.glyph(),
            // the first device is named (the audio device, or the first pinned one)
            name: (i == 0).then(|| d.short_name(NAME_MAX)).filter(|n| !n.is_empty()),
            levels: levels(d),
            alert: is_low(d),
        })
        .collect();
    Model { items, available, low: bt.devices.iter().any(is_low) }
}

fn pct_w() -> f32 {
    geom::slot_w(4, geom::VALUE_SIZE)
}

/// Width of one item as [`face`] draws it.
pub fn item_width(item: &Item) -> f32 {
    let mut w = geom::STATUS_ICON;
    if let Some(n) = &item.name {
        w += GLYPH_GAP + geom::slot_w(n.chars().count(), geom::CAPTION_SIZE);
    }
    let one = |gw: f32| glyph_width(gw) + PCT_GAP + pct_w();
    let side = || geom::slot_w(1, geom::CAPTION_SIZE) + SIDE_LABEL_GAP + one(SMALL_W);
    match &item.levels {
        Levels::One { .. } => w += if item.name.is_some() { NAME_GAP } else { GLYPH_GAP } + one(if item.name.is_some() { MAIN_W } else { SMALL_W }),
        Levels::Buds { left, right } => {
            let n = usize::from(left.is_some()) + usize::from(right.is_some());
            w += if item.name.is_some() { NAME_GAP } else { GLYPH_GAP } + n as f32 * side() + n.saturating_sub(1) as f32 * SIDE_GAP;
        }
        Levels::None => {}
    }
    w
}

/// Width of the whole face.
pub fn face_width(items: &[Item]) -> f32 {
    items.iter().map(item_width).sum::<f32>() + ITEM_GAP * items.len().saturating_sub(1) as f32
}

/// The items that fit `slot` px: earbuds give up their L / R pair for the lower level
/// first, then the pinned extras go (from the end), then alerts down to one, then the name,
/// then the last alert.
pub fn fit(mut items: Vec<Item>, slot: f32) -> Vec<Item> {
    while face_width(&items) > slot {
        let many = items.len() > 1;
        if let Some(it) = items.first_mut()
            && let Levels::Buds { left, right } = it.levels
            && many
        {
            let level = left.into_iter().chain(right).min().unwrap_or(0);
            it.levels = Levels::One { level, charging: false };
            continue;
        }
        if let Some(ix) = items.iter().rposition(|i| !i.alert).filter(|&ix| ix > 0) {
            items.remove(ix);
            continue;
        }
        if items.iter().skip(1).filter(|i| i.alert).count() > 1 {
            items.pop();
            continue;
        }
        if let Some(it) = items.first_mut().filter(|i| i.name.is_some()) {
            it.name = None;
            continue;
        }
        if items.len() > 1 {
            items.pop();
            continue;
        }
        // one item that does not fit at all: show it anyway (cannot happen with the
        // board's sizes, see the tests)
        break;
    }
    items
}

fn glyph_icon(name: &str) -> Icon {
    Icon::ALL.iter().copied().find(|ic| ic.path().strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg")) == Some(name)).unwrap_or(Icon::Bluetooth)
}

/// The face, left-aligned, as wide as its content (never wider than [`fit`] allowed).
pub fn face(items: &[Item], t: &Theme) -> Div {
    let pct = pct_w();
    div().flex().flex_none().items_center().gap(px(ITEM_GAP)).children(items.iter().map(|item| {
        let ink = if item.alert { t.err } else { t.fg };
        let mut el = div().flex().flex_none().items_center().gap(px(GLYPH_GAP)).child(icon(glyph_icon(item.glyph), geom::STATUS_ICON).text_color(ink));
        if let Some(n) = &item.name {
            el = el.child(caps(n.clone(), geom::CAPTION_SIZE, t.fg, t).min_w(px(geom::slot_w(n.chars().count(), geom::CAPTION_SIZE))));
        }
        let lead = if item.name.is_some() { NAME_GAP - GLYPH_GAP } else { 0.0 };
        match &item.levels {
            Levels::One { level, charging } => {
                let w = if item.name.is_some() { MAIN_W } else { SMALL_W };
                el = el.child(battery_level("bar-bt", *level, *charging, w, GLYPH_H, false, geom::VALUE_SIZE, pct, PCT_GAP, t).ml(px(lead)));
            }
            Levels::Buds { left, right } => {
                let side = |label: &'static str, l: Option<u8>| {
                    l.map(|l| {
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(SIDE_LABEL_GAP))
                            .child(caps(label, geom::CAPTION_SIZE, t.fg_muted, t).min_w(px(geom::slot_w(1, geom::CAPTION_SIZE))))
                            .child(battery_level("bar-bt", l, false, SMALL_W, GLYPH_H, false, geom::VALUE_SIZE, pct, PCT_GAP, t))
                    })
                };
                el = el.child(div().flex().flex_none().items_center().gap(px(SIDE_GAP)).ml(px(lead)).children(side("L", *left)).children(side("R", *right)));
            }
            Levels::None => {}
        }
        el
    }))
}

#[cfg(test)]
mod tests {
    use ashd_svc_bluetooth::{Buds, DeviceKind, mock::scenario};

    use super::*;

    fn widest(levels: Levels) -> Item {
        Item { glyph: "headphones", name: Some("WWWWW".into()), levels, alert: false }
    }

    fn alert() -> Item {
        Item { glyph: "mouse", name: None, levels: Levels::One { level: 9, charging: false }, alert: true }
    }

    #[test]
    fn the_board_face() {
        let s = scenario("batteries").unwrap();
        let m = model(&s);
        assert!(m.available && m.low);
        // the headphones (pinned audio) named, the pinned mouse at 9 % in err
        assert_eq!(m.items.len(), 2);
        assert_eq!((m.items[0].glyph, m.items[0].name.as_deref()), ("headphones", Some("XM5")));
        assert_eq!(m.items[0].levels, Levels::One { level: 82, charging: false });
        assert_eq!((m.items[1].glyph, m.items[1].name.as_deref(), m.items[1].alert), ("mouse", None, true));
        for gap in [12.0, 8.0, 6.0] {
            assert_eq!(fit(m.items.clone(), geom::flip_slot_w(gap)), m.items, "fits as it is at gap {gap}");
        }
    }

    #[test]
    fn no_face_without_audio_or_a_pin() {
        let mut s = scenario("batteries").unwrap();
        s.pinned.clear();
        for d in s.devices.iter_mut().filter(|d| d.is_audio()) {
            d.connected = false;
        }
        let m = model(&s);
        assert!(!m.available, "a low mouse alone is a toast, not a face");
        assert!(m.low);
        // a pinned keyboard brings the face back, named
        let kb = s.devices.iter().find(|d| d.kind == DeviceKind::Keyboard).unwrap().address.clone();
        s.pinned.push(kb);
        let m = model(&s);
        assert!(m.available);
        assert_eq!(m.items[0].name.as_deref(), Some("K3"));
        // Bluetooth off: nothing
        s.adapter.as_mut().unwrap().powered = false;
        assert_eq!(model(&s), Model::default());
    }

    #[test]
    fn unchecking_an_audio_device_takes_it_out_of_the_bar() {
        let mut s = scenario("batteries").unwrap();
        s.pinned.clear();
        let audio: Vec<_> = s.devices.iter().filter(|d| d.connected && d.is_audio()).collect();
        // audio devices show in the bar by default, so the checkbox is on for them
        assert!(audio.iter().all(|d| s.shows_in_bar(d)));
        let addrs: Vec<String> = audio.iter().map(|d| d.address.clone()).collect();
        assert!(model(&s).items.iter().any(|i| i.name.is_some()));
        s.hidden = addrs;
        let m = model(&s);
        assert!(!m.available, "every audio device hidden, nothing pinned");
        // a pin wins over a hide
        s.pinned.push(s.hidden[0].clone());
        assert!(model(&s).available);
    }

    #[test]
    fn earbuds_show_left_and_right() {
        let mut s = scenario("batteries").unwrap();
        s.pinned.clear();
        for d in s.devices.iter_mut() {
            if d.label() == "WH-1000XM5" {
                d.connected = false;
            }
            if d.kind == DeviceKind::Mouse {
                d.battery = Some(40);
            }
        }
        let m = model(&s);
        assert_eq!(m.items.len(), 1);
        assert_eq!((m.items[0].glyph, m.items[0].name.as_deref()), ("earbuds", Some("Buds2")));
        assert_eq!(m.items[0].levels, Levels::Buds { left: Some(64), right: Some(61) });
        assert!(face_width(&m.items) <= geom::flip_slot_w(6.0));
    }

    #[test]
    fn the_face_never_outgrows_the_slot() {
        let crowded = vec![
            widest(Levels::Buds { left: Some(100), right: Some(100) }),
            Item { glyph: "keyboard", name: None, levels: Levels::One { level: 100, charging: false }, alert: false },
            alert(),
            alert(),
            alert(),
        ];
        for gap in [12.0, 8.0, 6.0] {
            let slot = geom::flip_slot_w(gap);
            let got = fit(crowded.clone(), slot);
            assert!(face_width(&got) <= slot, "gap {gap}: {} > {slot}", face_width(&got));
            // the named device stays first and keeps its name, one alert stays
            assert_eq!((got[0].glyph, got[0].name.as_deref()), ("headphones", Some("WWWWW")));
            assert_eq!(got.iter().filter(|i| i.alert).count(), 1, "gap {gap}");
        }
        // every single item fits on its own, with its name, earbuds with both sides
        for item in [widest(Levels::One { level: 100, charging: true }), widest(Levels::Buds { left: Some(100), right: Some(100) }), alert()] {
            assert!(item_width(&item) <= geom::flip_slot_w(6.0), "{item:?}: {}", item_width(&item));
        }
        // the board's two items: 183 px at most
        let board = vec![widest(Levels::One { level: 100, charging: false }), alert()];
        assert!(face_width(&board) <= geom::flip_slot_w(6.0));
        assert_eq!(fit(board.clone(), geom::flip_slot_w(6.0)), board);
    }

    #[test]
    fn a_low_bud_brings_the_alert() {
        let d = Device { connected: true, buds: Some(Buds { left: Some(8), right: Some(40), case: None, case_charging: false }), ..Default::default() };
        assert!(is_low(&d));
        assert!(!is_low(&Device { charging: true, ..d.clone() }), "charging never warns");
    }
}
