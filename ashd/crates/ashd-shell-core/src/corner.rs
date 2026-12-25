//! One stack for the cards that stand at the same place (left 76, above the bar): the capture's
//! "saved" card and the notification toasts. They belong to two panels of the same passive
//! overlay, so each says how high it is and asks how far up it must go.
//!
//! ```ignore
//! let up = corner::lift(display, Seat::Toasts, cx);
//! let place = shell.passive_place(display, Spot::Left, popup::TOAST_W, cx).raised(up);
//! place.put(div().relative().child(cards).child(corner::seat(display, Seat::Toasts)))
//! ```
//! Heights are taken from the layout, every frame: a seat nobody lays out is empty.

use std::collections::HashMap;

use gpui::{App, DisplayId, Global, IntoElement, Pixels, Styled as _, Window, canvas, px};
use ashd_tokens::metrics::popup;

/// Who sits where, from the bar upwards.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Seat {
    /// The capture's card (and its countdown): next to the bar.
    Capture,
    /// The notification toasts: over it.
    Toasts,
}

#[derive(Default)]
struct Heights {
    /// Measured in the frame being laid out.
    next: HashMap<Seat, Pixels>,
    /// Measured in the last complete frame: what [`lift`] answers from.
    shown: HashMap<Seat, Pixels>,
}

#[derive(Default)]
struct Corner(HashMap<DisplayId, Heights>);

impl Global for Corner {}

fn lift_over(shown: &HashMap<Seat, Pixels>, seat: Seat) -> Pixels {
    shown.iter().filter(|(s, h)| **s < seat && **h > px(0.)).fold(px(0.), |up, (_, h)| up + *h + px(popup::TOAST_GAP))
}

/// How far above the place `seat` stands: the cards below it with their gaps. One frame behind
/// a card that comes or goes; that frame is asked for by the overlay host.
pub fn lift(display: DisplayId, seat: Seat, cx: &App) -> Pixels {
    cx.try_global::<Corner>().and_then(|c| c.0.get(&display)).map_or(px(0.), |h| lift_over(&h.shown, seat))
}

/// An invisible child that takes its parent's height as the height of `seat`. The parent must be
/// positioned and hug the cards.
pub fn seat(display: DisplayId, seat: Seat) -> impl IntoElement {
    canvas(
        move |b, _, cx| {
            cx.default_global::<Corner>().0.entry(display).or_default().next.insert(seat, b.size.height);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// End of a passive overlay's layout: the heights just measured are the ones that count, and
/// when they changed the cards are laid out once more.
pub(crate) fn settle(display: DisplayId, window: &mut Window, cx: &mut App) {
    if cx.try_global::<Corner>().is_none() {
        return;
    }
    let Some(h) = cx.global_mut::<Corner>().0.get_mut(&display) else { return };
    let next = std::mem::take(&mut h.next);
    if next != h.shown {
        h.shown = next;
        window.request_animation_frame();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toasts_stand_on_the_capture_card() {
        let mut h = HashMap::new();
        assert_eq!(lift_over(&h, Seat::Toasts), px(0.));
        h.insert(Seat::Capture, px(180.));
        h.insert(Seat::Toasts, px(300.));
        assert_eq!(lift_over(&h, Seat::Toasts), px(188.));
        assert_eq!(lift_over(&h, Seat::Capture), px(0.), "the card itself stays by the bar");
        h.insert(Seat::Capture, px(0.));
        assert_eq!(lift_over(&h, Seat::Toasts), px(0.), "an empty seat has no gap either");
    }
}
