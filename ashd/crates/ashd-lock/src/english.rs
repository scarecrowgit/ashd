//! The keyboard layout while the screen is locked: English when the lock appears (a password
//! typed in the Russian layout fails), the one from before the lock again on unlock.
//!
//! A Wayland client cannot choose the layout, so this asks niri over its IPC socket
//! (`$NIRI_SOCKET`): `KeyboardLayouts` for the names and the active one, then the action
//! `SwitchLayout { Index }`, one of the few niri accepts while locked. The layout mark on the
//! lock follows by itself: niri tells the focused surface about the new group.
//!
//! Everything runs on a thread of its own and is best effort. No socket, no answer, no English
//! layout: nothing changes, and neither locking nor unlocking ever waits for niri (only the
//! process, with the session already unlocked, gives it [`GRACE`] to put the layout back).

use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::Duration,
};

use niri_ipc::{Action, KeyboardLayouts, LayoutSwitchTarget, Request, Response, socket::Socket};

/// How long the finished locker waits for the layout to be back.
const GRACE: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Locked,
    Unlocked,
}

pub struct English {
    steps: Option<Sender<Step>>,
    /// Closed when the thread is through.
    done: Receiver<()>,
}

impl English {
    /// Start before the lock is asked for, so that the layout seen is the one in use then.
    pub fn start() -> Self {
        let (steps, rx) = channel();
        let (done_tx, done) = channel::<()>();
        let spawned = std::thread::Builder::new().name("ashd-lock-layout".into()).spawn(move || {
            let _done = done_tx;
            match Socket::connect() {
                Ok(socket) => run(&mut Niri(socket), &rx),
                Err(e) => tracing::info!("the keyboard layout stays as it is: {e}"),
            }
        });
        if let Err(e) = spawned {
            tracing::warn!("keyboard layout: no worker thread: {e}");
        }
        Self { steps: Some(steps), done }
    }

    /// The session is locked. Before that nothing changes: the lock may still be refused.
    pub fn locked(&self) {
        self.step(Step::Locked);
    }

    /// The user is in (or niri ended the lock): put the layout back.
    pub fn unlocked(&self) {
        self.step(Step::Unlocked);
    }

    fn step(&self, step: Step) {
        // The thread is gone when there is nothing to do.
        if let Some(tx) = &self.steps {
            let _ = tx.send(step);
        }
    }

    /// Give the thread a moment to finish.
    pub fn finish(mut self) {
        self.steps = None;
        if self.done.recv_timeout(GRACE) == Err(RecvTimeoutError::Timeout) {
            tracing::warn!("niri did not answer in time, the keyboard layout may still be English");
        }
    }
}

trait Compositor {
    fn layouts(&mut self) -> Option<KeyboardLayouts>;
    fn switch(&mut self, index: u8);
}

struct Niri(Socket);

impl Compositor for Niri {
    fn layouts(&mut self) -> Option<KeyboardLayouts> {
        match self.0.send(Request::KeyboardLayouts) {
            Ok(Ok(Response::KeyboardLayouts(l))) => Some(l),
            other => {
                tracing::warn!("niri does not say its keyboard layouts: {other:?}");
                None
            }
        }
    }

    fn switch(&mut self, index: u8) {
        let action = Action::SwitchLayout { layout: LayoutSwitchTarget::Index(index) };
        match self.0.send(Request::Action(action)) {
            Ok(Ok(_)) => tracing::info!("keyboard layout {index}"),
            other => tracing::warn!("niri did not switch the keyboard layout: {other:?}"),
        }
    }
}

fn run(niri: &mut impl Compositor, steps: &Receiver<Step>) {
    let Some(before) = niri.layouts() else { return };
    if steps.recv() != Ok(Step::Locked) {
        return;
    }
    let Some(english) = english(&before) else { return };
    if english != before.current_idx {
        niri.switch(english);
    }
    if steps.recv() != Ok(Step::Unlocked) {
        return;
    }
    // Whatever was switched by hand meanwhile. Other layouts than before (the configuration
    // changed): the old number means nothing any more.
    if let Some(now) = niri.layouts()
        && now.names == before.names
        && now.current_idx != before.current_idx
    {
        niri.switch(before.current_idx);
    }
}

/// The English layout to type a password in: the active one if it is English, else the first.
fn english(l: &KeyboardLayouts) -> Option<u8> {
    let is = |i: usize| l.names.get(i).is_some_and(|n| is_english(n));
    let current = usize::from(l.current_idx);
    let found = if is(current) { Some(current) } else { (0..l.names.len()).find(|i| is(*i)) };
    found.and_then(|i| u8::try_from(i).ok())
}

/// xkb's description ("English (US)", "English (Dvorak)"), or a bare layout code.
fn is_english(name: &str) -> bool {
    let name = name.trim().to_lowercase();
    name.split(|c: char| !c.is_alphabetic()).next() == Some("english") || matches!(name.as_str(), "us" | "gb")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layouts(names: &[&str], current_idx: u8) -> KeyboardLayouts {
        KeyboardLayouts { names: names.iter().map(|n| n.to_string()).collect(), current_idx }
    }

    #[derive(Default)]
    struct Fake {
        now: Option<KeyboardLayouts>,
        /// What the user picks by hand while locked: applied when the layouts are asked again.
        by_hand: Option<KeyboardLayouts>,
        asked: u32,
        switched: Vec<u8>,
    }

    impl Compositor for Fake {
        fn layouts(&mut self) -> Option<KeyboardLayouts> {
            self.asked += 1;
            if self.asked == 2
                && let Some(l) = self.by_hand.take()
            {
                self.now = Some(l);
            }
            self.now.clone()
        }
        fn switch(&mut self, index: u8) {
            self.switched.push(index);
            if let Some(l) = &mut self.now {
                l.current_idx = index;
            }
        }
    }

    fn ran(mut fake: Fake, steps: &[Step]) -> Fake {
        let (tx, rx) = channel();
        for s in steps {
            tx.send(*s).unwrap();
        }
        drop(tx);
        run(&mut fake, &rx);
        fake
    }

    const FULL: [Step; 2] = [Step::Locked, Step::Unlocked];

    #[test]
    fn english_is_found_by_its_name() {
        assert_eq!(english(&layouts(&["English (US)", "Russian"], 1)), Some(0));
        assert_eq!(english(&layouts(&["Russian", "English (US)"], 0)), Some(1), "not simply the first");
        assert_eq!(english(&layouts(&["Russian", "German", "us"], 0)), Some(2));
        assert_eq!(english(&layouts(&["English (US)", "Russian", "English (Dvorak)"], 2)), Some(2), "English already");
        assert_eq!(english(&layouts(&["Russian", "German"], 1)), None);
        assert_eq!(english(&layouts(&[], 0)), None);
        assert!(!is_english("Russian (with US punctuation)") && !is_english("Cherokee"));
    }

    #[test]
    fn russian_becomes_english_and_comes_back() {
        let f = ran(Fake { now: Some(layouts(&["English (US)", "Russian"], 1)), ..Fake::default() }, &FULL);
        assert_eq!(f.switched, [0, 1]);
    }

    #[test]
    fn a_switch_by_hand_while_locked_is_undone() {
        let names = ["English (US)", "Russian"];
        let f = ran(Fake { now: Some(layouts(&names, 0)), by_hand: Some(layouts(&names, 1)), ..Fake::default() }, &FULL);
        assert_eq!(f.switched, [0], "English before, English after");
        let f = ran(Fake { now: Some(layouts(&names, 1)), by_hand: Some(layouts(&names, 1)), ..Fake::default() }, &FULL);
        assert_eq!(f.switched, [0], "already back");
    }

    #[test]
    fn nothing_changes_without_english_an_answer_or_a_lock() {
        assert!(ran(Fake { now: Some(layouts(&["Russian", "German"], 0)), ..Fake::default() }, &FULL).switched.is_empty());
        assert!(ran(Fake::default(), &FULL).switched.is_empty());
        let two = || Fake { now: Some(layouts(&["English (US)", "Russian"], 1)), ..Fake::default() };
        assert!(ran(two(), &[]).switched.is_empty(), "the lock was refused");
        assert_eq!(ran(two(), &[Step::Locked]).switched, [0], "still locked when the locker ends");
    }

    #[test]
    fn a_new_configuration_is_left_alone() {
        let f = Fake { now: Some(layouts(&["English (US)", "Russian"], 1)), by_hand: Some(layouts(&["German", "English (US)"], 0)), ..Fake::default() };
        assert_eq!(ran(f, &FULL).switched, [0]);
    }
}
