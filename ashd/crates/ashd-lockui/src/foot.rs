//! The foot row of both screens: what is playing, notifications and the battery on the left,
//! the power buttons on the right. Text and icons only, nothing is boxed.

use std::{sync::OnceLock, time::Instant};

use ashd_gfx::{Painter, icon::Icon};
use ashd_tokens::metrics::strict;

use crate::{
    Button, LockUi, Spot,
    draw::{Ctx, Palette},
    layout as L,
    motion::mix,
};

pub(crate) struct Icons {
    pub arrow: Icon,
    suspend: Icon,
    reboot: Icon,
    power_off: Icon,
    pause: Icon,
    play: Icon,
    battery: Icon,
}

/// The mock's battery: a body, a pole and three bars. It does not follow the level, the
/// number beside it does. One drawing for each level of [`strict`].
const BATTERY: [&str; 3] = [
    r##"<svg viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.6"><path d="M4 7h14a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2zM22.5 11v2M6 10.5v3M9.5 10.5v3M13 10.5v3"/></svg>"##,
    r##"<svg viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.6" stroke-linecap="square" stroke-linejoin="miter"><path d="M3 7h16a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1zM22.5 11v2M6 10.5v3M9.5 10.5v3M13 10.5v3"/></svg>"##,
    r##"<svg viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.6" stroke-linecap="square" stroke-linejoin="miter"><path d="M2 7h18v10H2zM22.5 11v2M6 10.5v3M9.5 10.5v3M13 10.5v3"/></svg>"##,
];

impl Icons {
    pub fn get() -> &'static Self {
        static ICONS: OnceLock<Icons> = OnceLock::new();
        macro_rules! icon {
            ($n:literal) => {
                Icon::embedded(
                    $n,
                    [
                        include_str!(concat!("../../../assets/icons/level-0/", $n, ".svg")),
                        include_str!(concat!("../../../assets/icons/level-1/", $n, ".svg")),
                        include_str!(concat!("../../../assets/icons/", $n, ".svg")),
                    ][strict::level()],
                )
            };
        }
        ICONS.get_or_init(|| Self {
            arrow: icon!("chevron_right"),
            suspend: icon!("moon"),
            reboot: icon!("reboot"),
            power_off: icon!("power"),
            pause: icon!("pause"),
            play: icon!("play"),
            battery: Icon::embedded("battery", BATTERY[strict::level()]),
        })
    }
}

/// `rect` of a line of text that starts at `x`, grown to a comfortable target.
pub(crate) fn hit(x: f64, w: f64, cy: f64) -> [f64; 4] {
    [x - L::HIT_PAD, cy - L::HIT_H / 2.0, w + 2.0 * L::HIT_PAD, L::HIT_H]
}

pub(crate) fn draw(ui: &LockUi, p: &mut Painter<'_>, cx: &mut Ctx<'_>, c: &Palette, (dw, dh): (f64, f64), now: Instant) -> Vec<(Spot, [f64; 4])> {
    let icons = Icons::get();
    let top = dh - L::EDGE_Y - L::TEXT_H;
    let cy = top + L::TEXT_H / 2.0;
    let text_top = top + L::TEXT_DROP;
    let mut hits = Vec::new();

    // ── power, right to left ─────────────────────────────────────────────────
    let mut right = dw - L::EDGE_X;
    let armed = ui.armed(now);
    for b in ui.buttons().into_iter().rev() {
        let spot = Spot::Button(b);
        let waiting = armed == Some(b);
        let ink = if waiting { c.strong } else { mix(c.subtle, c.strong, ui.motion.hover(spot, now)) };
        let l = cx.layout(if waiting { b.confirm_label() } else { b.label() }, &cx.sans(L::TEXT, ink));
        let w = L::FOOT_ICON + L::FOOT_ICON_GAP + l.width();
        let x = right - w;
        let icon = match b {
            Button::Suspend => &icons.suspend,
            Button::Reboot => &icons.reboot,
            Button::PowerOff => &icons.power_off,
        };
        p.icon(icon, x, cy - L::FOOT_ICON / 2.0, L::FOOT_ICON, ink);
        p.text(&l, x + L::FOOT_ICON + L::FOOT_ICON_GAP, text_top);
        hits.push((spot, hit(x, w, cy)));
        right = x - L::FOOT_GAP;
    }

    // ── facts, left to right; the track gives way ────────────────────────────
    let quiet = cx.sans(L::TEXT, c.subtle);
    let count = ui.notifications.filter(|n| *n > 0).map(|n| {
        let s = if n == 1 { "1 notification".to_string() } else { format!("{n} notifications") };
        cx.layout(&s, &quiet)
    });
    let battery = ui.battery.map(|b| cx.layout(&format!("{b}%"), &quiet));
    let after = count.as_ref().map_or(0.0, |l| L::FOOT_GAP + l.width())
        + battery.as_ref().map_or(0.0, |l| L::FOOT_GAP + L::BATTERY_ICON + L::BATTERY_GAP + l.width());

    let mut x = L::EDGE_X;
    if let Some(media) = &ui.media {
        let ink = mix(c.subtle, c.strong, ui.motion.hover(Spot::Media, now));
        p.icon(if media.playing { &icons.pause } else { &icons.play }, x, cy - L::FOOT_ICON / 2.0, L::FOOT_ICON, ink);
        hits.push((Spot::Media, hit(x, L::FOOT_ICON, cy)));
        x += L::FOOT_ICON + L::TRACK_GAP;
        let room = (right - after - x).clamp(0.0, L::TRACK_MAX);
        let l = cx.fit(&media.line(), &quiet, room);
        p.text(&l, x, text_top);
        x += l.width() + L::FOOT_GAP;
    }
    if let Some(l) = &count {
        p.text(l, x, text_top);
        x += l.width() + L::FOOT_GAP;
    }
    if let Some(l) = &battery {
        p.icon(&icons.battery, x, cy - L::BATTERY_ICON / 2.0, L::BATTERY_ICON, c.subtle);
        p.text(l, x + L::BATTERY_ICON + L::BATTERY_GAP, text_top);
    }
    hits
}
