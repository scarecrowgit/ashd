//! Whether the bar and the rail are in sight, for what stands next to them in the passive overlay
//! (toasts, the capture's card, the OSD): over a fullscreen window both are hidden, and the
//! compositor slides one in while the pointer rests at its edge (`edge-reveal`, the fork's
//! `ASHD-FORK.md`). The cards then stand in the corner of the screen and make room when a panel
//! comes in.
//!
//! niri says over IPC which edges are revealed (`EdgeRevealChanged`) and, apart from that, whether a
//! fullscreen window covers the panels at all. Uncovered panels are in sight without being revealed,
//! so the two are read together, and as they come in events of their own, a reveal that ends counts
//! only after [`SETTLE`]: the cards do not start for the corner when it ended because the window
//! left fullscreen.
//!
//! An older niri does not tell the edges, and [`Edges`] guesses: a covered panel never has the
//! pointer and a revealed one slides in under it, so the pointer entering the bar's or the rail's
//! surface is a reveal, which ends [`HIDE_DELAY`] after no layer surface has the pointer or the
//! keyboard any more. That misses a reveal without an event for the panel: under a hidden cursor,
//! under another surface, or when the pointer never left a panel that turned back.
//!
//! [`ShellHandle::passive_place`] and [`offset`] read it; the way there takes the rules' move
//! timing (420 ms).

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, App, Bounds, DisplayId, Element, ElementId, Entity, Global, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, MouseExitEvent, MouseMoveEvent, Pixels, Point, Styled as _, Task, Window, canvas, point, px,
};
use ashd_niri::niri_ipc::Edge;
use ashd_tokens::motion::{EASE_MOVE, lumen};
use ashd_ui::presence::{Timing, Tween};

use crate::{Shell, Spot, SurfaceKind, frame, overlay, place::Place};

/// `edge-reveal { hide-delay-ms }` of the generated niri config (`modules/desktop/niri/layout.nix`).
const HIDE_DELAY: Duration = Duration::from_millis(400);

/// How long niri's other events (workspaces, windows, the overview) may take to say that the panels
/// are not covered any more, after it said that no edge is revealed. Too short to be seen.
const SETTLE: Duration = Duration::from_millis(50);

/// How much of the bar and the rail is in sight: 1 in place, 0 out.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sight {
    pub bar: f32,
    pub rail: f32,
}

impl Sight {
    pub const FULL: Self = Self { bar: 1., rail: 1. };
}

/// What the shell knows about one display's edges. No GPUI, no clock of its own.
#[derive(Default)]
struct Edges {
    /// A fullscreen window covers the panels.
    covered: bool,
    /// What niri says is revealed over it, (bar, rail). `None`: it does not say.
    told: Option<(bool, bool)>,
    /// Revealed over it.
    bar: bool,
    rail: bool,
    /// The shell's surfaces that have the pointer / the keyboard.
    pointer: HashSet<SurfaceKind>,
    keyboard: HashSet<SurfaceKind>,
    /// Since when nothing holds the revealed panels, or niri has taken one back.
    left_at: Option<Instant>,
}

impl Edges {
    fn cover(&mut self, covered: bool, now: Instant) {
        if self.covered != covered {
            self.covered = covered;
            (self.bar, self.rail) = self.told.unwrap_or_default();
        }
        self.hold(now);
    }

    fn tell(&mut self, told: Option<(bool, bool)>, now: Instant) {
        self.told = told;
        let (bar, rail) = told.unwrap_or_default();
        self.bar |= bar;
        self.rail |= rail;
        self.hold(now);
    }

    fn pointer(&mut self, kind: SurfaceKind, on: bool, now: Instant) {
        let entered = on && self.pointer.insert(kind);
        if !on {
            self.pointer.remove(&kind);
        }
        // A covered panel cannot be entered: it has slid in.
        if entered && self.covered && self.told.is_none() {
            match kind {
                SurfaceKind::Bar => self.bar = true,
                SurfaceKind::Rail => self.rail = true,
                _ => {}
            }
        }
        self.hold(now);
    }

    fn keyboard(&mut self, kind: SurfaceKind, on: bool, now: Instant) {
        if on {
            self.keyboard.insert(kind);
        } else {
            self.keyboard.remove(&kind);
        }
        self.hold(now);
    }

    /// The hide delay starts when the last hold is gone, and is forgotten with a new one.
    fn hold(&mut self, now: Instant) {
        let held = match self.told {
            Some(told) => told == (self.bar, self.rail),
            None => !self.pointer.is_empty() || !self.keyboard.is_empty(),
        };
        self.left_at = match (self.bar || self.rail) && !held {
            true => self.left_at.or(Some(now)),
            false => None,
        };
    }

    /// When [`Self::tick`] has something to do.
    fn deadline(&self) -> Option<Instant> {
        self.left_at.map(|t| t + if self.told.is_some() { SETTLE } else { HIDE_DELAY })
    }

    fn tick(&mut self, now: Instant) {
        if self.deadline().is_some_and(|d| now >= d) {
            (self.bar, self.rail) = self.told.unwrap_or_default();
            self.left_at = None;
        }
    }

    /// (bar, rail) are in sight.
    fn shown(&self) -> (bool, bool) {
        (!self.covered || self.bar, !self.covered || self.rail)
    }
}

struct Display {
    edges: Edges,
    bar: Tween,
    rail: Tween,
    timer: Option<Task<()>>,
}

#[derive(Default)]
struct AllEdges(HashMap<DisplayId, Display>);

impl Global for AllEdges {}

/// Change what is known about `display`, start the way to the new places, and wake the hide timer.
fn update(display: DisplayId, cx: &mut App, change: impl FnOnce(&mut Edges, Instant)) {
    let mut change = Some(change);
    apply(display, cx, &mut |e, now| {
        if let Some(change) = change.take() {
            change(e, now);
        }
    });
}

fn apply(display: DisplayId, cx: &mut App, change: &mut dyn FnMut(&mut Edges, Instant)) {
    let now = Instant::now();
    let d = cx.default_global::<AllEdges>().0.entry(display).or_insert_with(|| Display {
        edges: Edges::default(),
        bar: Tween::new(1., now),
        rail: Tween::new(1., now),
        timer: None,
    });
    let deadline = d.edges.deadline();
    change(&mut d.edges, now);
    let (bar, rail) = d.edges.shown();
    tracing::debug!("edges: covered {}, bar {bar}, rail {rail}, told {:?}, pointer {:?}, keyboard {:?}", d.edges.covered, d.edges.told, d.edges.pointer, d.edges.keyboard);
    let timing = Timing::new(lumen::MOVE, EASE_MOVE);
    let moved = [(&mut d.bar, bar), (&mut d.rail, rail)].into_iter().fold(false, |moved, (tween, shown)| {
        let to = if shown { 1. } else { 0. };
        let new = tween.target() != to;
        tween.go(to, timing, 1., now);
        moved | new
    });
    let next = d.edges.deadline();
    if next != deadline {
        d.timer = None;
        if let Some(at) = next {
            let timer = cx.spawn(async move |cx| {
                cx.background_executor().timer(at.saturating_duration_since(Instant::now())).await;
                cx.update(|cx| apply(display, cx, &mut |e, now| e.tick(now)));
            });
            if let Some(d) = cx.global_mut::<AllEdges>().0.get_mut(&display) {
                d.timer = Some(timer);
            }
        }
    }
    if moved {
        overlay::repaint_passive(display, cx);
    }
}

/// Look at niri's windows and the open modal again.
fn look(shell: &Entity<Shell>, cx: &mut App) {
    let s = shell.read(cx);
    let niri = s.services.niri.state.read(cx);
    let modal = s.modal.is_some();
    let displays: Vec<(DisplayId, bool, Option<(bool, bool)>)> = s
        .displays
        .values()
        .map(|d| {
            // The overview shows the panels, also from a fullscreen workspace.
            let output = d.info.output.as_deref();
            let covered = !niri.overview_open && output.is_some_and(|o| frame::is_fullscreen(niri, o));
            let told = output.and_then(|o| niri.revealed_edges(o)).map(|e| (e.contains(&Edge::Bottom), e.contains(&Edge::Left)));
            (d.info.id, covered, told)
        })
        .collect();
    for (id, covered, told) in displays {
        let known = cx.try_global::<AllEdges>().and_then(|e| e.0.get(&id));
        let was = known.map_or((false, false, None), |d| {
            (d.edges.covered, d.edges.keyboard.contains(&SurfaceKind::OverlayModal), d.edges.told)
        });
        if (covered, modal, told) != was {
            update(id, cx, |e, now| {
                e.keyboard(SurfaceKind::OverlayModal, modal, now);
                e.tell(told, now);
                e.cover(covered, now);
            });
        }
    }
}

pub(crate) fn wire(shell: &Entity<Shell>, cx: &mut App) {
    let niri = shell.read(cx).services.niri.state.clone();
    let weak = shell.downgrade();
    cx.observe(&niri, move |_, cx| {
        if let Some(s) = weak.upgrade() {
            look(&s, cx);
        }
    })
    .detach();
    cx.observe(shell, |s, cx| look(&s, cx)).detach();
}

/// The scratchpad has (or lost) the keyboard: while it has, the compositor keeps a revealed panel.
pub(crate) fn keyboard(display: DisplayId, kind: SurfaceKind, on: bool, cx: &mut App) {
    let known = cx.try_global::<AllEdges>().and_then(|e| e.0.get(&display)).is_some_and(|d| d.edges.keyboard.contains(&kind));
    if known != on {
        cx.defer(move |cx| update(display, cx, |e, now| e.keyboard(kind, on, now)));
    }
}

/// A surface is gone: it says no more that the pointer or the keyboard left it.
pub(crate) fn closed(display: DisplayId, kind: SurfaceKind, cx: &mut App) {
    if cx.try_global::<AllEdges>().is_some_and(|e| e.0.contains_key(&display)) {
        update(display, cx, |e, now| {
            e.pointer(kind, false, now);
            e.keyboard(kind, false, now);
        });
    }
}

/// Child of every surface: tells when the pointer comes to it and leaves it.
pub(crate) fn pointer_watch(display: DisplayId, kind: SurfaceKind) -> impl IntoElement {
    let known = move |cx: &App| {
        cx.try_global::<AllEdges>().and_then(|e| e.0.get(&display)).is_some_and(|d| d.edges.pointer.contains(&kind))
    };
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                // The far-away move of `pointer_exit_reset` is not a pointer.
                if phase == gpui::DispatchPhase::Capture && ev.position.x > px(-10_000.) && !known(cx) {
                    cx.defer(move |cx| update(display, cx, |e, now| e.pointer(kind, true, now)));
                }
            });
            window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                if phase == gpui::DispatchPhase::Capture {
                    cx.defer(move |cx| update(display, cx, |e, now| e.pointer(kind, false, now)));
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// How much of the panels is in sight now, on the way included.
pub fn sight(display: DisplayId, cx: &App) -> Sight {
    let now = Instant::now();
    cx.try_global::<AllEdges>()
        .and_then(|e| e.0.get(&display))
        .map_or(Sight::FULL, |d| Sight { bar: d.bar.value(now), rail: d.rail.value(now) })
}

/// The cards are on their way: the passive overlay asks for the next frame.
pub(crate) fn moving(display: DisplayId, cx: &App) -> bool {
    let now = Instant::now();
    cx.try_global::<AllEdges>()
        .and_then(|e| e.0.get(&display))
        .is_some_and(|d| d.bar.is_animating(now) || d.rail.is_animating(now))
}

/// Draws `child`, laid out at [`crate::ShellHandle::rest_place`], where it stands now. For content
/// with layout animations of its own (`flip`): to them this is no move, as scrolling is none.
pub fn glide(display: DisplayId, spot: Spot, child: impl IntoElement) -> Glide {
    Glide { display, spot, child: Some(child.into_any_element()) }
}

pub struct Glide {
    display: DisplayId,
    spot: Spot,
    child: Option<AnyElement>,
}

impl Element for Glide {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, AnyElement) {
        let mut el = self.child.take().expect("request_layout runs once");
        (el.request_layout(window, cx), el)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, el: &mut AnyElement, window: &mut Window, cx: &mut App) {
        let offset = offset(self.spot, sight(self.display, cx), ashd_ui::theme(cx).bar_h);
        window.with_element_offset(offset, |window| el.prepaint(window, cx));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, el: &mut AnyElement, _: &mut (), window: &mut Window, cx: &mut App) {
        el.paint(window, cx);
    }
}

/// From the place next to the panels to the place now.
fn offset(spot: Spot, sight: Sight, bar_h: Pixels) -> Point<Pixels> {
    let rest = Place { left: px(0.), bottom: px(0.), width: px(0.), max_height: px(0.) };
    let now = rest.seen(spot, sight, bar_h);
    point(now.left, -now.bottom)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    /// One number in two places: the config niri runs with and the copy here. (Not in a checkout of
    /// `ashd/` alone.)
    #[test]
    fn the_hide_delay_is_niris() {
        for file in ["/../../../modules/desktop/niri/layout.nix", "/../../xtask/assets/nested-niri-fullscreen.kdl"] {
            let Ok(text) = std::fs::read_to_string(format!("{}{file}", env!("CARGO_MANIFEST_DIR"))) else { continue };
            let found: Vec<u64> =
                text.lines().filter_map(|l| l.trim().strip_prefix("hide-delay-ms ")).map(|v| v.trim().parse().unwrap()).collect();
            assert_eq!(found, [HIDE_DELAY.as_millis() as u64], "{file}");
        }
    }

    #[test]
    fn the_four_states() {
        let t = Instant::now();
        let mut e = Edges::default();
        assert_eq!(e.shown(), (true, true), "no fullscreen window: both are there");
        e.pointer(SurfaceKind::Bar, true, t);
        e.pointer(SurfaceKind::Bar, false, t);
        assert_eq!((e.shown(), e.deadline()), ((true, true), None), "the pointer on the bar means nothing then");
        e.cover(true, t);
        assert_eq!(e.shown(), (false, false));
        e.pointer(SurfaceKind::Bar, true, t);
        assert_eq!(e.shown(), (true, false), "only the bar came in");
        e.cover(false, t);
        e.cover(true, t);
        e.pointer(SurfaceKind::Bar, false, t);
        e.pointer(SurfaceKind::Rail, true, t);
        assert_eq!(e.shown(), (false, true), "only the rail");
        e.cover(false, t);
        assert_eq!((e.shown(), e.deadline()), ((true, true), None));
    }

    #[test]
    fn a_revealed_panel_goes_after_the_compositors_delay() {
        let t = Instant::now();
        let mut e = Edges::default();
        e.cover(true, t);
        e.pointer(SurfaceKind::Bar, true, t);
        e.tick(t + ms(5000));
        assert_eq!(e.shown(), (true, false), "it stays under the pointer");
        e.pointer(SurfaceKind::Bar, false, t + ms(5000));
        assert_eq!(e.deadline(), Some(t + ms(5400)));
        e.tick(t + ms(5399));
        assert_eq!(e.shown(), (true, false));
        // on to a toast: every layer surface holds it
        e.pointer(SurfaceKind::OverlayPassive, true, t + ms(5399));
        assert_eq!(e.deadline(), None);
        e.pointer(SurfaceKind::OverlayPassive, false, t + ms(6000));
        e.tick(t + ms(6400));
        assert_eq!(e.shown(), (false, false));
        assert_eq!(e.deadline(), None);
    }

    #[test]
    fn a_popup_with_the_keyboard_holds_it() {
        let t = Instant::now();
        let mut e = Edges::default();
        e.cover(true, t);
        e.keyboard(SurfaceKind::OverlayModal, true, t);
        assert_eq!(e.shown(), (false, false), "a popup alone reveals nothing");
        e.keyboard(SurfaceKind::OverlayModal, false, t);
        assert_eq!(e.deadline(), None);
        e.pointer(SurfaceKind::Bar, true, t);
        e.keyboard(SurfaceKind::OverlayModal, true, t);
        e.pointer(SurfaceKind::Bar, false, t);
        assert_eq!(e.deadline(), None);
        e.keyboard(SurfaceKind::OverlayModal, false, t + ms(100));
        assert_eq!(e.deadline(), Some(t + ms(500)));
    }

    /// niri tells the reveals: the pointer and the keyboard say nothing about them then.
    #[test]
    fn what_niri_tells_counts() {
        let t = Instant::now();
        let mut e = Edges::default();
        e.pointer(SurfaceKind::Bar, true, t);
        e.tell(Some((false, false)), t);
        e.cover(true, t);
        assert_eq!(e.shown(), (false, false));
        // the bar turned back under the pointer, which never left it
        e.tell(Some((true, false)), t);
        assert_eq!(e.shown(), (true, false));
        e.pointer(SurfaceKind::Bar, false, t);
        e.tick(t + ms(5000));
        assert_eq!((e.shown(), e.deadline()), ((true, false), None), "a hidden cursor at the edge holds it");
        // the rail in the corner, where the bar has the pointer
        e.tell(Some((true, true)), t);
        assert_eq!(e.shown(), (true, true));
        e.pointer(SurfaceKind::OverlayPassive, true, t);
        e.tell(Some((true, false)), t);
        assert_eq!(e.deadline(), Some(t + SETTLE), "one of them goes, whatever has the pointer");
        e.tick(t + SETTLE);
        assert_eq!((e.shown(), e.deadline()), ((true, false), None));
        e.pointer(SurfaceKind::Rail, true, t);
        assert_eq!(e.shown(), (true, false), "nothing is guessed");
    }

    /// "Not revealed" and "not covered" are two events: in both orders the panels stay in sight.
    #[test]
    fn leaving_fullscreen_is_no_way_into_the_corner() {
        let t = Instant::now();
        let revealed = || {
            let mut e = Edges::default();
            e.cover(true, t);
            e.tell(Some((true, true)), t);
            e
        };
        let mut e = revealed();
        e.tell(Some((false, false)), t);
        assert_eq!(e.shown(), (true, true));
        e.tick(t + ms(49));
        e.cover(false, t + ms(49));
        assert_eq!((e.shown(), e.deadline()), ((true, true), None));
        let mut e = revealed();
        e.cover(false, t);
        assert_eq!(e.shown(), (true, true));
        e.tell(Some((false, false)), t + ms(20));
        e.tick(t + ms(500));
        assert_eq!((e.shown(), e.deadline()), ((true, true), None));
        // and the next window covers them from the start
        e.cover(true, t + ms(600));
        assert_eq!(e.shown(), (false, false));
        // an older niri behind the same socket again
        e.tell(None, t + ms(700));
        e.pointer(SurfaceKind::Rail, true, t + ms(700));
        assert_eq!(e.shown(), (false, true));
    }

    /// A window that goes fullscreen under the pointer on the bar: the bar leaves, and only an
    /// entry after that is a reveal.
    #[test]
    fn being_there_before_is_not_a_reveal() {
        let t = Instant::now();
        let mut e = Edges::default();
        e.pointer(SurfaceKind::Bar, true, t);
        e.cover(true, t);
        e.pointer(SurfaceKind::Bar, true, t);
        assert_eq!(e.shown(), (false, false));
        e.pointer(SurfaceKind::Bar, false, t);
        e.pointer(SurfaceKind::Bar, true, t);
        assert_eq!(e.shown(), (true, false));
    }

    #[test]
    fn the_offset_is_the_way_into_the_corner() {
        let out = Sight { bar: 0., rail: 0. };
        assert_eq!(offset(Spot::Left, out, px(52.)), point(px(-64.), px(52.)));
        assert_eq!(offset(Spot::Left, Sight::FULL, px(52.)), point(px(0.), px(0.)));
        assert_eq!(offset(Spot::Middle, Sight { bar: 0.5, rail: 0. }, px(52.)), point(px(0.), px(26.)));
    }
}
