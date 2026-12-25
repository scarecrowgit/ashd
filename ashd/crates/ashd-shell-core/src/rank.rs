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
//! An ordinary popup never waits: the user asked for it now (niri's overview with its search
//! surface is one too). Over an alarm it only *covers* it: the alarm waits, its time goes on, and
//! it comes back when the popup closes; it does not push the popup away meanwhile. Over a request
//! or another popup it replaces what is up, which is closed (`on_close`). A request or an alarm
//! that starts while a popup is open replaces the popup.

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

/// `new` is asked for while a modal of rank `open` is on screen and `waiting` wait.
pub(crate) fn entry(open: ModalRank, new: ModalRank, waiting: &Waiting) -> Entry {
    use ModalRank::{Alarm, Popup};
    match (open, new) {
        (Alarm, Popup) => Entry::SetAside,
        (_, Popup) => Entry::Replace,
        // The popup covers something as important: that is next anyway, and an alarm that asks
        // again at every battery sample must not close what the user is doing.
        (Popup, _) if waiting.top() >= Some(new) => Entry::Wait,
        (Popup, _) => Entry::Replace,
        _ if new > open => Entry::SetAside,
        _ if new < open => Entry::Wait,
        _ => Entry::Replace,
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

    /// The highest rank that waits.
    fn top(&self) -> Option<ModalRank> {
        self.0.iter().map(|(_, r)| *r).max()
    }

    /// Take the next one: the highest rank, among equals the one that has waited longest.
    pub(crate) fn next(&mut self) -> Option<PanelId> {
        let top = self.top()?;
        let ix = self.0.iter().position(|(_, r)| *r == top)?;
        Some(self.0.remove(ix).0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ModalRank::{Alarm, Popup, Request};

    const BATTERY: PanelId = PanelId("battery");
    const POLKIT: PanelId = PanelId("polkit-dialog");

    #[test]
    fn a_request_and_an_alarm_never_close_each_other() {
        let none = Waiting::default();
        assert_eq!(entry(Request, Alarm, &none), Entry::SetAside, "the polkit request comes back after the battery card");
        assert_eq!(entry(Alarm, Request, &none), Entry::Wait, "the battery card stays, its countdown goes on");
    }

    #[test]
    fn a_popup_only_covers_an_alarm() {
        let mut w = Waiting::default();
        // the launcher over the battery card
        assert_eq!(entry(Alarm, Popup, &w), Entry::SetAside);
        w.add(BATTERY, Alarm);
        assert_eq!(entry(Popup, Alarm, &w), Entry::Wait, "the next battery sample leaves the launcher alone");
        assert_eq!(entry(Popup, Request, &w), Entry::Wait, "a request comes after the card");
        w.add(POLKIT, Request);
        assert_eq!(entry(Popup, Popup, &w), Entry::Replace, "from one popup to another: both still wait");
        // the launcher closes
        assert_eq!(w.next(), Some(BATTERY));
        assert_eq!(w.next(), Some(POLKIT));
    }

    #[test]
    fn a_popup_replaces_the_rest_and_is_replaced() {
        let none = Waiting::default();
        for other in [Popup, Request] {
            assert_eq!(entry(other, Popup, &none), Entry::Replace, "{other:?}: the user asked for the popup now");
        }
        for new in [Request, Alarm] {
            assert_eq!(entry(Popup, new, &none), Entry::Replace, "a popup under a new {new:?} has nothing to come back to");
        }
        assert_eq!(entry(Request, Request, &none), Entry::Replace);
        let mut w = Waiting::default();
        w.add(POLKIT, Request);
        assert_eq!(entry(Popup, Alarm, &w), Entry::Replace, "an alarm outranks what waits");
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
