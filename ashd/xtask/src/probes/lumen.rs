//! The Lumen design (kit/mock).

use ashd_tokens::{Tokens, metrics};
use image::RgbaImage;

use super::{Fullscreen, Keyboard, Motion, Probes, Scratch, ScratchItem};
use crate::check::{Layout, Mark, Rect, Report, hex, px, rgb, run_len};

pub const PROBES: Probes = Probes {
    fullscreen: Fullscreen {
        // strip | canvas, or the one that leaves fullscreen, with nothing hidden in the scratchpad:
        // 70 px that end 106 from the right edge
        modes: (1740, 1038, 78, 34),
        // under the prism (Rail.png)
        desk: (0, 72, 64, 44),
        entry: (0, 116, 64, 34),
        // the tick on the rail's hairline
        desk_marker: (60, 72, 4, 44),
        entry_marker: (60, 116, 4, 34),
        // 12 px from the lower edge: the bar is out of sight there
        osd: (810, 1012, 300, 56),
        strip_end: None,
    },
    motion: Motion {
        // at the bottom of the notification centre
        dnd: (437, 986),
        dnd_box: (415, 970, 44, 32),
        // (the dock is centred and 42 px per app wide: this holds 13)
        dock_row: (640, 1036, 640, 44),
        marker_x: 62,
        hovers: &[
            ("bar canvas button", &[], (1796, 1054)),
            ("bar power button", &[], (1892, 1054)),
            ("rail workspace 2", &[], (31, 138)),
            ("quick settings Bluetooth row", &["quick-settings", "--open"], (160, 695)),
        ],
        // a thin 18 px glyph has about 100
        hover_px: 40,
        unread: (80, 1036, 540, 44),
        unread_leaves: false,
        launcher: (620, 212, 680, 480),
        list: (621, 273, 678, 370),
        head: (621, 213, 678, 59),
        rows: [(900, 391), (900, 303)],
        mode_mark: (650, 242),
        osd: (800, 950, 320, 80),
        // the bar's mode buttons and what stands left of them (the column map, on a strip only)
        mode: (1600, 1030, 220, 50),
        mode_px: 12,
        // 224×126 and the line under it
        minimap: (1684, 868, 224, 148),
        minimap_fold: None,
    },
    // Scratchpad: header 56, the section's hairline and 14 px, its name 28, rows of 44
    scratch: Scratch { item: ScratchItem::Rows { top: 56 + 1 + 14 + 28, height: 44 } },
    keyboard: Keyboard {
        settings: &[("main", 12), ("ethernet", 4), ("wifi", 5), ("bluetooth", 7), ("battery", 3), ("night", 5), ("sound", 3)],
        theme_arrows: true,
    },
};

/// Rail, bar and scratchpad as dark as the page (`bg`): what tells them apart is their hairline; the
/// clock's cell continues the rail's; the tick of the current workspace stands on it (Main.png,
/// Rail.png, Bar.png).
pub fn check_frame(img: &RgbaImage, lay: &Layout, t: &Tokens, scratch: bool) -> Report {
    let mut r = Report::default();
    let c = &t.colors;
    let (bg, line, light) = (rgb(c.bg), rgb(c.line), rgb(c.accent));

    r.eq("image size", format!("{}x{}", lay.w, lay.h), format!("{}x{}", img.width(), img.height()));

    let (rail, bar, sc) = (lay.rail, lay.bar, lay.scratch);
    let ys = rail.y + rail.h * 85 / 100; // empty lower part of the rail / scratchpad
    let bx = bar.x + bar.w * 70 / 100; // right of the dock, left of the bar's end group

    r.pixel("main area = bg", img, lay.w / 2, lay.h / 2, &[("bg", bg)]);
    r.pixel("main area right of rail = bg", img, rail.x + rail.w, ys, &[("bg", bg)]);

    // rail and bar: `bg` up to a hairline
    r.pixel("rail fill = bg", img, rail.x + 2, ys, &[("bg", bg)]);
    r.pixel("rail fill beside the hairline = bg", img, rail.x + rail.w - 2, ys, &[("bg", bg)]);
    r.eq(format!("rail width up to its hairline on row {ys}"), rail.w, run_len(img, rail.x, ys, 1, 0, line) + 1);
    r.pixel("bar fill = bg", img, bx, bar.y + 3, &[("bg", bg)]);
    r.pixel("above the bar = bg", img, bx, bar.y - 1, &[("bg", bg)]);
    r.eq(format!("bar height up to its hairline on column {bx}"), bar.h, run_len(img, bx, bar.y + bar.h - 1, 0, -1, line) + 1);

    // the clock's cell: its hairline goes on where the rail's ends
    let edge = rail.x + rail.w - 1;
    let gap = (bar.y..bar.y + bar.h).find(|&y| px(img, edge, y) != Some(line));
    r.marks.push(Mark { x: edge, y: gap.unwrap_or(bar.y + bar.h / 2), ok: gap.is_none() });
    r.push(
        format!("the clock's hairline continues the rail's at x {edge}"),
        gap.is_none(),
        format!("line {} from {} to {}", hex(line), bar.y, bar.y + bar.h - 1),
        gap.map_or("line".into(), |y| format!("{} at y {y}", px(img, edge, y).map_or("nothing".into(), hex))),
    );

    // scratchpad
    if scratch {
        r.pixel("scratchpad fill = bg", img, sc.x + sc.w / 2, ys, &[("bg", bg)]);
        // Its left edge carries the hairline, or the lit frame while it has the keyboard (as here): in
        // Lumen a colour of the spectrum, half a pixel outside and with a glow around it.
        let mid = sc.x + sc.w / 2;
        let mut edge = mid;
        while px(img, edge, ys) == Some(bg) {
            edge -= 1;
        }
        r.marks.push(Mark { x: edge, y: ys, ok: edge == sc.x });
        r.push(format!("scratchpad left edge on row {ys}"), edge == sc.x, format!("bg up to x {}", sc.x), format!("something else at x {edge}"));
        r.pixel("clear of the scratchpad's glow = bg", img, sc.x - metrics::light::GLOW_REACH as i32 - 6, ys, &[("bg", bg)]);
    } else {
        r.pixel("hidden scratchpad area = bg", img, sc.x + sc.w / 2, ys, &[("bg", bg)]);
        r.pixel("no scratchpad border while hidden", img, sc.x, ys, &[("bg", bg)]);
        r.pixel("right screen edge = bg", img, lay.w - lay.gap - 1, ys, &[("bg", bg)]);
    }

    // the tick of the current workspace (the first one here), and no other on the rail's hairline
    let tick = tick_box(lay);
    let lit = |x: i32, y: i32| px(img, x, y) == Some(light);
    let inside = (tick.y..tick.y + tick.h).flat_map(|y| (tick.x..tick.x + tick.w).map(move |x| (x, y))).filter(|&(x, y)| lit(x, y)).count() as i32;
    let on_edge = (rail.y..rail.y + rail.h).filter(|&y| lit(edge, y)).count() as i32;
    let ok = inside == tick.w * tick.h && on_edge == tick.h;
    r.marks.push(Mark { x: tick.x, y: tick.y + tick.h / 2, ok });
    r.push(
        "tick of the current workspace on the rail's hairline",
        ok,
        format!("{} filling {}x{} at ({},{})", hex(light), tick.w, tick.h, tick.x, tick.y),
        format!("{inside} px in the box, {on_edge} on the hairline"),
    );
    r
}

/// Where the tick stands while the first workspace is the current one: 2×20 over the hairline,
/// in the middle of the cell under the prism (Rail.png: y 84 for workspace 1).
fn tick_box(lay: &Layout) -> Rect {
    use metrics::{bar, light};
    let (w, h) = (light::TICK_W as i32, bar::RAIL_TICK_H as i32);
    Rect { x: lay.rail.x + lay.rail.w - w, y: lay.rail.y + (bar::PRISM_H + (bar::WORKSPACE_H - bar::RAIL_TICK_H) / 2.0) as i32, w, h }
}
