//! The pointer over cards whose clock it stops (toasts, the capture's "saved" card).

use gpui::{App, DispatchPhase, IntoElement, MouseExitEvent, MouseMoveEvent, Styled as _, canvas};

/// The pointer over the cards. A card is held by a pointer that *moves* on it, not by one that was
/// resting where the card came up, nor by a place GPUI only remembers (a new surface starts with the
/// pointer's place on the surface before it).
#[derive(Debug)]
pub struct Hand<T> {
    /// Where it was last seen on this surface.
    at: Option<(f32, f32)>,
    /// What it stands on.
    over: Option<T>,
}

impl<T> Default for Hand<T> {
    fn default() -> Self {
        Self { at: None, over: None }
    }
}

impl<T: Copy + PartialEq> Hand<T> {
    /// It is seen at `at`; what it now holds. Coming to the surface (the first sight) is no move:
    /// the compositor also says so when a card appears under a resting pointer.
    pub fn seen(&mut self, at: (f32, f32)) -> Option<T> {
        let moved = self.at.is_some_and(|was| was != at);
        self.at = Some(at);
        self.over.filter(|_| moved)
    }

    pub fn left(&mut self) {
        self.at = None;
    }

    /// `what` came under it or went from under it. Holding needs a move ([`Self::seen`]), letting
    /// go does not: returns whether `what` is let go.
    pub fn over(&mut self, what: T, on: bool) -> bool {
        if on {
            self.over = Some(what);
        } else if self.over == Some(what) {
            self.over = None;
        }
        !on
    }
}

/// Child of a passive panel's root: calls `see` with the pointer's place on every move and with `None`
/// when it is not here. After the cards had the event (`on_hover`), so [`Hand::over`] is up to date.
pub fn sights(see: impl Fn(Option<(f32, f32)>, &mut App) + Clone + 'static) -> impl IntoElement {
    let left = see.clone();
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                    let see = see.clone();
                    // Below 0: the far-away move that the shell sends when the pointer is not here.
                    cx.defer(move |cx| see((at.0 >= 0.).then_some(at), cx));
                }
            });
            window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    left(None, cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}
