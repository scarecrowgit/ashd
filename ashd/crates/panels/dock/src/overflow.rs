//! How many buttons the dock may show. The status block and the end group stand on its left and
//! right and draw themselves smaller when it leaves them less room, down to a least width each;
//! what does not fit between those goes behind one last button (the rest, [`crate::menu`]).
//!
//! The least widths are not known beforehand (a battery, a player, the number of columns change
//! them), so they are learnt from what the bar measured ([`BarFit`]): a neighbour that is narrower
//! than thought can be that narrow, and one that still collides when nothing changes any more is
//! as narrow as it gets.

use ashd_shell_core::frame::BarFit;
use ashd_tokens::metrics::bar::{DOCK_BUTTON_W, DOCK_ROOM};

/// Frames in a row with the same collision before it counts: the neighbours answer a wider dock
/// one or two frames later.
const SETTLED: u8 = 4;

/// So much of the gap beside the dock may be missing without a collision: the end group's map
/// takes exactly what is left, rounded up. (Were that a collision, a narrower dock would only give
/// the map more to fill, and so on.)
const SLACK: f32 = 4.;

/// The least widths of the dock's neighbours, as far as they are known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sides {
    status: f32,
    end: f32,
    /// The bar's width they were learnt at.
    width: f32,
    /// The collision last seen and for how many frames.
    seen: (BarFit, u8),
}

impl Default for Sides {
    /// Before the first measurement: about what both take in their smallest forms.
    fn default() -> Self {
        Self { status: 320., end: 260., width: 0., seen: (BarFit::default(), 0) }
    }
}

impl Sides {
    /// Take in a measurement; `true` while a collision is being watched: look again next frame.
    pub fn learn(&mut self, fit: BarFit) -> bool {
        if fit.width != self.width {
            *self = Self { width: fit.width, ..Self::default() };
        }
        // (0: not laid out yet)
        if fit.status > 0. {
            self.status = self.status.min(fit.status);
        }
        if fit.end > 0. {
            self.end = self.end.min(fit.end);
        }
        if fit.status + fit.dock + fit.end + 2. * DOCK_ROOM <= fit.width + SLACK {
            self.seen.1 = 0;
            return false;
        }
        self.seen = if self.seen.0 == fit { (fit, self.seen.1 + 1) } else { (fit, 1) };
        if self.seen.1 < SETTLED {
            return true;
        }
        // The status block keeps to the room beside a centred dock when it can.
        if fit.status > fit.room() {
            self.status = fit.status;
        }
        self.end = fit.end;
        self.seen.1 = 0;
        false
    }

    /// The widest dock that collides with neither. The status block grows to the room beside a
    /// centred dock, so the end group must get by with as much; where the block cannot be that
    /// narrow the dock stands right after it (`ashd_shell_core::frame::dock_left`).
    pub fn room(&self) -> f32 {
        (self.width - 2. * DOCK_ROOM - self.end - self.status.max(self.end)).max(0.)
    }

    /// How many of `n` apps have a button of their own; fewer than `n` leave one place for the
    /// button of the rest. All of them before the bar was measured.
    pub fn shown(&self, n: usize) -> usize {
        let places = (self.room() / DOCK_BUTTON_W) as usize;
        if self.width == 0. || n <= places { n } else { places.saturating_sub(1) }
    }
}

#[cfg(test)]
mod tests {
    use ashd_shell_core::frame::dock_left;

    use super::*;

    /// A bar whose neighbours take what the dock leaves them, between their least and full widths,
    /// one frame late: how many apps have a button in the end, and whether it stays so.
    fn settle(sides: &mut Sides, width: f32, n: usize, status: (f32, f32), end: (f32, f32)) -> usize {
        let mut fit = BarFit { width, status: status.1, end: end.1, ..Default::default() };
        let mut history = Vec::new();
        for _ in 0..60 {
            sides.learn(fit);
            let shown = sides.shown(n);
            let dock = (shown + usize::from(shown < n)) as f32 * DOCK_BUTTON_W;
            let s = fit.room().clamp(status.0, status.1);
            let right = dock_left(width, fit.status, fit.dock, 0.) + fit.dock;
            // (the map rounds its cells up)
            let e = (width - right - DOCK_ROOM + 1.).clamp(end.0, end.1);
            fit = BarFit { width, status: s, dock, end: e, dock_left: dock_left(width, s, dock, e) };
            history.push(shown);
        }
        assert!(fit.dock_left >= fit.status + DOCK_ROOM - 0.5 || fit.dock == 0., "under the status block: {fit:?}");
        assert!(fit.dock_left + fit.dock <= width - fit.end - DOCK_ROOM + SLACK || fit.dock == 0., "under the end group: {fit:?}");
        assert!(history[40..].iter().all(|h| *h == history[59]), "it keeps changing: {history:?}");
        history[59]
    }

    #[test]
    fn a_dock_that_fits_shows_everything() {
        // the board's row, and the owner's eleven apps on the Surface
        assert_eq!(settle(&mut Sides::default(), 1920., 11, (250., 602.), (240., 360.)), 11);
        assert_eq!(settle(&mut Sides::default(), 1664., 11, (330., 700.), (240., 360.)), 11);
        assert_eq!(settle(&mut Sides::default(), 1920., 0, (250., 602.), (240., 360.)), 0);
    }

    #[test]
    fn what_does_not_fit_leaves_a_place_for_the_rest() {
        // 31 apps at 1920 (retest-T1, "Seen on the way") and at other widths; the neighbours are
        // wider or narrower than the first guess
        for (width, status, end) in [
            (1920., (330., 700.), (300., 360.)),
            (1920., (420., 700.), (240., 360.)),
            (1664., (330., 700.), (300., 360.)),
            (1280., (330., 700.), (300., 360.)),
            (2560., (200., 700.), (180., 360.)),
        ] {
            let mut sides = Sides::default();
            let shown = settle(&mut sides, width, 70, status, end);
            assert!(shown > 0 && shown < 70, "{width}: {shown}");
            // one more place would not do: it is not hiding more than it must
            let next = (shown + 2) as f32 * DOCK_BUTTON_W;
            let needed = status.0.max(end.0) + end.0 + next + 2. * DOCK_ROOM;
            assert!(needed > width - DOCK_BUTTON_W, "{width}: {shown} shown, room for more");
        }
        // no room at all: only the button of the rest, or nothing sensible is left to do
        assert_eq!(settle_room(500.), 0);
    }

    /// Seen in the test session: every new column took a button from the dock, 28 down to 25.
    #[test]
    fn a_map_that_fills_the_room_takes_no_button() {
        let mut sides = Sides::default();
        let before = settle(&mut sides, 1920., 40, (409., 700.), (232., 240.));
        for columns in 2..8 {
            let full = 240. + 55. * columns as f32;
            assert_eq!(settle(&mut sides, 1920., 40, (409., 700.), (232., full)), before, "{columns} columns");
        }
    }

    fn settle_room(width: f32) -> usize {
        let mut s = Sides::default();
        s.learn(BarFit { width, status: 330., end: 300., ..Default::default() });
        s.shown(5)
    }

    #[test]
    fn it_follows_the_neighbours_and_the_output() {
        let mut sides = Sides::default();
        let narrow = settle(&mut sides, 1920., 60, (400., 700.), (300., 360.));
        // a battery and a player go: the block can be narrower
        let wide = settle(&mut sides, 1920., 60, (250., 260.), (240., 250.));
        assert!(wide > narrow, "{narrow} -> {wide}");
        // another output: learnt anew
        assert!(settle(&mut sides, 1280., 60, (250., 260.), (240., 250.)) < wide);
    }
}
