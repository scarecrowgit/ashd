//! The old look (theme `ash`), as commit `08ac11d` drew it: its numbers are that commit's.

use ashd_tokens::Tokens;
use image::RgbaImage;

use super::{Fullscreen, Keyboard, Motion, Probes, Scratch, ScratchItem};
use crate::check::{Layout, Mark, Report, hex, px, rgb, run_len};

/// The widest the bar's status block gets.
const STATUS_W: i32 = 560;

pub const PROBES: Probes = Probes {
    fullscreen: Fullscreen {
        // Scroll | Canvas, or the one "Fullscreen" segment
        modes: (1680, 1040, 172, 34),
        desk: (0, 64, 64, 56),
        entry: (0, 126, 64, 34),
        desk_marker: (0, 64, 4, 56),
        entry_marker: (0, 126, 4, 34),
        osd: (820, 950, 280, 70),
        strip_end: Some((1680, 8, 240, 30)),
    },
    motion: Motion {
        dnd: (497, 826),
        dnd_box: (465, 808, 64, 36),
        dock_row: (600, 1036, 500, 44),
        marker_x: 1,
        hovers: &[
            ("dock launcher button", &[], (680, 1057)),
            ("bar Canvas segment", &[], (1805, 1057)),
            ("bar power button", &[], (1893, 1057)),
            ("rail workspace 02", &[], (31, 149)),
            ("quick-settings tile", &["quick-settings", "--open"], (415, 720)),
        ],
        hover_px: 150,
        // the dot over the bell (x 517, y 1044, 6×6), clear of the shadow of a toast standing on the bar
        unread: (500, 1040, 40, 14),
        unread_leaves: true,
        launcher: (640, 170, 640, 480),
        list: (650, 236, 620, 370),
        head: (650, 181, 620, 52),
        rows: [(900, 392), (900, 260)],
        mode_mark: (677, 206),
        osd: (820, 950, 280, 70),
        // the strip header's right end (`‹ ›` and the key hint); empty on a canvas
        mode: (1680, 8, 240, 30),
        mode_px: 150,
        minimap: (1640, 780, 270, 245),
        minimap_fold: Some([(1680, 807), (1856, 1006)]),
    },
    scratch: Scratch { item: ScratchItem::Cards { top: 60 } },
    keyboard: Keyboard { settings: &[("main", 6), ("ethernet", 6), ("wifi", 6), ("bluetooth", 6), ("night", 6), ("battery", 3)], theme_arrows: false },
};

/// Rail, bar and scratchpad in `surface` with a border towards the page, the status block with one
/// on its right, an accent bar at the current workspace.
pub fn check_frame(img: &RgbaImage, lay: &Layout, t: &Tokens, scratch: bool) -> Report {
    let mut r = Report::default();
    let c = &t.colors;
    let (bg, surface, line, frame, accent) = (rgb(c.bg), rgb(c.surface), rgb(c.line), rgb(c.frame), rgb(c.accent));
    let borders = [("line", line), ("frame", frame)];

    r.eq("image size", format!("{}x{}", lay.w, lay.h), format!("{}x{}", img.width(), img.height()));

    let (rail, bar, sc) = (lay.rail, lay.bar, lay.scratch);
    let ys = rail.y + rail.h * 80 / 100; // empty lower part of the rail / scratchpad
    let bx = bar.x + bar.w * 62 / 100; // right of the dock, left of the bar's right group

    r.pixel("main area = bg", img, lay.w / 2, lay.h / 2, &[("bg", bg)]);
    r.pixel("main area right of rail = bg", img, rail.x + rail.w, ys, &[("bg", bg)]);

    // rail
    r.pixel("rail fill = surface", img, rail.x + 2, ys, &[("surface", surface)]);
    r.pixel("rail fill beside border = surface", img, rail.x + rail.w - 2, ys, &[("surface", surface)]);
    r.pixel("rail right border", img, rail.x + rail.w - 1, ys, &borders);
    r.eq(format!("rail width measured on row {ys}"), rail.w, run_len(img, rail.x, ys, 1, 0, bg));

    // bar, right of the dock
    r.pixel("bar fill = surface", img, bx, bar.y + 3, &[("surface", surface)]);
    r.pixel("bar top border", img, bx, bar.y, &borders);
    r.pixel("above the bar = bg", img, bx, bar.y - 1, &[("bg", bg)]);
    r.eq(format!("bar height measured on column {bx}"), bar.h, run_len(img, bx, bar.y + bar.h - 1, 0, -1, bg));

    // the status block hugs its content; its right border is the separator to the dock (read above
    // the 22 px separators in it)
    let row = bar.y + 3;
    let edge = (bar.x + 1..bar.x + bar.w).find(|&x| px(img, x, row).is_some_and(|p| p == line || p == frame));
    let width = edge.map_or(-1, |x| x - bar.x + 1);
    r.push("status width measured (content width, at most 560)", width > 1 && width <= STATUS_W, format!("<= {STATUS_W}"), width.to_string());
    let edge = bar.x + width.max(2) - 1;
    r.pixel("status fill beside border = surface", img, edge - 1, row, &[("surface", surface)]);
    r.pixel("status right border", img, edge, row, &borders);

    if scratch {
        r.pixel("scratchpad fill = surface", img, sc.x + sc.w / 2, ys, &[("surface", surface)]);
        r.pixel("scratchpad left border", img, sc.x, ys, &borders);
        r.pixel("left of scratchpad = bg", img, sc.x - 1, ys, &[("bg", bg)]);
        r.eq(format!("scratchpad width measured on row {ys}"), sc.w, run_len(img, sc.x + sc.w - 1, ys, -1, 0, bg));
    } else {
        r.pixel("hidden scratchpad area = bg", img, sc.x + sc.w / 2, ys, &[("bg", bg)]);
        r.pixel("right screen edge = bg", img, lay.w - lay.gap - 1, ys, &[("bg", bg)]);
    }

    // the current workspace (the first one here): an accent bar somewhere in the rail above the bar
    let lit: Vec<(i32, i32)> = (rail.y..bar.y)
        .flat_map(|y| (rail.x..rail.x + rail.w).map(move |x| (x, y)))
        .filter(|&(x, y)| px(img, x, y) == Some(accent))
        .collect();
    let ok = lit.len() >= 8;
    if ok {
        let (x, y) = lit[lit.len() / 2];
        r.marks.push(Mark { x, y, ok });
    }
    r.push(
        "accent (active workspace) in the rail",
        ok,
        format!("accent {} on >= 8 px", hex(accent)),
        match (lit.first(), lit.last()) {
            (Some(a), Some(b)) => format!("{} px from {a:?} to {b:?}", lit.len()),
            _ => "no accent pixel".into(),
        },
    );
    r
}
