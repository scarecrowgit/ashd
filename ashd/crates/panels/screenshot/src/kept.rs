//! A capture in progress and what else may take the screen from it: niri's overview (a hot
//! corner touched while drawing towards it), a popup opened by its key, a password dialog, the
//! battery alarm, an unplugged screen. What was drawn is never lost without a word.

/// Why the overlay went although the user did not end the capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pushed {
    /// niri's overview is open.
    pub overview: bool,
    /// Another modal of the shell is up now.
    pub other: bool,
    /// The captured display is still there.
    pub display_there: bool,
    /// There is a selection.
    pub drawn: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// Keep it and show it again when the other thing is gone.
    ComeBack,
    /// It is over, and a card says so.
    Cancel,
    /// It is over: it was dismissed (`ashd dismiss`).
    Drop,
}

impl Pushed {
    pub fn then(self) -> Then {
        match self {
            Pushed { display_there: false, .. } => Then::Cancel,
            // Nobody asks for the overview in the middle of a capture.
            Pushed { overview: true, .. } => Then::ComeBack,
            Pushed { other: true, drawn: true, .. } => Then::ComeBack,
            Pushed { other: true, .. } => Then::Cancel,
            _ => Then::Drop,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Pushed = Pushed { overview: false, other: false, display_there: true, drawn: false };

    #[test]
    fn the_overview_never_ends_a_capture() {
        for (other, drawn) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(Pushed { overview: true, other, drawn, ..BASE }.then(), Then::ComeBack);
        }
    }

    #[test]
    fn a_selection_waits_for_a_popup_to_go() {
        assert_eq!(Pushed { other: true, drawn: true, ..BASE }.then(), Then::ComeBack);
        assert_eq!(Pushed { other: true, ..BASE }.then(), Then::Cancel, "nothing drawn: it ends, with a card");
    }

    #[test]
    fn an_end_is_seen_or_asked_for() {
        for drawn in [false, true] {
            assert_eq!(Pushed { display_there: false, drawn, ..BASE }.then(), Then::Cancel, "unplugged");
            assert_eq!(Pushed { drawn, ..BASE }.then(), Then::Drop, "ashd dismiss");
        }
    }
}
