//! Which modal gives way to which. One modal is on screen at a time; most are popups the user
//! opened, and a new one simply replaces the old. Two open by themselves and hold something that
//! must not be lost to the other: a request that waits for an answer (polkit) and an alarm that
//! runs out (the critical battery, whose dismissal turns the automatic sleep off).
//!
//! The rule: **the higher rank is on screen, the lower one waits and comes back.**
//! - an alarm over a request: the request is *set aside*. It leaves the screen without
//!   `Panel::on_close`, so it keeps its state (a half-typed password too);
//! - a request while an alarm is up: it waits;
//! - when the modal on screen closes, the highest one still waiting opens, if the panel still
//!   wants to ([`Panel::still_wanted`](crate::Panel::still_wanted)).
//!
//! An ordinary popup never waits: the user asked for it now. It replaces whatever is up, and that
//! is closed (`on_close`), as it always was; and it is replaced by a request or an alarm.

use crate::PanelId;

/// How much a modal panel matters next to another ([`Panel::RANK`](crate::Panel::RANK)).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum ModalRank {
    /// Opened by the user.
    #[default]
    Popup,
    /// Opens by itself and waits for an answer.
    Request,
    /// Opens by itself and does something when its time runs out.
    Alarm,
}

/// What happens when a modal of one rank is asked for while another is open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Entry {
    /// The open one is closed for good, the new one opens.
    Replace,
    /// The open one waits, the new one opens.
    SetAside,
    /// The new one waits.
    Wait,
}

pub(crate) fn entry(open: ModalRank, new: ModalRank) -> Entry {
    if new == ModalRank::Popup || open == ModalRank::Popup || open == new {
        Entry::Replace
    } else if new > open {
        Entry::SetAside
    } else {
        Entry::Wait
    }
}

/// The modals that wait for the one on screen to close.
#[derive(Default, Debug)]
pub(crate) struct Waiting(Vec<(PanelId, ModalRank)>);

impl Waiting {
    pub(crate) fn add(&mut self, panel: PanelId, rank: ModalRank) {
        self.remove(panel);
        self.0.push((panel, rank));
    }

    /// `panel` is on screen (or is not wanted any more).
    pub(crate) fn remove(&mut self, panel: PanelId) {
        self.0.retain(|(p, _)| *p != panel);
    }

    /// Take the next one: the highest rank, among equals the one that has waited longest.
    pub(crate) fn next(&mut self) -> Option<PanelId> {
        let top = self.0.iter().map(|(_, r)| *r).max()?;
        let ix = self.0.iter().position(|(_, r)| *r == top)?;
        Some(self.0.remove(ix).0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ModalRank::{Alarm, Popup, Request};

    #[test]
    fn a_request_and_an_alarm_never_close_each_other() {
        assert_eq!(entry(Request, Alarm), Entry::SetAside, "the polkit request comes back after the battery card");
        assert_eq!(entry(Alarm, Request), Entry::Wait, "the battery card stays, its countdown goes on");
    }

    #[test]
    fn popups_replace_and_are_replaced() {
        for other in [Popup, Request, Alarm] {
            assert_eq!(entry(other, Popup), Entry::Replace, "{other:?}: the user asked for the popup now");
            assert_eq!(entry(Popup, other), Entry::Replace, "a popup under {other:?} has nothing to come back to");
        }
        assert_eq!(entry(Request, Request), Entry::Replace);
    }

    #[test]
    fn the_highest_rank_comes_back_first_and_once() {
        let mut w = Waiting::default();
        w.add(PanelId("a"), Request);
        w.add(PanelId("b"), Request);
        w.add(PanelId("alarm"), Alarm);
        // the service reports again while it waits
        w.add(PanelId("a"), Request);
        assert_eq!(w.next(), Some(PanelId("alarm")));
        assert_eq!(w.next(), Some(PanelId("b")));
        w.remove(PanelId("a"));
        assert_eq!(w.next(), None);
    }
}
