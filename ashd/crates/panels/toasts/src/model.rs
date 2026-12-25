//! The toast queue, without GPUI: which notifications are on screen, which wait, when each
//! timer runs out. All time comes in as an `Instant` so the logic is unit-testable.

use std::time::{Duration, Instant};

use ashd_svc_notifications::{Notification, NotificationsState};
use ashd_tokens::motion::timing::TOAST_OUT;

/// Ordinary (non-critical) cards on screen at once. A newer one pushes the oldest into the
/// [`Tail`]: nothing waits for a slot, so a burst (a laptop waking up to a backlog) never
/// turns into minutes of cards popping one after another. Cards that need you now are not
/// counted.
pub const MAX_CARDS: usize = 2;

/// How long the tail stays once no timed card is left above it.
pub const TAIL_LINGER: Duration = Duration::from_secs(6);

/// How long a card keeps fading out before it is removed.
pub const EXIT: Duration = Duration::from_millis(TOAST_OUT);

#[derive(Clone, Debug)]
pub struct Toast {
    pub n: Notification,
    /// Full lifetime; `None` = no timer (needs you now, `expire_timeout` 0).
    pub total: Option<Duration>,
    /// Time left as of `running_since` (or right now while paused / not started).
    pub remaining: Option<Duration>,
    /// The timer is running since this instant (`None`: hovered or untimed).
    pub running_since: Option<Instant>,
    pub hovered: bool,
    pub exiting_since: Option<Instant>,
    /// Arrived in the call that is settling now: never drawn yet, so folding it into the
    /// tail removes it at once instead of fading out a card nobody saw.
    fresh: bool,
}

impl Toast {
    fn new(n: Notification) -> Self {
        let total = n.timeout();
        Self { n, total, remaining: total, running_since: None, hovered: false, exiting_since: None, fresh: true }
    }

    pub fn exiting(&self) -> bool {
        self.exiting_since.is_some()
    }

    /// Time left right now.
    pub fn remaining_at(&self, now: Instant) -> Option<Duration> {
        let rem = self.remaining?;
        Some(match self.running_since {
            Some(since) => rem.saturating_sub(now.saturating_duration_since(since)),
            None => rem,
        })
    }

    /// The share of its time that is left right now: the line along the card's bottom edge.
    pub fn left(&self, now: Instant) -> Option<f32> {
        let (total, rem) = (self.total?, self.remaining_at(now)?);
        Some((rem.as_secs_f32() / total.as_secs_f32().max(f32::EPSILON)).clamp(0.0, 1.0))
    }
}

/// The notifications pushed off the stack, summed up in one row ("15 more"). It stays while timed cards are above it, then lingers [`TAIL_LINGER`]; when it
/// goes, its notifications are expired like timed-out cards (they stay in the centre).
#[derive(Clone, Debug, Default)]
pub struct Tail {
    /// Latest version of each folded notification, in folding order.
    pub items: Vec<Notification>,
    pub remaining: Duration,
    pub running_since: Option<Instant>,
    pub hovered: bool,
    pub exiting_since: Option<Instant>,
}

impl Tail {
    pub fn exiting(&self) -> bool {
        self.exiting_since.is_some()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    fn remaining_at(&self, now: Instant) -> Duration {
        match self.running_since {
            Some(since) => self.remaining.saturating_sub(now.saturating_duration_since(since)),
            None => self.remaining,
        }
    }
}

#[derive(Default)]
pub struct Queue {
    pub toasts: Vec<Toast>,
    pub tail: Option<Tail>,
    /// Highest `seq` handled; only newer notifications pop up.
    pub seen_seq: u64,
    /// The cards are out of sight (a popup is open): no time runs.
    paused: bool,
}

impl Queue {
    pub fn new(seen_seq: u64) -> Self {
        Self { toasts: Vec::new(), tail: None, seen_seq, paused: false }
    }

    pub fn is_empty(&self) -> bool {
        self.toasts.is_empty() && self.tail.is_none()
    }

    /// Reconcile with the service snapshot.
    pub fn sync(&mut self, st: &NotificationsState, now: Instant) {
        for t in self.toasts.iter_mut().filter(|t| !t.exiting()) {
            match st.notifications.iter().find(|n| n.id == t.n.id) {
                None => t.exiting_since = Some(now),
                Some(n) if !n.toast_allowed(st.dnd) => t.exiting_since = Some(now),
                Some(n) if n.seq != t.n.seq => {
                    // Replaced in place: new content, timer starts over.
                    *t = Toast {
                        exiting_since: None,
                        hovered: t.hovered,
                        fresh: false,
                        ..Toast::new(n.clone())
                    };
                }
                Some(_) => {}
            }
        }
        if let Some(tail) = self.tail.as_mut().filter(|t| !t.exiting()) {
            // Dismissed in the centre, or hidden by do-not-disturb: out of the count.
            tail.items.retain(|f| st.notifications.iter().any(|n| n.id == f.id && n.seq == f.seq && n.toast_allowed(st.dnd)));
            if tail.items.is_empty() {
                self.tail = None;
            }
        }
        for n in st.notifications.iter().filter(|n| n.seq > self.seen_seq && n.toast_allowed(st.dnd)) {
            if self.toasts.iter().any(|t| t.n.id == n.id && !t.exiting()) {
                continue;
            }
            self.toasts.retain(|t| t.n.id != n.id);
            // A folded one that was replaced pops up again as a card.
            if let Some(tail) = self.tail.as_mut().filter(|t| !t.exiting()) {
                tail.items.retain(|f| f.id != n.id);
            }
            self.toasts.push(Toast::new(n.clone()));
        }
        if self.tail.as_ref().is_some_and(|t| t.items.is_empty()) {
            self.tail = None;
        }
        self.seen_seq = self.seen_seq.max(st.last_seq);
        self.settle(now);
    }

    /// The cards to draw, top to bottom (newest first). Exiting cards stay until their
    /// fade is over.
    pub fn display(&self) -> Vec<&Toast> {
        let mut shown: Vec<&Toast> = self.toasts.iter().collect();
        shown.sort_by_key(|t| std::cmp::Reverse(t.n.seq));
        shown
    }

    /// Expire / remove what is due. Returns the ids whose time ran out (tell the service:
    /// `Handle::expire`), the tail's included when it goes.
    pub fn tick(&mut self, now: Instant) -> Vec<u32> {
        let mut expired = Vec::new();
        for t in &mut self.toasts {
            if !t.exiting() && t.running_since.is_some() && t.remaining_at(now) == Some(Duration::ZERO) {
                t.exiting_since = Some(now);
                expired.push(t.n.id);
            }
        }
        self.toasts.retain(|t| t.exiting_since.is_none_or(|s| now.saturating_duration_since(s) < EXIT));
        if let Some(tail) = self.tail.as_mut() {
            if !tail.exiting() && tail.running_since.is_some() && tail.remaining_at(now).is_zero() {
                expired.extend(Self::begin_tail_exit(tail, now));
            }
            if tail.exiting_since.is_some_and(|s| now.saturating_duration_since(s) >= EXIT) {
                self.tail = None;
            }
        }
        self.settle(now);
        expired
    }

    /// Hover pauses the timer; leaving resumes it with the time that was left. Returns whether
    /// that changed.
    pub fn set_hover(&mut self, id: u32, hovered: bool, now: Instant) -> bool {
        let Some(t) = self.toasts.iter_mut().find(|t| t.n.id == id && !t.exiting() && t.hovered != hovered) else {
            return false;
        };
        t.hovered = hovered;
        if hovered {
            t.remaining = t.remaining_at(now);
            t.running_since = None;
        }
        self.settle(now);
        true
    }

    /// Stop every timer while the cards are hidden, so that none runs out unseen. Returns
    /// whether that changed.
    pub fn set_paused(&mut self, paused: bool, now: Instant) -> bool {
        if self.paused == paused {
            return false;
        }
        self.paused = paused;
        self.settle(now);
        true
    }

    /// What the clocks do, for the log: (id, why it stands still or `None`, time left).
    pub fn clocks(&self, now: Instant) -> Vec<(u32, Option<&'static str>, Duration)> {
        self.toasts
            .iter()
            .filter(|t| !t.exiting())
            .map(|t| {
                let why = match t {
                    _ if t.running_since.is_some() => None,
                    _ if t.total.is_none() => Some("it has none"),
                    _ if t.hovered => Some("the pointer is on it"),
                    _ if self.paused => Some("a popup hides it"),
                    _ => Some("unknown"),
                };
                (t.n.id, why, t.remaining_at(now).unwrap_or_default())
            })
            .collect()
    }

    /// A card's time line is moving.
    pub fn is_running(&self) -> bool {
        self.toasts.iter().any(|t| t.running_since.is_some())
    }

    #[cfg(test)]
    pub fn is_hovered(&self, id: u32) -> bool {
        self.toasts.iter().any(|t| t.n.id == id && t.hovered)
    }

    /// Hover over the tail pauses its linger, like a card's timer.
    pub fn set_tail_hover(&mut self, hovered: bool, now: Instant) -> bool {
        let Some(tail) = self.tail.as_mut().filter(|t| !t.exiting() && t.hovered != hovered) else {
            return false;
        };
        tail.hovered = hovered;
        self.settle(now);
        true
    }

    /// The cards went out of sight: nothing is hovered any more. Returns whether it changed.
    pub fn clear_hover(&mut self, now: Instant) -> bool {
        let tail = self.tail.as_ref().is_some_and(|t| t.hovered);
        let any = tail || self.toasts.iter().any(|t| t.hovered);
        if any {
            for t in &mut self.toasts {
                t.hovered = false;
            }
            if let Some(t) = self.tail.as_mut() {
                t.hovered = false;
            }
            self.settle(now);
        }
        any
    }

    /// Fade a card out now (the user closed it / acted on it).
    pub fn begin_exit(&mut self, id: u32, now: Instant) {
        if let Some(t) = self.toasts.iter_mut().find(|t| t.n.id == id && !t.exiting()) {
            t.exiting_since = Some(now);
        }
        self.settle(now);
    }

    /// Fade the tail out now (closed, or the centre was opened from it). Returns the ids it
    /// summed up, to expire.
    pub fn close_tail(&mut self, now: Instant) -> Vec<u32> {
        let ids = match self.tail.as_mut().filter(|t| !t.exiting()) {
            Some(tail) => Self::begin_tail_exit(tail, now),
            None => Vec::new(),
        };
        self.settle(now);
        ids
    }

    fn begin_tail_exit(tail: &mut Tail, now: Instant) -> Vec<u32> {
        tail.exiting_since = Some(now);
        tail.running_since = None;
        tail.hovered = false;
        tail.items.iter().map(|n| n.id).collect()
    }

    /// Fold what does not fit into the tail, then start / stop the timers that should run.
    fn settle(&mut self, now: Instant) {
        self.fold(now);
        for t in &mut self.toasts {
            t.fresh = false;
            let run = !self.paused && !t.hovered && t.total.is_some() && !t.exiting();
            if run && t.running_since.is_none() {
                t.running_since = Some(now);
            } else if !run && t.running_since.is_some() {
                t.remaining = t.remaining_at(now);
                t.running_since = None;
            }
        }
        // The tail waits while timed cards are above it (critical / untimed ones would keep
        // it forever), and starts its full linger once they are gone.
        let cards_up = self.toasts.iter().any(|t| !t.exiting() && t.total.is_some());
        if let Some(tail) = self.tail.as_mut().filter(|t| !t.exiting()) {
            if cards_up {
                tail.remaining = TAIL_LINGER;
                tail.running_since = None;
            } else if tail.hovered || self.paused {
                if tail.running_since.is_some() {
                    tail.remaining = tail.remaining_at(now);
                    tail.running_since = None;
                }
            } else if tail.running_since.is_none() {
                tail.running_since = Some(now);
            }
        }
    }

    /// Keep the [`MAX_CARDS`] newest ordinary cards (and any hovered one: it does not move
    /// away under the pointer); the older ones go into the tail.
    fn fold(&mut self, now: Instant) {
        let mut live: Vec<(u64, u32, bool)> = self
            .toasts
            .iter()
            .filter(|t| !t.exiting() && !t.n.needs_you_now())
            .map(|t| (t.n.seq, t.n.id, t.hovered))
            .collect();
        live.sort_by_key(|&(seq, ..)| std::cmp::Reverse(seq));
        let mut kept = 0;
        let mut folded = Vec::new();
        for (_, id, hovered) in live {
            if hovered || kept < MAX_CARDS {
                kept += 1;
            } else {
                folded.push(id);
            }
        }
        if folded.is_empty() {
            return;
        }
        let tail = self.tail.get_or_insert_with(Tail::default);
        if tail.exiting() {
            *tail = Tail::default();
        }
        // Oldest first, so the tail keeps folding order.
        folded.reverse();
        for id in folded {
            let Some(ix) = self.toasts.iter().position(|t| t.n.id == id) else { continue };
            tail.items.push(self.toasts[ix].n.clone());
            if self.toasts[ix].fresh {
                self.toasts.remove(ix);
            } else {
                let t = &mut self.toasts[ix];
                t.exiting_since = Some(now);
                t.running_since = None;
            }
        }
    }

    /// When [`Queue::tick`] next has work to do.
    pub fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let tail = self.tail.as_ref().and_then(|t| match t.exiting_since {
            Some(s) => Some(s + EXIT),
            None => t.running_since.map(|_| now + t.remaining_at(now)),
        });
        self.toasts
            .iter()
            .filter_map(|t| match t.exiting_since {
                Some(s) => Some(s + EXIT),
                None => t.running_since.map(|_| now + t.remaining_at(now).unwrap_or_default()),
            })
            .chain(tail)
            .min()
    }
}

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

/// The time on a card: its age while it is passing by ("now"), the clock ("14:51") on one that
/// stays until it is acted on.
pub fn time_label(n: &Notification, timed: bool, now: chrono::DateTime<chrono::Local>) -> String {
    if !timed {
        return n.received.format("%H:%M").to_string();
    }
    ashd_shell_core::ages::short((now - n.received).to_std().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use ashd_svc_notifications::{Action, Notification, Urgency};

    use super::*;

    fn notif(id: u32, seq: u64, urgency: Urgency) -> Notification {
        Notification {
            id,
            seq,
            app_name: "app".into(),
            summary: format!("n{id}"),
            body: String::new(),
            actions: vec![Action { key: "default".into(), label: "Open".into() }],
            urgency,
            image: None,
            category: None,
            desktop_entry: None,
            expire_timeout_ms: None,
            resident: false,
            transient: false,
            progress: None,
            reply_placeholder: None,
            expired: false,
            sync_tag: None,
            received: chrono::Local::now(),
        }
    }

    fn state(ns: Vec<Notification>, dnd: bool) -> NotificationsState {
        let last_seq = ns.iter().map(|n| n.seq).max().unwrap_or(0);
        NotificationsState { available: true, notifications: ns, dnd, last_seq, ..Default::default() }
    }

    fn ids(q: &Queue) -> Vec<u32> {
        q.display().iter().map(|t| t.n.id).collect()
    }

    #[test]
    fn new_notifications_pop_newest_on_top_and_start_their_timer() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        q.sync(&state(vec![notif(1, 1, Urgency::Normal), notif(2, 2, Urgency::Normal)], false), t0);
        assert_eq!(ids(&q), [2, 1]);
        assert!(q.toasts.iter().all(|t| t.running_since == Some(t0) && t.total == Some(Duration::from_secs(5))));
        assert_eq!(q.next_deadline(t0), Some(t0 + Duration::from_secs(5)));
    }

    #[test]
    fn already_seen_notifications_do_not_pop_again() {
        let t0 = Instant::now();
        let mut q = Queue::new(5);
        q.sync(&state(vec![notif(1, 3, Urgency::Normal), notif(2, 6, Urgency::Normal)], false), t0);
        assert_eq!(ids(&q), [2]);
    }

    fn normals(range: std::ops::RangeInclusive<u32>) -> Vec<Notification> {
        range.map(|i| notif(i, i as u64, Urgency::Normal)).collect()
    }

    fn tail_ids(q: &Queue) -> Vec<u32> {
        q.tail.as_ref().map(|t| t.items.iter().map(|n| n.id).collect()).unwrap_or_default()
    }

    #[test]
    fn a_burst_shows_two_cards_and_folds_the_rest_without_fading_them() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        q.sync(&state(normals(1..=17), false), t0);
        assert_eq!(ids(&q), [17, 16]);
        assert!(q.toasts.iter().all(|t| !t.exiting() && t.running_since == Some(t0)));
        assert_eq!(tail_ids(&q), (1..=15).collect::<Vec<_>>());
        // the tail waits while the cards are up
        let tail = q.tail.as_ref().unwrap();
        assert_eq!((tail.running_since, tail.remaining), (None, TAIL_LINGER));
    }

    #[test]
    fn a_newer_card_pushes_the_oldest_into_the_tail() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        q.sync(&state(normals(1..=2), false), t0);
        let t1 = t0 + Duration::from_secs(1);
        q.sync(&state(normals(1..=3), false), t1);
        // the card that was on screen fades out; it is not expired, only folded
        assert_eq!(ids(&q), [3, 2, 1]);
        assert!(q.toasts.iter().find(|t| t.n.id == 1).unwrap().exiting());
        assert_eq!(tail_ids(&q), [1]);
        assert!(q.tick(t1 + EXIT).is_empty());
        assert_eq!(ids(&q), [3, 2]);
    }

    #[test]
    fn critical_is_outside_the_limit_and_has_no_timer() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        let mut ns = normals(1..=2);
        ns.push(notif(3, 3, Urgency::Critical));
        q.sync(&state(ns, false), t0);
        assert_eq!(ids(&q), [3, 2, 1]);
        assert!(q.tail.is_none());
        let crit = q.toasts.iter().find(|t| t.n.id == 3).unwrap();
        assert_eq!((crit.total, crit.running_since), (None, None));
    }

    #[test]
    fn the_tail_lingers_after_the_cards_then_expires_what_it_summed_up() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        q.sync(&state(normals(1..=4), false), t0);
        assert_eq!(tail_ids(&q), [1, 2]);
        let t1 = t0 + Duration::from_secs(5);
        assert_eq!(q.tick(t1), [3, 4]);
        // no timed card left: the full linger starts now
        assert_eq!(q.tail.as_ref().unwrap().running_since, Some(t1));
        assert_eq!(q.next_deadline(t1), Some(t1 + EXIT));
        q.tick(t1 + EXIT);
        assert_eq!(q.next_deadline(t1 + EXIT), Some(t1 + TAIL_LINGER));
        let t2 = t1 + TAIL_LINGER;
        assert_eq!(q.tick(t2), [1, 2]);
        assert!(q.tail.as_ref().unwrap().exiting());
        q.tick(t2 + EXIT);
        assert!(q.is_empty());
    }

    #[test]
    fn a_critical_card_does_not_hold_the_tail_forever() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        let mut ns = normals(1..=3);
        ns.push(notif(9, 9, Urgency::Critical));
        q.sync(&state(ns, false), t0);
        let t1 = t0 + Duration::from_secs(5);
        q.tick(t1);
        assert_eq!(q.tail.as_ref().unwrap().running_since, Some(t1));
    }

    #[test]
    fn the_tail_follows_the_centre_and_replacements() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        let ns = normals(1..=5);
        q.sync(&state(ns.clone(), false), t0);
        assert_eq!(tail_ids(&q), [1, 2, 3]);
        // 2 dismissed in the centre
        let mut st = state(ns.iter().filter(|n| n.id != 2).cloned().collect(), false);
        q.sync(&st, t0);
        assert_eq!(tail_ids(&q), [1, 3]);
        // 1 replaced by its app: it pops up again as a card, 4 is folded in its place
        st.notifications.retain(|n| n.id != 1);
        st.notifications.push(notif(1, 6, Urgency::Normal));
        st.last_seq = 6;
        q.sync(&st, t0);
        assert_eq!(tail_ids(&q), [3, 4]);
        assert!(ids(&q).starts_with(&[1, 5]));
        // do-not-disturb empties it
        st.dnd = true;
        q.sync(&st, t0);
        assert!(q.tail.is_none());
    }

    #[test]
    fn a_hovered_card_is_not_folded_and_closing_the_tail_expires_it() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        q.sync(&state(normals(1..=2), false), t0);
        q.set_hover(1, true, t0);
        q.sync(&state(normals(1..=3), false), t0);
        assert_eq!(ids(&q), [3, 2, 1]);
        assert!(!q.toasts.iter().any(|t| t.exiting()));
        assert!(q.tail.is_none());
        // the pointer leaves: back to two cards
        q.clear_hover(t0);
        q.sync(&state(normals(1..=4), false), t0);
        assert_eq!(tail_ids(&q), [1, 2]);
        assert_eq!(q.close_tail(t0), [1, 2]);
        assert!(q.close_tail(t0).is_empty());
    }

    #[test]
    fn hovering_the_tail_pauses_its_linger() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        q.sync(&state(normals(1..=3), false), t0);
        let t1 = t0 + Duration::from_secs(5);
        q.tick(t1);
        let t2 = t1 + Duration::from_secs(2);
        assert!(q.set_tail_hover(true, t2));
        assert!(!q.set_tail_hover(true, t2));
        assert!(q.tick(t1 + Duration::from_secs(60)).is_empty());
        let t3 = t1 + Duration::from_secs(60);
        assert!(q.clear_hover(t3));
        assert_eq!(q.next_deadline(t3), Some(t3 + Duration::from_secs(4)));
    }

    #[test]
    fn hover_pauses_and_resumes_with_the_time_left() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        q.sync(&state(vec![notif(1, 1, Urgency::Normal)], false), t0);
        q.set_hover(1, true, t0 + Duration::from_secs(2));
        let t = &q.toasts[0];
        assert_eq!(t.running_since, None);
        assert_eq!(t.remaining, Some(Duration::from_secs(3)));
        assert!(q.tick(t0 + Duration::from_secs(60)).is_empty());
        let t1 = t0 + Duration::from_secs(60);
        q.set_hover(1, false, t1);
        assert_eq!(q.next_deadline(t1), Some(t1 + Duration::from_secs(3)));
        assert_eq!(q.tick(t1 + Duration::from_secs(3)), [1]);
    }

    #[test]
    fn clearing_the_hover_resumes_every_timer() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        q.sync(&state(vec![notif(1, 1, Urgency::Normal), notif(2, 2, Urgency::Normal)], false), t0);
        q.set_hover(2, true, t0 + Duration::from_secs(1));
        assert!(q.is_hovered(2) && !q.is_hovered(1));
        let t1 = t0 + Duration::from_secs(3);
        assert!(q.clear_hover(t1));
        assert!(!q.clear_hover(t1));
        let two = q.toasts.iter().find(|t| t.n.id == 2).unwrap();
        assert_eq!((two.running_since, two.remaining), (Some(t1), Some(Duration::from_secs(4))));
        // the other card has 2 s left, the resumed one 4 s
        assert_eq!(q.next_deadline(t1), Some(t1 + Duration::from_secs(2)));
    }

    #[test]
    fn replace_restarts_the_timer_in_place() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        q.sync(&state(vec![notif(1, 1, Urgency::Normal)], false), t0);
        let t1 = t0 + Duration::from_secs(4);
        q.sync(&state(vec![notif(1, 2, Urgency::Normal)], false), t1);
        assert_eq!(q.toasts.len(), 1);
        assert_eq!(q.toasts[0].n.seq, 2);
        assert_eq!(q.next_deadline(t1), Some(t1 + Duration::from_secs(5)));
    }

    #[test]
    fn removal_expiry_and_dnd_make_cards_leave() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        q.sync(&state(vec![notif(1, 1, Urgency::Normal), notif(2, 2, Urgency::Critical)], false), t0);
        // dismissed elsewhere
        q.sync(&state(vec![notif(2, 2, Urgency::Critical)], false), t0);
        assert!(q.toasts.iter().find(|t| t.n.id == 1).unwrap().exiting());
        // dnd keeps only critical ones
        let mut q = Queue::new(0);
        q.sync(&state(vec![notif(1, 1, Urgency::Normal), notif(2, 2, Urgency::Critical)], false), t0);
        q.sync(&state(vec![notif(1, 1, Urgency::Normal), notif(2, 2, Urgency::Critical)], true), t0);
        assert!(q.toasts.iter().find(|t| t.n.id == 1).unwrap().exiting());
        assert!(!q.toasts.iter().find(|t| t.n.id == 2).unwrap().exiting());
        q.tick(t0 + EXIT);
        assert_eq!(ids(&q), [2]);
        // marked expired by the service
        let mut gone = notif(2, 2, Urgency::Critical);
        gone.expired = true;
        q.sync(&state(vec![gone], true), t0);
        q.tick(t0 + EXIT * 2);
        assert!(q.is_empty());
    }

    #[test]
    fn dnd_notifications_never_pop_later() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        q.sync(&state(vec![notif(1, 1, Urgency::Normal)], true), t0);
        assert!(q.is_empty());
        q.sync(&state(vec![notif(1, 1, Urgency::Normal)], false), t0);
        assert!(q.is_empty());
    }

    /// "Notifications do not start to go until I point at them": a card that came up under the
    /// pointer, or where a new surface thought the pointer was, was held until a real visit.
    #[test]
    fn only_a_moving_pointer_holds_a_card() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        q.sync(&state(vec![notif(1, 1, Urgency::Normal)], false), t0);
        let mut hand = Hand::default();
        // painted under a place the surface only remembers: no sight of the pointer at all
        assert!(!hand.over(1, true));
        // it appears under a resting pointer: the compositor tells its place, again and again
        assert_eq!(hand.seen((200., 1000.)), None);
        assert_eq!(hand.seen((200., 1000.)), None);
        assert!(q.is_running());
        assert_eq!(q.tick(t0 + Duration::from_secs(5)), [1]);

        // moved on the card: held, until it leaves
        q.sync(&state(vec![notif(2, 2, Urgency::Normal)], false), t0);
        hand.over(1, false);
        hand.over(2, true);
        let held = hand.seen((201., 1000.));
        assert_eq!(held, Some(2));
        q.set_hover(2, true, t0);
        assert!(q.tick(t0 + Duration::from_secs(60)).is_empty());
        assert!(hand.over(2, false), "going off always lets go");
        assert_eq!(hand.seen((900., 100.)), None);
        // gone from the surface and back: the first sight is no move
        hand.over(2, true);
        hand.left();
        assert_eq!(hand.seen((300., 1000.)), None);
        assert_eq!(hand.seen((301., 1000.)), Some(2));
    }

    /// Board Toasts: "now" on the cards that pass, "14:51" on the one that needs you.
    #[test]
    fn times_on_the_cards() {
        let now = chrono::Local::now();
        let at = |s: i64| Notification { received: now - chrono::Duration::seconds(s), ..notif(1, 1, Urgency::Normal) };
        assert_eq!(time_label(&at(5), true, now), "now");
        assert_eq!(time_label(&at(65), true, now), "1 min");
        assert_eq!(time_label(&at(-30), true, now), "now", "clock skew");
        assert_eq!(time_label(&at(65), false, now), at(65).received.format("%H:%M").to_string());
    }

    #[test]
    fn hidden_cards_do_not_run_out() {
        let t0 = Instant::now();
        let sec = Duration::from_secs;
        let mut q = Queue::new(0);
        q.sync(&state(normals(1..=3), false), t0);
        assert_eq!(q.toasts[0].left(t0 + sec(1)), Some(0.8));
        assert!(q.set_paused(true, t0 + sec(1)) && !q.set_paused(true, t0 + sec(1)));
        // one that arrives meanwhile waits too
        q.sync(&state(normals(1..=4), false), t0 + sec(2));
        assert!(!q.is_running());
        assert!(q.tick(t0 + sec(60)).is_empty());
        assert!(q.set_paused(false, t0 + sec(60)));
        assert!(q.is_running());
        assert_eq!(q.tick(t0 + sec(64)), [3], "3 had 4 s left, 4 all of its 5");
    }

    #[test]
    fn a_device_battery_at_ten_percent_is_a_white_card() {
        let t0 = Instant::now();
        let mut q = Queue::new(0);
        let mut ns = normals(1..=3);
        ns[0].category = Some("device.battery.critical".into());
        ns[0].expire_timeout_ms = Some(3000);
        q.sync(&state(ns, false), t0);
        assert!(q.tail.is_none(), "not counted, not folded");
        assert!(q.toasts.iter().find(|t| t.n.id == 1).unwrap().total.is_none());
    }
}
