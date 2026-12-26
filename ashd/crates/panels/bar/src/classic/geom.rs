//! Bar geometry measured on desk-05 (bottom bar, l.1589–1772), det-12 (network button
//! states) and det-13 (session button). Theme-dependent sizes come from the theme.

/// Status block: `padding: 0 14px; gap: 12px` (l.1591).
pub const PAD_X: f32 = 14.0;
pub const GAP: f32 = 12.0;
/// Clock: mono 16/500, line-height 1.1; date: mono 9.5 caps (l.1593–1594).
pub const CLOCK_SIZE: f32 = 16.0;
pub const DATE_SIZE: f32 = 9.5;
pub const CLOCK_LINE: f32 = 1.1;
/// Separators: 1×22 `line` (l.1596).
pub const SEP_H: f32 = 22.0;
/// Meter groups: gap 6, caption mono 10, meter 34×4, value mono 10.5 (l.1598–1604).
pub const METER_GAP: f32 = 6.0;
pub const CAPTION_SIZE: f32 = 10.0;
pub const VALUE_SIZE: f32 = 10.5;
pub const METER_W: f32 = 34.0;
/// Status glyphs are 14 (l.1617); icon ↔ value gap 5 (volume) / 6 (network, det-12).
pub const STATUS_ICON: f32 = 14.0;
pub const ICON_GAP: f32 = 5.0;
pub const NET_GAP: f32 = 6.0;
/// The network/volume control: 30 high, padding 0 8 (det-12 l.79).
pub const CONTROL_H: f32 = 30.0;
pub const CONTROL_PAD_X: f32 = 8.0;
/// Open-popup marker: 2px accent underline (det-12 `inset 0 -2px 0 accent`).
pub const UNDERLINE_H: f32 = 2.0;
/// "no internet" warn dot: 6×6 at right −3, top −2 of the glyph (det-12).
pub const NET_DOT: f32 = 6.0;
/// Keyboard layout chip: 22 high, padding 0 7, mono 10.5/500, accent border (l.1646).
pub const CHIP_H: f32 = 22.0;
pub const CHIP_PAD_X: f32 = 7.0;
/// Bell: 26×26, 15px glyph, unread dot 6×6 at top 3 right 3 (l.1647–1654).
pub const BELL: f32 = 26.0;
pub const BELL_ICON: f32 = 15.0;
pub const BELL_DOT: f32 = 6.0;
pub const BELL_DOT_INSET: f32 = 3.0;

/// Gap between the now-playing control and the bell at row gap `gap`. Both are glyphs in
/// invisible boxes, so at the row's gap the two glyphs stood 21 px apart while the chip's
/// border stood 14 px from the note: the bell's own inset is taken out of the gap, and the
/// note sits as far from the bell glyph as from the chip.
pub fn media_bell_gap(gap: f32) -> f32 {
    (gap - (BELL - BELL_ICON) / 2.0).max(0.0)
}

/// Bar end (l.1745–1770): right 14, gap 14; label group gap 10 (index mono 11, name /
/// mode mono 10.5); segmented: padding 2, gap 2, 1px line border, segments 28 high,
/// padding 0 10, gap 6, 14px glyph, sans 12/500.
pub const END_GAP: f32 = 14.0;
pub const END_LABEL_GAP: f32 = 10.0;
pub const END_INDEX_SIZE: f32 = 11.0;
pub const SEG_PAD: f32 = 2.0;
pub const SEG_H: f32 = 28.0;
pub const SEG_PAD_X: f32 = 10.0;
pub const SEG_ICON_GAP: f32 = 6.0;
pub const SEG_ICON: f32 = 14.0;
pub const SEG_TEXT: f32 = 12.0;
/// Session button: 32×32, 15px power glyph (det-13 l.284).
pub const SESSION: f32 = 32.0;
pub const SESSION_ICON: f32 = 15.0;

/// Now-playing control (not in the mockups): a 24 high box, 14px music glyph, title (mono
/// value size) after a 6px gap, at most 120 and at least 40 wide, otherwise glyph only. One
/// wheel notch is a multiple of 120 in the `Scroll` unit; a touchpad needs
/// [`NOW_PLAYING_SCROLL_PIXELS`] of travel per notch.
pub const NOW_PLAYING_BOX: f32 = 24.0;
pub const NOW_PLAYING_ICON: f32 = STATUS_ICON;
pub const NOW_PLAYING_TITLE_GAP: f32 = 6.0;
pub const NOW_PLAYING_TITLE_MIN: f32 = 40.0;
pub const NOW_PLAYING_TITLE_MAX: f32 = 120.0;
pub const NOW_PLAYING_SCROLL_PIXELS: f32 = 40.0;
/// The VPN name in the network control is cut at this width (a long name used to eat the
/// whole status pill).
pub const VPN_LABEL_MAX: f32 = 64.0;
/// A VPN label narrower than this many characters is left out (the shield alone says it):
/// a lone ellipsis next to the shield is worse than nothing.
pub const VPN_LABEL_MIN_CHARS: usize = 3;

/// The width the VPN label may take with `room` px left in the status block (what the
/// now-playing control leaves): `None` when fewer than [`VPN_LABEL_MIN_CHARS`] characters of the label font fit.
pub fn vpn_label_width(room: f32) -> Option<f32> {
    let min = slot_w(VPN_LABEL_MIN_CHARS, CAPTION_SIZE);
    (room >= min).then(|| room.min(VPN_LABEL_MAX))
}

// ── fixed slots for the numeric readouts ─────────────────────────────────────────────────

/// Advance of a monospace glyph in em (JetBrains Mono, the shell's mono font; every mono
/// face the themes name is 0.6 em).
pub const MONO_ADVANCE: f32 = 0.6;
/// Widest text of each numeric readout: `100%`, `99.9G`, `150` / `mute`, `100%`. Cpu and
/// mem sit in slots this wide; the volume and the battery percent hug their text (they
/// change rarely: what follows moves by a character when they gain or lose a digit), and
/// these are only the widest case the fit ladder must still place.
pub const CPU_CHARS: usize = 4;
pub const MEM_CHARS: usize = 5;
#[cfg(test)]
pub const VOLUME_CHARS: usize = 4;
#[cfg(test)]
pub const BATTERY_CHARS: usize = 4;
/// The draw next to the battery changes every few seconds, so it gets a box of its common
/// width: `format_watts` gives `6.8W` below 10 W and `12W` from there (`100W` only past
/// 99.5 W), so 4 characters. A 3-character draw is centred in it: half a character on each
/// side, never more than one in all, and the control does not twitch when the draw crosses
/// 10 W.
pub const WATTS_CHARS: usize = 4;

/// Width of `chars` mono characters of a value ([`VALUE_SIZE`]), as laid out (not rounded).
pub fn text_w(chars: usize) -> f32 {
    chars as f32 * VALUE_SIZE * MONO_ADVANCE
}

/// The volume group: speaker glyph, [`ICON_GAP`], the value (`45`, `100`, `mute`).
pub fn volume_width(chars: usize) -> f32 {
    STATUS_ICON + ICON_GAP + text_w(chars)
}

/// Width of the battery indicator with a percent of `percent_chars` (`9%`, `91%`, `100%`).
/// It is the third group of the network + volume control (LT-Desktop: one button "Wi-Fi,
/// volume, battery"), [`GAP`] after the volume like the volume after the network: the 14 px
/// status glyph from the icon set (`Icon::battery`, the bolt in place of the fill on the
/// charger), [`ICON_GAP`], the percent, [`ICON_GAP`], the watts in their
/// [`WATTS_CHARS`] box.
/// `percent_chars` 0: the percent was given up ([`fit_row`]), the glyph stays.
pub fn battery_width(percent_chars: usize, watts: bool) -> f32 {
    let mut w = STATUS_ICON;
    if percent_chars > 0 {
        w += ICON_GAP + text_w(percent_chars);
    }
    if watts {
        w += ICON_GAP + text_w(WATTS_CHARS);
    }
    w
}

/// The longest text the network glyph can carry in the bar (`no net`; `off`, `…`, a speed
/// `2.5G` / `100M` are shorter).
#[cfg(test)]
pub const NET_TEXT_CHARS: usize = 6;

/// The gap between the groups of the network + volume control at row gap `gap`: the row's
/// own, but never under 8 px, so the groups (glyph, [`ICON_GAP`], text) still read as groups
/// when the row tightens to 6.
pub fn control_gap(gap: f32) -> f32 {
    gap.max(8.0)
}

/// Width of a slot for `chars` mono characters at `size`. Values are right-aligned in it,
/// so a digit appearing or disappearing never moves what is next to it.
pub fn slot_w(chars: usize, size: f32) -> f32 {
    (chars as f32 * size * MONO_ADVANCE).ceil()
}

/// Width of a meter group (caption, meter, value slot of `chars`): what [`row_width`]
/// counts for cpu and mem.
pub fn meter_width(chars: usize) -> f32 {
    slot_w(3, CAPTION_SIZE) + METER_GAP + METER_W + METER_GAP + slot_w(chars, VALUE_SIZE)
}

/// The flip slot (board "Status bar — flip slot"): exactly the cpu and mem groups and the
/// row gap between them. The Bluetooth face is drawn inside it and never widens it, so
/// [`row_width`] does not know the slot exists.
pub fn flip_slot_w(gap: f32) -> f32 {
    meter_width(CPU_CHARS) + gap + meter_width(MEM_CHARS)
}

/// The flip slot's 2-dot pager: 3 × 3 dots 4 apart, centred in the row gap right of the
/// slot (the slot has no padding of its own to keep it in). The 1 px progress line sits
/// this far above the slot's bottom.
pub const PAGER_DOT: f32 = 3.0;
pub const PAGER_GAP: f32 = 4.0;
pub const FLIP_LINE_BOTTOM: f32 = 6.0;

/// Where the pager's left edge sits right of the slot's right edge at row gap `gap`.
pub fn pager_offset(gap: f32) -> f32 {
    ((gap - PAGER_DOT) / 2.0).floor().max(0.0)
}

/// What a status row can contain, for [`row_width`] / [`row_gap`].
#[derive(Clone, Copy, Debug)]
pub struct Parts {
    /// The battery, with the characters of its percent (`91%`: 3).
    pub battery: Option<usize>,
    /// The volume group, with the characters of its value (`45`: 2); `None`: no sink.
    pub volume: Option<usize>,
    /// The draw in watts next to the battery.
    pub watts: bool,
    /// Characters of the network text (`2.5G`, `no net`) next to the glyph, if any.
    pub net_text: Option<usize>,
    /// The VPN shield, and the width its label gets.
    pub vpn_label: Option<f32>,
    /// The now-playing control, at least the width given (its glyph); `None`: no player.
    pub media: Option<f32>,
}

/// The gaps a row may use, widest first. The last step (5) exists for the laptop row: with
/// the battery inside the network + volume control, a network text (`no net`) and the
/// watts only fit [`BLOCK_MAX_W`] at 5; the control keeps its own [`control_gap`].
const GAPS: [f32; 4] = [GAP, 8.0, 6.0, 5.0];

/// Left padding of the row: the clock text sits at `PAD_X` (mockup l.1591) counting its own
/// 4 px. The right side is the row's own gap: the bell's box is as far from the block's
/// border as from the layout chip (the mockup has 12 / 14).
pub const PAD_LEFT: f32 = PAD_X - 4.0;

/// Width of the status row for `parts` with `gap` between items: cpu and mem at their widest
/// value, the volume and the battery as long as `parts` says, the layout chip and the bell
/// present.
pub fn row_width(parts: Parts, gap: f32) -> f32 {
    let value = |chars: usize| slot_w(chars, VALUE_SIZE);
    // clock: 4 px padding each side, `14:51` at 16 px; the date line is narrower or equal
    let clock = 2.0 * 4.0 + slot_w(5, CLOCK_SIZE).max(slot_w(10, DATE_SIZE));
    let meter = |chars: usize| slot_w(3, CAPTION_SIZE) + METER_GAP + METER_W + METER_GAP + value(chars);
    // network: glyph, text, shield + label; then the volume glyph and value
    let mut net = STATUS_ICON;
    if let Some(chars) = parts.net_text {
        net += NET_GAP + text_w(chars);
    }
    if let Some(label) = parts.vpn_label {
        net += NET_GAP + VPN_ICON + VPN_GAP + label;
    }
    // ... the volume and the battery, inside the same control at the control's gap
    let inner = control_gap(gap);
    let volume = parts.volume.map_or(0.0, |chars| inner + volume_width(chars));
    let battery = parts.battery.map_or(0.0, |chars| inner + battery_width(chars, parts.watts));
    let netvol = 2.0 * CONTROL_PAD_X + net + volume + battery;
    let chip = CHIP_H.max(2.0 * CHIP_PAD_X + 2.0 + value(2));
    let items: Vec<f32> = [clock, 1.0, meter(CPU_CHARS), meter(MEM_CHARS), 1.0, netvol]
        .into_iter()
        .chain([1.0, chip])
        .chain([BELL])
        .collect();
    // the player and the bell are one item of the row, with their own (tighter) gap
    let media = parts.media.map_or(0.0, |w| w + media_bell_gap(gap));
    PAD_LEFT + gap + items.iter().sum::<f32>() + media + gap * (items.len() as f32 - 1.0)
}

/// Room the now-playing control can take: what is left of [`BLOCK_MAX_W`] once everything
/// else (and the gap the control adds) is placed at `gap`. `parts.media` is ignored.
pub fn media_avail(parts: Parts, gap: f32) -> f32 {
    (BLOCK_MAX_W - row_width(Parts { media: Some(0.0), ..parts }, gap)).max(0.0)
}

/// Does the row still fit `budget` at the tightest gap with the VPN shield (and no label)?
/// When not, the VPN indicator is left out rather than drawn cut in half.
pub fn vpn_fits(parts: Parts, budget: f32) -> bool {
    row_width(Parts { vpn_label: Some(0.0), ..parts }, GAPS[GAPS.len() - 1]) <= budget
}

/// What gives way when the row cannot fit `budget` even at the tightest gap, after the VPN
/// shield ([`vpn_fits`]) and one at a time until it fits: the network text (`off`, `no net`,
/// a speed: the glyph still says it, slashed, with the amber dot, or in quick settings), then
/// the watts (they are also in quick settings), then the battery percent (the glyph keeps
/// the level). The volume and the glyphs never go. Without a player a laptop keeps the
/// watts in every network state; only at the very widest (muted, `100%`, a network text) does
/// the text give way.
pub fn fit_row(mut parts: Parts, budget: f32) -> Parts {
    let fits = |p: Parts| row_width(p, GAPS[GAPS.len() - 1]) <= budget;
    if !fits(parts) {
        parts.net_text = None;
    }
    if !fits(parts) {
        parts.watts = false;
    }
    if !fits(parts) {
        parts.battery = parts.battery.map(|_| 0);
    }
    parts
}

/// The widest gap between the items of the row at which `parts` still fit `budget` (the
/// status block's width); 5 px at the very least.
pub fn row_gap(parts: Parts, budget: f32) -> f32 {
    GAPS.into_iter().find(|g| row_width(parts, *g) <= budget).unwrap_or(GAPS[GAPS.len() - 1])
}

/// Width of the status block at most (`metrics::STATUS_W`) minus its own frame: the block
/// hugs its content and only above this do the shrink rules (gap ladder, network control,
/// VPN shield) apply.
pub const BLOCK_MAX_W: f32 = ashd_tokens::metrics::classic::STATUS_W - 2.0;

/// The VPN shield glyph and its gap to the label.
pub const VPN_ICON: f32 = 12.0;
pub const VPN_GAP: f32 = 4.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// A laptop row: Wi-Fi with the given network text, volume and percent of `vol` / `pct`
    /// characters, the watts on, no VPN, no player.
    fn laptop(net_text: Option<usize>, vol: usize, pct: usize) -> Parts {
        Parts { battery: Some(pct), volume: Some(vol), watts: true, net_text, vpn_label: None, media: None }
    }

    fn placed(parts: Parts) -> (Parts, f32, f32) {
        let parts = fit_row(parts, BLOCK_MAX_W);
        let gap = row_gap(parts, BLOCK_MAX_W);
        (parts, gap, row_width(parts, gap))
    }

    #[test]
    fn slots_fit_their_widest_text() {
        // JetBrains Mono at 10.5 px: 6.3 px per glyph, `99.9G` = 31.5 -> 32
        assert_eq!(slot_w(MEM_CHARS, VALUE_SIZE), 32.0);
        assert_eq!(slot_w(CPU_CHARS, VALUE_SIZE), 26.0);
        for (chars, text) in [(CPU_CHARS, "100%"), (MEM_CHARS, "99.9G"), (VOLUME_CHARS, "mute"), (VOLUME_CHARS, "150"), (BATTERY_CHARS, "100%"), (WATTS_CHARS, "6.2W")] {
            assert!(text.chars().count() <= chars, "{text}");
            assert!(slot_w(chars, VALUE_SIZE) >= text_w(text.chars().count()), "{text}");
        }
        for text in ["no net", "off", "…", "2.5G", "100M"] {
            assert!(text.chars().count() <= NET_TEXT_CHARS, "{text}");
        }
    }

    #[test]
    fn the_live_laptop_row_with_off_keeps_everything() {
        // the user's bar after a suspend: `off`, volume `45`, `86%`, the watts, no player
        let (p, gap, w) = placed(laptop(Some(3), 2, 3));
        assert!(p.watts && p.net_text == Some(3) && p.battery == Some(3), "{p:?}");
        assert_eq!(gap, 6.0);
        assert!(w <= BLOCK_MAX_W);
        // connected (no text): the ladder's middle gap
        let (p, gap, _) = placed(laptop(None, 2, 3));
        assert!(p.watts);
        assert_eq!(gap, 8.0);
    }

    #[test]
    fn without_a_player_the_watts_stay_in_every_network_state() {
        for net in [None, Some(1), Some(3), Some(4), Some(NET_TEXT_CHARS)] {
            // a typical row keeps the network text too
            let (p, _, w) = placed(laptop(net, 2, 3));
            assert!(p.watts && p.net_text == net && p.battery == Some(3), "typical {net:?}: {p:?}");
            assert!(w <= BLOCK_MAX_W, "typical {net:?}: {w}");
            // the widest texts (muted, `100%`) keep the watts and the percent; only a network
            // text of 4 or more characters gives way there (the glyph still says it)
            let (p, _, w) = placed(laptop(net, VOLUME_CHARS, BATTERY_CHARS));
            assert!(p.watts && p.battery == Some(BATTERY_CHARS), "widest {net:?}: {p:?}");
            assert_eq!(p.net_text, net.filter(|&n| n <= 3), "widest {net:?}");
            assert!(w <= BLOCK_MAX_W, "widest {net:?}: {w}");
        }
    }

    #[test]
    fn with_a_player_the_network_text_goes_first_then_the_watts_then_the_percent() {
        let player = |p: Parts| Parts { media: Some(NOW_PLAYING_BOX), ..p };
        // the widest row with a player: the text goes, the watts stay
        let (p, gap, w) = placed(player(laptop(Some(NET_TEXT_CHARS), VOLUME_CHARS, BATTERY_CHARS)));
        assert!(p.net_text.is_none() && p.watts && p.battery == Some(BATTERY_CHARS), "{p:?}");
        assert_eq!(gap, 5.0);
        assert!(w <= BLOCK_MAX_W);
        // the order, one step at a time, against budgets just under each stage
        let full = player(laptop(Some(3), 2, 3));
        let tight = |p: Parts| row_width(p, GAPS[GAPS.len() - 1]);
        let no_text = Parts { net_text: None, ..full };
        let no_watts = Parts { watts: false, ..no_text };
        let no_percent = Parts { battery: Some(0), ..no_watts };
        assert_eq!(fit_row(full, tight(full)).net_text, Some(3), "everything fits: nothing goes");
        let p = fit_row(full, tight(no_text));
        assert!(p.net_text.is_none() && p.watts && p.battery == Some(3), "{p:?}");
        let p = fit_row(full, tight(no_watts));
        assert!(p.net_text.is_none() && !p.watts && p.battery == Some(3), "{p:?}");
        let p = fit_row(full, tight(no_percent));
        assert!(p.net_text.is_none() && !p.watts && p.battery == Some(0), "{p:?}");
        // the glyph alone is what is left of the battery
        assert_eq!(battery_width(0, false), STATUS_ICON);
    }

    #[test]
    fn the_block_hugs_a_typical_row_and_the_player_gets_the_rest() {
        // a desktop on a wire, no battery, no VPN, no player: under the maximum at the full gap
        let desktop = Parts { battery: None, volume: Some(VOLUME_CHARS), watts: false, net_text: Some(2), vpn_label: None, media: None };
        let w = row_width(desktop, GAP);
        assert!(w < BLOCK_MAX_W, "{w}");
        assert_eq!(row_gap(desktop, BLOCK_MAX_W), GAP);
        // the bell follows the chip: no spacer item between them; a player adds itself and the
        // tighter player-to-bell gap, nothing else
        let without = row_width(Parts { media: Some(0.0), ..desktop }, GAP);
        assert_eq!(without - w, media_bell_gap(GAP));
        // the control's room: everything the other items leave, never negative
        let room = media_avail(desktop, 8.0);
        assert!(room >= NOW_PLAYING_BOX, "{room}");
        let all = Parts { battery: Some(BATTERY_CHARS), volume: Some(VOLUME_CHARS), watts: true, net_text: Some(4), vpn_label: Some(0.0), media: None };
        assert_eq!(media_avail(all, 5.0), 0.0);
        // filling the room exactly lands on the maximum
        let full = Parts { media: Some(room), ..desktop };
        assert!((row_width(full, 8.0) - BLOCK_MAX_W).abs() < 0.01);
    }

    #[test]
    fn the_battery_is_a_group_of_the_network_volume_control() {
        // glyph 14, gap 5, `91%` 18.9 (+ gap 5, the watts box 25.2)
        assert!((battery_width(3, false) - 37.9).abs() < 0.01);
        assert!((battery_width(3, true) - 68.1).abs() < 0.01);
        // the volume group has the same rhythm: glyph, ICON_GAP, the text
        assert_eq!(battery_width(2, false), volume_width(2));
        let none = Parts { battery: None, volume: Some(2), watts: false, net_text: None, vpn_label: None, media: None };
        for gap in GAPS {
            // the battery adds the control's gap and itself
            for watts in [false, true] {
                let with = Parts { battery: Some(3), watts, ..none };
                assert!((row_width(with, gap) - row_width(none, gap) - (control_gap(gap) + battery_width(3, watts))).abs() < 0.01, "gap {gap}, watts {watts}");
            }
        }
        // the control's groups follow the row's gap down to 8, never below
        assert_eq!(GAPS.map(control_gap), [12.0, 8.0, 8.0, 8.0]);
    }

    #[test]
    fn texts_hug_their_glyphs_and_the_watts_keep_one_box() {
        // the volume and the percent take what they say: one digit more is one character more
        let base = laptop(None, 2, 3);
        let one = text_w(1);
        assert!((row_width(Parts { volume: Some(3), ..base }, GAP) - row_width(base, GAP) - one).abs() < 0.01);
        assert!((row_width(Parts { battery: Some(4), ..base }, GAP) - row_width(base, GAP) - one).abs() < 0.01);
        assert!((row_width(Parts { battery: Some(2), ..base }, GAP) - row_width(base, GAP) + one).abs() < 0.01);
        // no sink: no volume group at all
        assert!((row_width(base, GAP) - row_width(Parts { volume: None, ..base }, GAP) - (GAP + volume_width(2))).abs() < 0.01);
        // the watts box is format_watts' common width; a shorter draw leaves at most one character
        for w in [3.0_f32, 6.84, 9.5, 9.94, 9.96, 12.0, 45.0, 99.4] {
            let label = format!("{}W", ashd_svc_sysinfo::power::format_watts(w));
            let n = label.chars().count();
            assert!(n <= WATTS_CHARS, "{label}");
            assert!(text_w(WATTS_CHARS) - text_w(n) <= text_w(1) + 0.01, "{label}: more than one character of slack");
        }
    }

    #[test]
    fn the_flip_slot_is_the_cpu_and_mem_groups() {
        assert_eq!((meter_width(CPU_CHARS), meter_width(MEM_CHARS)), (90.0, 96.0));
        assert_eq!((flip_slot_w(12.0), flip_slot_w(8.0), flip_slot_w(6.0)), (198.0, 194.0, 192.0));
        for gap in GAPS {
            // the pager fits in the gap after the slot, before the separator
            assert!(pager_offset(gap) + PAGER_DOT <= gap, "{gap}");
        }
    }

    #[test]
    fn a_vpn_label_with_no_room_for_three_characters_is_left_out() {
        assert_eq!(vpn_label_width(0.0), None);
        assert_eq!(vpn_label_width(10.0), None, "a lone ellipsis");
        assert_eq!(vpn_label_width(17.9), None);
        assert_eq!(vpn_label_width(18.0), Some(18.0));
        assert_eq!(vpn_label_width(200.0), Some(VPN_LABEL_MAX));
    }

    #[test]
    fn roomy_rows_keep_the_design_gap_and_full_rows_tighten() {
        let budget = BLOCK_MAX_W;
        let bare = Parts { battery: None, volume: None, watts: false, net_text: None, vpn_label: None, media: None };
        assert_eq!(row_gap(bare, budget), GAP);
        assert!(row_width(bare, GAP) <= budget);
        // everything at once (laptop + wire + VPN + a player): the gap goes to the floor
        let all = Parts { battery: Some(BATTERY_CHARS), volume: Some(VOLUME_CHARS), watts: true, net_text: Some(4), vpn_label: Some(0.0), media: Some(NOW_PLAYING_BOX) };
        assert_eq!(row_gap(all, budget), 5.0);
        assert!(row_width(all, 5.0) > budget);
        // ... and then the VPN indicator is dropped instead of drawn cut in half
        assert!(!vpn_fits(all, budget));
        // a desktop on a wire with a VPN and a player keeps the shield
        assert!(vpn_fits(Parts { battery: None, volume: Some(VOLUME_CHARS), watts: false, net_text: Some(4), vpn_label: None, media: Some(NOW_PLAYING_BOX) }, budget));
        // widths are monotonic in the gap
        assert!(row_width(bare, 12.0) > row_width(bare, 8.0));
    }
}
