//! Cycling an app's windows from its dock button ("Dock — several windows of one app":
//! "Click the icon cycles through the app's windows in MRU order; … scroll on the icon
//! cycles too").
//!
//! Plain MRU would only ever flip between the two newest windows (focusing B makes it the
//! most recent, so the next click goes back to A). A cycle therefore walks a snapshot of the
//! MRU order taken when it starts, and keeps walking it while every focus change is its own;
//! a window focused some other way starts a new cycle from the then-current MRU order. The
//! snapshot is app-wide (a [`Global`]) because both the dock button and the preview's copy of
//! it ([`crate::preview`]) step it.

use ashd_niri::{NiriState, niri_ipc::Action};
use ashd_shell_core::ShellHandle;
use gpui::{App, Entity, Global};

/// The cycle in progress.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cycle {
    /// `DockItem::key` of the app being cycled.
    pub key: String,
    /// The MRU order at the start (windows opened since are appended, closed ones dropped).
    pub order: Vec<u64>,
    /// The window the cycle focused last.
    pub last: u64,
}

/// The next window of a cycle `steps` away (negative: backwards) and the cycle after it.
///
/// `mru` is the app's windows, most recently focused first; `focused` the globally focused
/// window. An app that does not have the focus gets its most recent window first, whatever
/// the direction.
pub fn step(prev: Option<&Cycle>, key: &str, mru: &[u64], focused: Option<u64>, steps: i32) -> Option<(u64, Cycle)> {
    let first = *mru.first()?;
    let Some(current) = focused.filter(|f| mru.contains(f)) else {
        return Some((first, Cycle { key: key.into(), order: mru.to_vec(), last: first }));
    };
    let order = match prev {
        Some(c) if c.key == key && c.last == current => {
            let mut order: Vec<u64> = c.order.iter().copied().filter(|id| mru.contains(id)).collect();
            order.extend(mru.iter().copied().filter(|id| !c.order.contains(id)));
            order
        }
        _ => mru.to_vec(),
    };
    let at = order.iter().position(|id| *id == current).unwrap_or(0) as i32;
    let next = order[(at + steps).rem_euclid(order.len() as i32) as usize];
    Some((next, Cycle { key: key.into(), order, last: next }))
}

#[derive(Default)]
struct CycleState(Option<Cycle>);

impl Global for CycleState {}

/// Focus the window of `key`'s cycle `steps` away; `false` when the app has no window.
pub fn cycle(shell: &ShellHandle, niri: &Entity<NiriState>, key: &str, mru: &[u64], steps: i32, cx: &mut App) -> bool {
    let focused = crate::model::current_window(niri.read(cx));
    let prev = cx.try_global::<CycleState>().and_then(|c| c.0.clone());
    let Some((id, next)) = step(prev.as_ref(), key, mru, focused, steps) else { return false };
    cx.set_global(CycleState(Some(next)));
    focus_window(shell, niri.read(cx), id, cx);
    true
}

/// Focus window `id`: niri switches to its workspace (the workspace spring); on a canvas
/// workspace the view also flies to it.
pub fn focus_window(shell: &ShellHandle, niri: &NiriState, id: u64, cx: &App) {
    shell.niri_action(Action::FocusWindow { id }, cx);
    let canvas = niri.windows.get(&id).and_then(|w| w.workspace_id).is_some_and(|ws| niri.is_canvas(ws));
    if canvas {
        shell.niri_action(Action::CanvasFlyToWindow { id: Some(id) }, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Click after click: every window once, in the MRU order of the first click.
    #[test]
    fn clicks_walk_the_mru_snapshot() {
        // windows 3 (focused), 1, 2 — most recent first
        let (mut mru, mut focused, mut prev) = (vec![3, 1, 2], Some(3), None::<Cycle>);
        let mut seen = Vec::new();
        for _ in 0..4 {
            let (id, c) = step(prev.as_ref(), "kitty", &mru, focused, 1).unwrap();
            seen.push(id);
            // niri focuses it: it becomes the most recent
            mru.retain(|w| *w != id);
            mru.insert(0, id);
            focused = Some(id);
            prev = Some(c);
        }
        assert_eq!(seen, vec![1, 2, 3, 1]);
    }

    #[test]
    fn an_app_without_the_focus_gets_its_newest_window() {
        let (id, c) = step(None, "kitty", &[5, 4], Some(99), 1).unwrap();
        assert_eq!((id, c.last), (5, 5));
        let (id, _) = step(None, "kitty", &[5, 4], None, -1).unwrap();
        assert_eq!(id, 5);
        assert!(step(None, "kitty", &[], Some(1), 1).is_none());
    }

    #[test]
    fn wheel_goes_both_ways() {
        let (id, c) = step(None, "zen", &[1, 2, 3], Some(1), -1).unwrap();
        assert_eq!(id, 3);
        let (id, _) = step(Some(&c), "zen", &[3, 1, 2], Some(3), 1).unwrap();
        assert_eq!(id, 1);
    }

    #[test]
    fn focus_from_elsewhere_restarts_the_cycle() {
        let (_, c) = step(None, "kitty", &[1, 2, 3], Some(1), 1).unwrap();
        assert_eq!(c.last, 2);
        // the user focused 3 with the keyboard: a new snapshot from the MRU order 3, 2, 1
        let (id, c) = step(Some(&c), "kitty", &[3, 2, 1], Some(3), 1).unwrap();
        assert_eq!((id, c.order.clone()), (2, vec![3, 2, 1]));
        // another app's cycle never continues this one
        let (id, _) = step(Some(&c), "zen", &[7, 8], Some(7), 1).unwrap();
        assert_eq!(id, 8);
    }

    #[test]
    fn windows_that_come_and_go_join_and_leave_the_snapshot() {
        let (_, c) = step(None, "kitty", &[1, 2, 3], Some(1), 1).unwrap(); // → 2
        // 3 closed, 9 opened (not focused)
        let (id, c) = step(Some(&c), "kitty", &[2, 1, 9], Some(2), 1).unwrap();
        assert_eq!((id, c.order.clone()), (9, vec![1, 2, 9]));
    }
}
