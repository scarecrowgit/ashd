//! Where things stand on the screen in each of the shell's two designs (`tokens.json`,
//! `shape.design`): what the commands that look at pixels aim at. The drivers (session, pointer,
//! screenshots, bursts) are one copy; positions, sizes and the few steps that only one design has
//! are in a [`Probes`] value per design, read with [`of`].
//!
//! All numbers are pixels of a 1920×1080 output, `(x, y, width, height)`.
//!
//! The dock's numbers are with its commands (`dock.rs`, `dockmenu.rs`, `dockpreview.rs`).

use ashd_tokens::{Design, ThemeName};

pub mod classic;
pub mod lumen;

pub type Rect = (u32, u32, u32, u32);

pub struct Probes {
    pub fullscreen: Fullscreen,
    pub motion: Motion,
    pub scratch: Scratch,
    pub keyboard: Keyboard,
}

/// `cargo xtask fullscreen`.
pub struct Fullscreen {
    /// The bar end's mode control: strip | canvas, or what stands there over a fullscreen window.
    pub modes: Rect,
    /// The first desk's entry in the rail, and the fullscreen window's right under it.
    pub desk: Rect,
    pub entry: Rect,
    /// Where the accent mark of the current one stands in each.
    pub desk_marker: Rect,
    pub entry_marker: Rect,
    /// The OSD with the bar out of sight.
    pub osd: Rect,
    /// The strip header's right end: nothing of it may be drawn over the window.
    pub strip_end: Option<Rect>,
}

/// A control under the pointer: what it is, what opens the panel it is in, its middle.
pub type Hover = (&'static str, &'static [&'static str], (i32, i32));

/// `cargo xtask motion`.
pub struct Motion {
    /// The do-not-disturb switch of the notification centre: where to click, what to look at.
    pub dnd: (i32, i32),
    pub dnd_box: Rect,
    /// The dock's buttons.
    pub dock_row: Rect,
    /// The pixel column of the rail where the current workspace's accent mark is.
    pub marker_x: u32,
    pub hovers: &'static [Hover],
    /// How many pixels make a frame of a hover's fade one between its ends.
    pub hover_px: usize,
    /// The status block's part that shows unread notifications, clear of a toast's shadow.
    pub unread: Rect,
    /// The mark of unread notifications has a motion of its own when it goes.
    pub unread_leaves: bool,
    /// The launcher's card, its list, its input row.
    pub launcher: Rect,
    pub list: Rect,
    pub head: Rect,
    /// A row further down the emoji list and one at its top; the mark of the launcher's mode.
    pub rows: [(i32, i32); 2],
    pub mode_mark: (i32, i32),
    pub osd: Rect,
    /// What shows whether the workspace is a strip or a canvas; how many pixels make a frame.
    pub mode: Rect,
    pub mode_px: usize,
    pub minimap: Rect,
    /// The minimap's header, a click on which collapses the card, and the chip that is left.
    pub minimap_fold: Option<[(i32, i32); 2]>,
}

/// `cargo xtask scratch-dnd`.
pub struct Scratch {
    /// How a hidden window is shown in the panel.
    pub item: ScratchItem,
}

pub enum ScratchItem {
    /// Rows of one height from `top` down, a title in each.
    Rows { top: i32, height: i32 },
    /// Cards in `surface-2` below `top` (the search field).
    Cards { top: i32 },
}

/// `cargo xtask keyboard`.
pub struct Keyboard {
    /// The views of quick settings (`ASHD_QS_VIEW`) and how many stops of the Tab key to press in each.
    pub settings: &'static [(&'static str, usize)],
    /// The theme row of quick settings is a pick that the arrow keys move; else it has a swatch per
    /// theme that is pressed.
    pub theme_arrows: bool,
}

/// The probes of `theme`'s design.
pub fn of(theme: ThemeName) -> &'static Probes {
    match theme.design() {
        Design::Classic => &classic::PROBES,
        Design::Lumen => &lumen::PROBES,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_on_the_screen() {
        for (name, p) in [("classic", &classic::PROBES), ("lumen", &lumen::PROBES)] {
            let (f, m) = (&p.fullscreen, &p.motion);
            let boxes = [
                f.modes, f.desk, f.entry, f.desk_marker, f.entry_marker, f.osd, m.dnd_box, m.dock_row, m.unread, m.launcher, m.list, m.head,
                m.osd, m.mode, m.minimap,
            ];
            for (x, y, w, h) in boxes.into_iter().chain(f.strip_end) {
                assert!(w > 0 && h > 0 && x + w <= 1920 && y + h <= 1080, "{name}: {:?}", (x, y, w, h));
            }
            let inside = |(x, y): (i32, i32), (rx, ry, rw, rh): Rect| x >= rx as i32 && y >= ry as i32 && x < (rx + rw) as i32 && y < (ry + rh) as i32;
            assert!(inside(m.dnd, m.dnd_box) && inside(m.mode_mark, m.head), "{name}");
            assert!(m.rows.iter().all(|r| inside(*r, m.list)), "{name}");
            assert!(m.minimap_fold.iter().flatten().all(|c| inside(*c, m.minimap)), "{name}");
        }
    }
}
