//! When the search surface is on screen, and on which display: a pure state machine
//! ([`Follow`]). niri's overview decides ("niri reports it open" opens the surface, "closed"
//! closes it), the surface follows the focused display, and whatever takes the surface away
//! from the user closes the overview, once.
//!
//! The panel feeds it a snapshot ([`Seen`]) after every change of niri, the shell's modal,
//! the displays or the dialogs, and does the one [`Step`] it answers with.

/// The shell's open modal, as far as it matters here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modal<D> {
    /// None is open.
    Closed,
    /// The search surface, on this display.
    Ours(D),
    Other,
}

/// What is true now.
#[derive(Clone, Copy, Debug)]
pub struct Seen<'a, D> {
    /// niri reports its overview open.
    pub overview: bool,
    /// The display with the focus: niri gives exclusive keyboard only to surfaces there. None
    /// while there is no display, or the one niri last named is unplugged.
    pub focused: Option<D>,
    pub displays: &'a [D],
    pub modal: Modal<D>,
    /// A polkit request or the lock screen: the surface waits until it is gone.
    pub held: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step<D> {
    /// Show the surface here, wherever it is now.
    OpenOn(D),
    Close,
    /// Tell niri: the surface is gone and its overview is still open.
    CloseOverview,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase<D> {
    /// The overview is closed.
    #[default]
    Closed,
    /// Open, and the surface cannot be shown yet (a dialog, no display).
    Waiting,
    /// Asked for on this display, not seen there yet.
    Opening(D),
    Shown(D),
    /// niri was told to close it, or the surface was closed for good: nothing more to do for
    /// this opening.
    Leaving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Follow<D> {
    phase: Phase<D>,
}

impl<D> Default for Follow<D> {
    fn default() -> Self {
        Self { phase: Phase::Closed }
    }
}

impl<D: Copy + PartialEq> Follow<D> {
    /// Catch up with `now`.
    pub fn sync(&mut self, now: &Seen<D>) -> Option<Step<D>> {
        if !now.overview {
            self.phase = Phase::Closed;
            return matches!(now.modal, Modal::Ours(_)).then_some(Step::Close);
        }
        match self.phase {
            Phase::Leaving => None,
            Phase::Closed | Phase::Waiting => self.open(now),
            // Its display was unplugged: not a dismissal.
            Phase::Opening(d) | Phase::Shown(d) if !now.displays.contains(&d) => self.open(now),
            Phase::Opening(_) | Phase::Shown(_) => match now.modal {
                Modal::Ours(at) if now.focused.is_none_or(|f| f == at) => {
                    self.phase = Phase::Shown(at);
                    None
                }
                Modal::Ours(_) => self.open(now),
                Modal::Closed | Modal::Other if matches!(self.phase, Phase::Shown(_)) => {
                    self.phase = Phase::Leaving;
                    Some(Step::CloseOverview)
                }
                Modal::Closed | Modal::Other => None,
            },
        }
    }

    /// Open on the focused display, unless that is under way.
    fn open(&mut self, now: &Seen<D>) -> Option<Step<D>> {
        let moving = matches!(now.modal, Modal::Ours(_));
        let Some(to) = now.focused.filter(|_| moving || !now.held) else {
            self.phase = Phase::Waiting;
            return None;
        };
        if self.phase == Phase::Opening(to) {
            return None;
        }
        self.phase = Phase::Opening(to);
        Some(Step::OpenOn(to))
    }

    /// The user closes the overview (Enter, Escape, `ashd overview --close`, the canvas map).
    /// True when niri has to be told; false when it was already, for this opening.
    pub fn leave(&mut self) -> bool {
        match self.phase {
            Phase::Leaving => false,
            // Nothing to leave as far as we know, but niri may have opened it a moment ago.
            Phase::Closed => true,
            _ => {
                self.phase = Phase::Leaving;
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::{Follow, Modal::*, Seen, Step::*};

    /// Displays are plain numbers here.
    fn seen(overview: bool, focused: u8, modal: super::Modal<u8>) -> Seen<'static, u8> {
        Seen { overview, focused: Some(focused), displays: &[1, 2], modal, held: false }
    }

    /// The surface is up on display 1.
    fn shown() -> Follow<u8> {
        let mut f = Follow::default();
        assert_eq!(f.sync(&seen(true, 1, Closed)), Some(OpenOn(1)));
        assert_eq!(f.sync(&seen(true, 1, Ours(1))), None);
        f
    }

    #[test]
    fn opens_once_and_closes_without_answering_niri() {
        let mut f = Follow::default();
        assert_eq!(f.sync(&seen(false, 1, Closed)), None);
        assert_eq!(f.sync(&seen(true, 1, Closed)), Some(OpenOn(1)));
        assert_eq!(f.sync(&seen(true, 1, Closed)), None, "already on its way");
        assert_eq!(f.sync(&seen(true, 1, Ours(1))), None);
        assert_eq!(f.sync(&seen(false, 1, Ours(1))), Some(Close));
        assert_eq!(f.sync(&seen(false, 1, Closed)), None);
    }

    #[test]
    fn a_swipe_taken_back_and_made_again() {
        let mut f = shown();
        for _ in 0..3 {
            assert_eq!(f.sync(&seen(false, 1, Ours(1))), Some(Close));
            assert_eq!(f.sync(&seen(true, 1, Closed)), Some(OpenOn(1)));
            assert_eq!(f.sync(&seen(true, 1, Ours(1))), None);
        }
        // taken back before the surface was there: it goes as soon as it appears
        assert_eq!(f.sync(&seen(false, 1, Closed)), None);
        assert_eq!(f.sync(&seen(false, 1, Ours(1))), Some(Close));
    }

    #[test]
    fn replaces_an_ordinary_modal() {
        assert_eq!(Follow::default().sync(&seen(true, 1, Other)), Some(OpenOn(1)));
    }

    #[test]
    fn dismissed_or_replaced_closes_the_overview_once() {
        for gone in [Closed, Other] {
            let mut f = shown();
            assert_eq!(f.sync(&seen(true, 1, gone)), Some(CloseOverview));
            assert_eq!(f.sync(&seen(true, 1, gone)), None);
            assert_eq!(f.sync(&seen(true, 2, gone)), None, "nor does it come back on another display");
            assert!(!f.leave());
            assert_eq!(f.sync(&seen(false, 1, gone)), None);
            assert_eq!(f.sync(&seen(true, 1, Closed)), Some(OpenOn(1)), "the next opening");
        }
    }

    #[test]
    fn leaving_closes_the_overview_once() {
        let mut f = shown();
        assert!(f.leave());
        assert!(!f.leave());
        assert_eq!(f.sync(&seen(true, 1, Closed)), None);
        assert_eq!(f.sync(&seen(true, 1, Other)), None, "the canvas map took its place");
        assert_eq!(f.sync(&seen(false, 1, Other)), None);
        // closed as far as we know: niri may have opened it a moment ago
        assert!(f.leave() && f.leave());
        assert_eq!(f.sync(&seen(true, 1, Closed)), Some(OpenOn(1)));
    }

    #[test]
    fn follows_the_focus() {
        let mut f = shown();
        assert_eq!(f.sync(&seen(true, 2, Ours(1))), Some(OpenOn(2)));
        assert_eq!(f.sync(&seen(true, 2, Ours(1))), None, "on its way");
        assert_eq!(f.sync(&seen(true, 2, Closed)), None, "between the two surfaces");
        assert_eq!(f.sync(&seen(true, 2, Ours(2))), None);
        assert_eq!(f.sync(&seen(true, 2, Closed)), Some(CloseOverview), "dismissed there");
    }

    #[test]
    fn follows_the_focus_back_before_it_arrived() {
        let mut f = shown();
        assert_eq!(f.sync(&seen(true, 2, Ours(1))), Some(OpenOn(2)));
        assert_eq!(f.sync(&seen(true, 1, Ours(1))), None);
        assert_eq!(f.sync(&seen(true, 1, Ours(2))), Some(OpenOn(1)));
    }

    #[test]
    fn a_display_that_goes_away() {
        let mut f = shown();
        let left = |focused, modal| Seen { overview: true, focused, displays: &[2], modal, held: false };
        assert_eq!(f.sync(&left(Some(2), Closed)), Some(OpenOn(2)));
        assert_eq!(f.sync(&left(Some(2), Ours(2))), None);
        // the last one goes (or niri has not said yet where the focus is now), then one is there
        assert_eq!(f.sync(&Seen { displays: &[], ..left(None, Closed) }), None);
        assert_eq!(f.sync(&seen(true, 1, Closed)), Some(OpenOn(1)));
    }

    #[test]
    fn a_dialog_or_the_lock_screen_is_not_replaced() {
        let mut f = Follow::default();
        let held = |overview, modal| Seen { held: true, ..seen(overview, 1, modal) };
        assert_eq!(f.sync(&held(true, Other)), None);
        assert_eq!(f.sync(&held(true, Closed)), None);
        assert_eq!(f.sync(&seen(true, 1, Closed)), Some(OpenOn(1)), "it is gone, the overview still open");

        let mut f = Follow::default();
        assert_eq!(f.sync(&held(true, Other)), None);
        assert_eq!(f.sync(&held(false, Other)), None);
        assert_eq!(f.sync(&seen(false, 1, Closed)), None, "closed in the meantime");
    }

    #[test]
    fn the_lock_screen_over_the_surface_leaves_it() {
        let mut f = shown();
        assert_eq!(f.sync(&Seen { held: true, ..seen(true, 1, Ours(1)) }), None);
        assert_eq!(f.sync(&seen(true, 1, Ours(1))), None);
    }
}
