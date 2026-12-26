//! OverlayHost: the two full-output transparent layer surfaces of a display.
//!
//! - **passive** (`overlay-passive`, layer Overlay, keyboard None): toasts, OSD, flyouts.
//!   Exists while any passive panel of the display `is_live`. Pointer input reaches it
//!   only inside the union of the rects its panels mark with [`hit_area`]; everywhere
//!   else clicks fall through to the windows / rail / bar underneath.
//! - **modal** (`overlay-modal`, layer Overlay, keyboard Exclusive): launcher, quick
//!   settings, session menu, popups. Exists only while a modal is open (keyboard
//!   interactivity cannot change on a live layer surface, so it is created on open and
//!   destroyed on close; ~50 ms). A click outside the panel's `.occlude()`d content or
//!   Escape (`ModalDismiss` in key context `AshdModal`) dismisses it. A panel with
//!   [`ModalInput::Hits`] takes pointer input like a passive one, only inside its
//!   [`hit_area`]s; clicks elsewhere fall through and do not dismiss it.

use std::{cell::Cell, collections::HashMap, rc::Rc, time::Instant};

use gpui::{
    App, Bounds, Context, Div, Entity, Global, IntoElement, KeyBinding, MouseButton, ParentElement as _, Pixels,
    Styled as _, Window, WindowId, actions, canvas, div, prelude::*,
};
use ashd_tokens::motion::{EASE_MOVE, EASE_OUT_EXPO, EASE_OUT_QUAD, lumen, timing};
use ashd_ui::{
    Design, faced,
    presence::{Presence, Timing},
    theme,
};

use crate::{
    ModalAnchor, ModalInput, ModalState, ModalStyle, PanelId, PanelInstance, PanelMotion, Placement, Shell,
    rank::{self, Entry},
    surfaces::{self, SurfaceKind, SurfaceRoot},
};

actions!(ashd_shell, [ModalDismiss]);

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", ModalDismiss, Some("AshdModal"))]);
    cx.set_global(ModalKeys::default());
    // Interceptors run before key bindings (and before `TextInput`'s): the only place a
    // repeat inherited from a previous modal can be stopped before it acts.
    cx.intercept_keystrokes(|ev, window, cx| {
        let id = window.window_handle().window_id();
        if let Some(keys) = cx.try_global::<ModalKeys>()
            && keys.is_modal(id)
        {
            let swallow = cx.global_mut::<ModalKeys>().record_down(id, &ev.keystroke);
            if swallow {
                cx.stop_propagation();
            }
        }
    })
    .detach();
}

// ── key repeat across modal surfaces ──────────────────────────────────────────
//
// GPUI's Wayland client starts its key-repeat timer on a press and stops it on the
// release — but it drops a release that arrives while no GPUI window has keyboard focus,
// and destroying the focused window does not stop the timer either. A modal surface
// destroyed between an Escape press and its release (Escape *closes* it) therefore left the
// repeat armed, and the next modal surface to get the keyboard (a reopened launcher, the
// next queued polkit request) received an Escape every ~40 ms until another key was pressed.
//
// The fix, for every modal:
// 1. **Linger.** A modal surface closed while keys pressed in it are still down is not
//    destroyed at once: it stays, empty, click-through and focused, until those keys are
//    released (the release reaches a GPUI window, so the platform repeat stops) or
//    `LINGER_MAX` passes. Opening another modal meanwhile does not wait for it.
// 2. **Inherit.** A modal surface opened while keys pressed in a previous one are still
//    down swallows those keys (their repeats) until they are released or another key is
//    pressed; it never acts on a press it did not see start. Not from a modal on another
//    display (`ModalKeys::leaves_display`).

/// Longest a closed modal surface waits for the release of keys pressed in it.
pub const LINGER_MAX: std::time::Duration = std::time::Duration::from_millis(1000);

/// Key state of the modal surfaces (pure bookkeeping, unit-tested).
#[derive(Default, Debug)]
pub(crate) struct ModalKeys {
    /// Live and lingering modal windows.
    windows: std::collections::HashSet<WindowId>,
    /// Keys pressed in a modal window and not released in any modal window yet.
    down: std::collections::HashSet<String>,
    /// Per modal window: keys that were already down when it opened.
    inherited: HashMap<WindowId, std::collections::HashSet<String>>,
}

impl Global for ModalKeys {}

impl ModalKeys {
    fn is_modal(&self, id: WindowId) -> bool {
        self.windows.contains(&id)
    }

    /// A key-down in modal window `id`; true = swallow it (an inherited repeat).
    fn record_down(&mut self, id: WindowId, k: &gpui::Keystroke) -> bool {
        if k.is_modifier_key() {
            return false;
        }
        if self.inherited.get(&id).is_some_and(|s| s.contains(&k.key)) {
            return true;
        }
        // Another key went down: the platform repeat moved to it.
        self.inherited.remove(&id);
        self.down.insert(k.key.clone());
        false
    }

    /// A key-up in any modal window. True when no key pressed in a modal is down anymore.
    fn record_up(&mut self, key: &str) -> bool {
        self.down.remove(key);
        for s in self.inherited.values_mut() {
            s.remove(key);
        }
        self.down.is_empty()
    }

    /// A modal window opened: it inherits the keys still down.
    fn opened(&mut self, id: WindowId) {
        self.windows.insert(id);
        if !self.down.is_empty() {
            self.inherited.insert(id, self.down.clone());
        }
    }

    /// The open modal is about to be replaced by one on another display. The keyboard goes there
    /// before the new surface exists, so the release may reach no GPUI window, and the platform
    /// repeat stops when the old surface loses the keyboard: there is nothing to inherit, and a key
    /// kept as down would swallow its next real press.
    fn leaves_display(&mut self) {
        self.down.clear();
    }

    fn closed(&mut self, id: WindowId) {
        self.windows.remove(&id);
        self.inherited.remove(&id);
    }

    /// No modal window is left: nobody can receive the releases (and GPUI's repeat timer
    /// stops without a focused window), so forget what was down.
    fn forget_if_alone(&mut self) {
        if self.windows.is_empty() {
            self.down.clear();
        }
    }
}

fn modal_key_up(ev: &gpui::KeyUpEvent, cx: &mut App) {
    if cx.try_global::<ModalKeys>().is_none() {
        return;
    }
    if cx.global_mut::<ModalKeys>().record_up(&ev.keystroke.key) {
        // Inside this window's own dispatch: end the lingering ones afterwards.
        cx.defer(|cx| {
            let lingering = std::mem::take(&mut cx.default_global::<Lingering>().0);
            for h in lingering {
                end_linger(h, cx);
            }
        });
    }
}

/// Closed modal surfaces waiting for key releases.
#[derive(Default)]
struct Lingering(Vec<gpui::WindowHandle<SurfaceRoot>>);

impl Global for Lingering {}

fn end_linger(h: gpui::WindowHandle<SurfaceRoot>, cx: &mut App) {
    cx.default_global::<Lingering>().0.retain(|w| *w != h);
    let id = h.window_id();
    forget_window(id, cx);
    surfaces::remove_window(h, SurfaceKind::OverlayModal, 0, cx);
    if let Some(keys) = cx.try_global::<ModalKeys>()
        && keys.is_modal(id)
    {
        let keys = cx.global_mut::<ModalKeys>();
        keys.closed(id);
        keys.forget_if_alone();
    }
    tracing::debug!("modal surface {id:?} removed after linger");
}

/// Destroy every lingering modal surface now (shutdown).
pub(crate) fn end_all_lingering(cx: &mut App) {
    let lingering = std::mem::take(&mut cx.default_global::<Lingering>().0);
    for h in lingering {
        end_linger(h, cx);
    }
}

/// Whether the window of `h` still exists. `h.update` fails the same way for one that is gone (the
/// compositor closed its surface) and for one that is only checked out, and only the latter is worth
/// trying again: a `defer` that defers itself for a gone window never lets the effect cycle end.
fn exists(h: gpui::WindowHandle<SurfaceRoot>, cx: &App) -> bool {
    cx.windows().iter().any(|w| w.window_id() == h.window_id())
}

/// Close the modal surface `h`: at once if no key pressed in a modal is down, else after
/// the release (see the section comment).
fn retire_modal_surface(h: gpui::WindowHandle<SurfaceRoot>, cx: &mut App) {
    let id = h.window_id();
    let keys_down = cx.try_global::<ModalKeys>().is_some_and(|k| !k.down.is_empty());
    if !keys_down {
        end_linger(h, cx);
        return;
    }
    let ok = h
        .update(cx, |root, window, cx| {
            root.lingering = true;
            if let Some(f) = &root.focus {
                f.focus(window, cx);
            }
            cx.notify();
        })
        .is_ok();
    if !ok && !exists(h, cx) {
        end_linger(h, cx);
        return;
    }
    if !ok {
        // Checked out (closing from inside its own dispatch): decide again afterwards.
        cx.defer(move |cx| retire_modal_surface(h, cx));
        return;
    }
    tracing::debug!("modal surface {id:?} lingers until key release");
    cx.default_global::<Lingering>().0.push(h);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(LINGER_MAX).await;
        cx.update(|cx| {
            if cx.default_global::<Lingering>().0.contains(&h) {
                end_linger(h, cx);
            }
        });
    })
    .detach();
}

// ── input regions ─────────────────────────────────────────────────────────────

#[derive(Default)]
struct HitRegions {
    by_window: HashMap<WindowId, Vec<Bounds<Pixels>>>,
}

impl Global for HitRegions {}

#[derive(Default)]
pub(crate) struct HitState {
    /// The surface's input region; `None` = all of it, as a new surface has it.
    pub(crate) applied: Option<Vec<Bounds<Pixels>>>,
}

impl HitState {
    pub(crate) fn apply(&mut self, region: Option<Vec<Bounds<Pixels>>>, window: &Window) {
        if self.applied != region {
            window.set_input_region(region.as_deref());
            self.applied = region;
        }
    }
}

/// The hit rects `window` recorded in this frame.
fn take_hits(window: &Window, cx: &mut App) -> Vec<Bounds<Pixels>> {
    let id = window.window_handle().window_id();
    cx.default_global::<HitRegions>().by_window.remove(&id).unwrap_or_default()
}

/// Drop the hit rects recorded for a window that is going away.
pub(crate) fn forget_window(id: WindowId, cx: &mut App) {
    if let Some(h) = cx.try_global::<HitRegions>()
        && h.by_window.contains_key(&id)
    {
        cx.global_mut::<HitRegions>().by_window.remove(&id);
    }
}

/// Wrap the interactive part of a passive-overlay panel (a toast, the OSD, a flyout) or of
/// a modal with [`ModalInput::Hits`]: its bounds are added to the surface's input region
/// every frame. Outside all hit areas the surface is click-through. The bounds are taken as they
/// are, not clipped to the content mask: in a scrolled or `overflow_hidden` parent the part out of
/// sight takes input too, so mark the parent. Not inside `deferred`, which is laid out after the
/// region is set, nor inside a `.cached(..)` view, which is not laid out in every frame: its area
/// would be missing from the region.
///
/// ```ignore
/// ashd_shell_core::hit_area(toast_card.on_click(…))
/// ```
pub fn hit_area(element: impl IntoElement) -> Div {
    div().relative().child(element).child(
        canvas(
            |bounds, window, cx| {
                let id = window.window_handle().window_id();
                cx.default_global::<HitRegions>().by_window.entry(id).or_default().push(bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    )
}

/// Sticky hover fix, installed by shell-core in **every** surface (bar, rail, scratchpad,
/// both overlays) — panels use plain GPUI `.hover()`, `on_hover`, `group_hover`.
///
/// GPUI keeps a window's last pointer position after `wl_pointer.leave` and hit-tests
/// hover against it, so a control the pointer left through the surface edge (or through the
/// edge of the input region of a passive overlay or a [`ModalInput::Hits`] modal) stays
/// "hovered": its `.hover()` style sticks, `on_hover(false)` never fires, hover-pauses never
/// resume. On the leave this dispatches one synthetic mouse move far outside the surface:
/// every hitbox is then un-hovered exactly as if the pointer had moved away inside the
/// window. Skipped while a button is held (a drag leaving the surface keeps its state).
pub fn pointer_exit_reset() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |_, _, window, _| {
            window.on_mouse_event(|ev: &gpui::MouseExitEvent, phase, window, cx| {
                if phase != gpui::DispatchPhase::Bubble || ev.pressed_button.is_some() {
                    return;
                }
                let modifiers = ev.modifiers;
                window.defer(cx, move |window, cx| {
                    let away = gpui::point(gpui::px(-100_000.), gpui::px(-100_000.));
                    window.dispatch_event(
                        gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position: away, pressed_button: None, modifiers }),
                        cx,
                    );
                });
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_0()
}

/// A passive surface comes up while the pointer is elsewhere, and GPUI starts every window with the
/// place the pointer had on the surface it was on last, in *that* surface's coordinates (the
/// scratchpad's (200, 1010) is a toast here). What stands there counts as hovered until the pointer
/// really comes and goes. So until it has come (`visited`), it is far away.
pub(crate) fn pointer_not_here_yet(visited: Rc<Cell<bool>>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, cx| {
            if visited.get() {
                return;
            }
            if window.mouse_position().x > gpui::px(-10_000.) {
                let modifiers = window.modifiers();
                window.defer(cx, move |window, cx| {
                    let away = gpui::point(gpui::px(-100_000.), gpui::px(-100_000.));
                    window.dispatch_event(
                        gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position: away, pressed_button: None, modifiers }),
                        cx,
                    );
                });
            }
            window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, _, _, _| {
                if ev.position.x > gpui::px(-10_000.) {
                    visited.set(true);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

pub(crate) fn render_passive(root: &mut SurfaceRoot, _window: &mut Window, cx: &mut Context<SurfaceRoot>) -> impl IntoElement {
    let on = if root.kind == SurfaceKind::Desk { Placement::Desk } else { Placement::Passive };
    let views = root
        .shell
        .upgrade()
        .and_then(|s| s.read(cx).displays.get(&root.display).map(|d| d.passive_views(on)))
        .unwrap_or_default();
    let hit = root.hit.clone();
    let display = root.display;
    let content = theme(cx).content;
    div()
        .size_full()
        .relative()
        .children(views.into_iter().map(|v| div().absolute().top_0().left_0().size_full().child(faced(None, content, v))))
        // Last child: its prepaint runs after every hit_area's, so the region is complete.
        .child(
            canvas(
                move |_, window, cx| {
                    let rects = take_hits(window, cx);
                    hit.borrow_mut().apply(Some(rects), window);
                    if on == Placement::Passive {
                        crate::corner::settle(display, window, cx);
                        if crate::edges::moving(display, cx) {
                            window.request_animation_frame();
                        }
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_0(),
        )
}

/// Draw the passive overlay of `display` again, if there is one (what stands in it has to move).
pub(crate) fn repaint_passive(display: gpui::DisplayId, cx: &mut App) {
    let Some(shell) = cx.try_global::<crate::ShellGlobal>().map(|s| s.0.clone()) else { return };
    let handle = shell.read(cx).displays.get(&display).and_then(|d| d.windows.get(&SurfaceKind::OverlayPassive).copied());
    if let Some(h) = handle {
        let _ = h.update(cx, |_, _, cx| cx.notify());
    }
}

// ── room for chrome under a modal ─────────────────────────────────────────────
//
// Surfaces of one layer are stacked in the order they are created. A modal that stays open when
// the theme changes the design (quick settings, the theme switcher, a request, an alarm) must have
// the passive overlay under it: the other design may have chrome (the strip header) that this one
// has not. So the overlay is created first, empty and click-through, and stays as long as the modal.

/// Such a modal is open on `display`, or still leaving (its exit can be reversed).
fn holds_passive(s: &Shell, display: gpui::DisplayId, cx: &App) -> bool {
    let open = s.modal.as_ref().filter(|m| m.display == display);
    open.is_some_and(|m| s.modal_panels.iter().any(|p| p.id == m.panel && p.survives_design()))
        || cx.try_global::<Closing>().is_some_and(|c| c.list.iter().any(|c| c.display == display && c.instance.survives_design()))
}

/// Chrome that is away may come up on `display`: below the modal that is open there.
pub(crate) fn room_below_modal(s: &Shell, display: gpui::DisplayId, cx: &App) -> bool {
    holds_passive(s, display, cx) && s.displays.get(&display).is_some_and(|d| d.passive_below && d.windows.contains_key(&SurfaceKind::OverlayPassive))
}

/// A modal's surface is gone: the overlay it held goes too, if nothing is on it.
fn release_passive(cx: &mut App) {
    cx.defer(|cx| {
        if let Some(shell) = cx.try_global::<crate::ShellGlobal>().map(|s| s.0.clone()) {
            refresh_passive(&shell, cx);
        }
    });
}

/// Create / destroy passive overlays (and the desk surfaces) according to `Panel::is_live`.
pub(crate) fn refresh_passive(shell: &Entity<Shell>, cx: &mut App) {
    if shell.read(cx).shutting_down {
        return;
    }
    refresh_on_demand(shell, Placement::Passive, SurfaceKind::OverlayPassive, cx);
    refresh_on_demand(shell, Placement::Desk, SurfaceKind::Desk, cx);
}

fn refresh_on_demand(shell: &Entity<Shell>, placement: Placement, kind: SurfaceKind, cx: &mut App) {
    let wanted: Vec<(gpui::DisplayId, bool, bool)> = {
        let s = shell.read(cx);
        s.displays
            .iter()
            .map(|(id, d)| {
                let live = d.panels.iter().any(|p| p.placement == placement && p.is_live(cx));
                (*id, live || (kind == SurfaceKind::OverlayPassive && holds_passive(s, *id, cx)), d.windows.contains_key(&kind))
            })
            .collect()
    };
    for (id, live, open) in wanted {
        if live && !open {
            if let Err(e) = surfaces::open_surface(shell, id, kind, cx) {
                tracing::error!("cannot open {}: {e:#}", kind.name());
            }
        } else if !live && open {
            close_after_frame(shell, id, placement, kind, cx);
        }
    }
}

/// Close a surface nothing is live on any more, once the frame being drawn is over: a panel notices
/// in its own last frame that it has faded out, and GPUI still looks for the window at the end of
/// that frame ("scheduling follow-up frame for window …: window not found").
fn close_after_frame(shell: &Entity<Shell>, id: gpui::DisplayId, placement: Placement, kind: SurfaceKind, cx: &mut App) {
    let shell = shell.downgrade();
    cx.spawn(async move |cx| {
        cx.update(|cx| {
            let Some(shell) = shell.upgrade() else { return };
            // Something may have come up on it in the meantime.
            let s = shell.read(cx);
            let live = s.displays.get(&id).is_some_and(|d| d.panels.iter().any(|p| p.placement == placement && p.is_live(cx)))
                || (kind == SurfaceKind::OverlayPassive && holds_passive(s, id, cx));
            if !live {
                surfaces::close_surface(&shell, id, kind, cx);
            }
        });
    })
    .detach();
}

// ── modal ─────────────────────────────────────────────────────────────────────

/// The input region of a modal surface (`None`: all of it, empty: click-through). `closing`:
/// dismissed, so the next click belongs to what is below. An open `Hits` modal with nothing
/// laid out yet is click-through too: an invisible surface must not take the click.
fn modal_region(input: ModalInput, closing: bool, hits: &[Bounds<Pixels>]) -> Option<Vec<Bounds<Pixels>>> {
    if closing {
        return Some(Vec::new());
    }
    match input {
        ModalInput::Full => None,
        ModalInput::Hits => Some(hits.to_vec()),
    }
}

/// Applies [`modal_region`] every frame. Must be the last child: its prepaint then runs after
/// every `hit_area`'s, so the region belongs to the frame being drawn.
fn modal_input_region(root: &SurfaceRoot, input: ModalInput, closing: bool) -> impl IntoElement {
    let hit = root.hit.clone();
    canvas(
        move |_, window, cx| {
            let hits = take_hits(window, cx);
            hit.borrow_mut().apply(modal_region(input, closing, &hits), window);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
}

pub(crate) fn render_modal(root: &mut SurfaceRoot, window: &mut Window, cx: &mut Context<SurfaceRoot>) -> impl IntoElement {
    let focus = root.focus.get_or_insert_with(|| cx.focus_handle()).clone();
    if root.lingering {
        // Closed, waiting for key releases: nothing drawn, nothing clickable, no actions.
        return div()
            .size_full()
            .track_focus(&focus)
            .capture_key_up(|ev, _, cx| modal_key_up(ev, cx))
            .child(modal_input_region(root, ModalInput::default(), true))
            .into_any_element();
    }
    let t = theme(cx).clone();
    // Motion: the panel and its scrim follow `presence` (clock-driven; frames are asked
    // for only while it moves).
    let now = Instant::now();
    let (fade, travel) = (root.presence.value(now), root.presence.movement(now));
    if root.presence.is_animating(now) {
        window.request_animation_frame();
    }
    let closing = root.closing;
    if !closing {
        crate::keyboard::watch(window, cx);
    }
    let design = root.design.unwrap_or(t.design);
    let (panel, style) = root
        .shell
        .upgrade()
        .and_then(|s| {
            let s = s.read(cx);
            let id = root.modal_panel.or_else(|| s.modal.as_ref().map(|m| m.panel))?;
            let p = s.modal_panels.iter().find(|p| p.id == id)?;
            Some((Some(p.clone()), p.style(design)))
        })
        .unwrap_or((None, ModalStyle::default()));
    let shell = root.shell.clone();
    // Deferred: these handlers run inside this very window's event dispatch, where
    // `remove_window` on it cannot run (the window is checked out) — closing inline left a
    // zombie Exclusive-keyboard layer surface that swallowed all input.
    let dismiss = move |cx: &mut App| {
        let shell = shell.clone();
        cx.defer(move |cx| {
            if let Some(s) = shell.upgrade() {
                close_modal(&s, cx);
            }
        });
    };
    let dismiss2 = dismiss.clone();
    let dy = rise(design, panel.as_ref().map_or(PanelMotion::Fade, |p| p.motion), style.scrim, closing);
    // On the way to another design the contents go out. What stays (a picker that keeps its
    // design) does not dip, and the scrim goes only with a popup that will be closed.
    let content = if panel.as_ref().is_some_and(|p| p.keeps_design) { 1.0 } else { t.content };
    let stays = panel.as_ref().is_some_and(|p| p.rank != crate::ModalRank::Popup);
    let scrim_fade = if stays { fade } else { fade * content };
    let scrim = match design {
        Design::Classic => t.scrim_power(),
        Design::Lumen => t.scrim_screen(),
    };
    let view = panel.as_ref().map(|p| p.view.clone());
    div()
        .size_full()
        .relative()
        .track_focus(&focus)
        // A leaving panel takes no keys: no `AshdModal` context, no actions. (Focus is on
        // this root, so none of the panel's own bindings are in the dispatch path either.)
        .when(!closing, |d| d.key_context("AshdModal").on_action(move |_: &ModalDismiss, window, cx| {
                // The panel may have a page or a menu to close first.
                if !panel.as_ref().is_some_and(|p| p.on_escape(window, cx)) {
                    dismiss(cx);
                }
            }))
        .capture_key_up(|ev, _, cx| modal_key_up(ev, cx))
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .when(style.scrim, |d| d.bg(scrim).opacity(scrim_fade))
                // With `Hits` a click outside goes to what is below: nothing to dismiss on.
                .when(style.input == ModalInput::Full, |d| {
                    d.on_mouse_down(MouseButton::Left, move |_, _, cx| dismiss2(cx))
                        .on_mouse_down(MouseButton::Right, |_, _, _| {})
                }),
        )
        .children(view.map(|v| {
            let view = faced(Some(design), 1.0, v);
            ashd_ui::fx::fade_slide(div().absolute().left_0().size_full().child(view), fade * content, travel, dy)
        }))
        .child(modal_input_region(root, style.input, closing))
        .into_any_element()
}

/// Timings of a modal surface. Lumen: the same for popups and dialogs (kit/mock/RULES.md
/// "Movement"). Classic: dialogs over a scrim, and popups out of the bar.
fn timings(design: Design, scrim: bool) -> (Timing, Timing) {
    let (enter, exit, ease) = match (design, scrim) {
        (Design::Lumen, _) => (lumen::POPUP_IN, lumen::POPUP_OUT, EASE_MOVE),
        (Design::Classic, true) => (timing::MODAL_IN, timing::MODAL_OUT, EASE_OUT_EXPO),
        (Design::Classic, false) => (timing::POPUP_IN, timing::POPUP_OUT, EASE_OUT_EXPO),
    };
    (Timing::new(enter, ease), Timing::new(exit, EASE_OUT_QUAD))
}

/// How far a panel travels while it appears or leaves. Lumen: up on the way in; on the way out it
/// only fades, where it stands. Classic: a popup slides both ways, a dialog over a scrim fades.
fn rise(design: Design, motion: PanelMotion, scrim: bool, closing: bool) -> f32 {
    match design {
        _ if motion != PanelMotion::Auto => 0.0,
        Design::Lumen if closing => 0.0,
        Design::Lumen => lumen::POPUP_RISE,
        Design::Classic if scrim => 0.0,
        Design::Classic => timing::POPUP_SLIDE,
    }
}

/// What a fresh modal surface starts with, before it knows its panel: entering, popup timings.
pub(crate) fn initial_presence(design: Design) -> Presence {
    let (enter, exit) = timings(design, false);
    Presence::entering(enter, exit, Instant::now())
}

/// Set up a freshly created modal surface for `instance`: which panel it shows, how it
/// moves. The first frame was already drawn (entering, at 0).
fn configure_modal(root: &mut SurfaceRoot, instance: &PanelInstance, design: Design) {
    root.modal_panel = Some(instance.id);
    root.design = Some(design);
    let (enter, exit) = timings(design, instance.style(design).scrim);
    root.presence = if instance.motion == PanelMotion::Instant {
        Presence::present(enter, exit, Instant::now())
    } else {
        Presence::entering(enter, exit, Instant::now())
    };
}

// ── motion: leaving modals ────────────────────────────────────────────────────
//
// Dismissing a modal does not destroy its surface at once: the panel keeps drawing from the
// state it had (so `Panel::on_close`, which resets that state, runs when the exit is over)
// and fades out while the surface takes no input. `Shell::modal` is `None` from the moment
// of the dismissal (toggles, highlights and `ashd status` see it closed); a panel that reads
// `modal_anchor` / `modal_display` while it renders still gets its own. Opening the same
// panel again while it leaves reverses the exit on the same surface.

/// Leaving modal surfaces.
#[derive(Default)]
struct Closing {
    list: Vec<ClosingModal>,
    next: u64,
}

impl Global for Closing {}

struct ClosingModal {
    handle: gpui::WindowHandle<SurfaceRoot>,
    instance: PanelInstance,
    display: gpui::DisplayId,
    anchor: Option<ModalAnchor>,
    token: u64,
    /// The design it is drawn in.
    design: Design,
    /// Set aside for a modal of a higher rank: it comes back, so no `on_close`.
    aside: bool,
}

impl ClosingModal {
    fn gone(&self, cx: &mut App) {
        if !self.aside {
            self.instance.on_close(cx);
        }
        let now = theme(cx).design;
        if self.instance.keeps_design && self.design != now {
            // It was not told while it was open; the next time it is in the shell's design.
            self.instance.on_design(now, None, cx);
        }
        release_passive(cx);
    }
}

/// The design a leaving panel is drawn in.
pub(crate) fn closing_design(panel: PanelId, cx: &App) -> Option<Design> {
    let c = cx.try_global::<Closing>()?;
    c.list.iter().rev().find(|c| c.instance.id == panel).map(|c| c.design)
}

/// A leaving panel's own anchor (while it renders its exit).
pub(crate) fn closing_anchor(panel: PanelId, cx: &App) -> Option<ModalAnchor> {
    let c = cx.try_global::<Closing>()?;
    c.list.iter().rev().find(|c| c.instance.id == panel).and_then(|c| c.anchor)
}

/// The display of the most recently dismissed modal still leaving.
pub(crate) fn closing_display(cx: &App) -> Option<gpui::DisplayId> {
    cx.try_global::<Closing>()?.list.last().map(|c| c.display)
}

/// Start the exit of modal surface `h` showing `instance`.
fn begin_closing(
    h: gpui::WindowHandle<SurfaceRoot>,
    instance: PanelInstance,
    display: gpui::DisplayId,
    anchor: Option<ModalAnchor>,
    aside: bool,
    cx: &mut App,
) {
    let now = Instant::now();
    let started = h
        .update(cx, |root, window, cx| {
            root.closing = true;
            root.presence.set_present(false, now);
            // Key-ups (and the Escape that closed it) still have to reach this surface;
            // the panel's own bindings must not.
            if let Some(f) = &root.focus {
                f.focus(window, cx);
            }
            cx.notify();
            (root.presence.remaining(now), root.design)
        })
        .ok();
    if started.is_none() && !exists(h, cx) {
        // No surface to fade out.
        if !aside {
            instance.on_close(cx);
        }
        end_linger(h, cx);
        return;
    }
    let Some((wait, design)) = started else {
        // Checked out (dismissed from inside its own dispatch): decide again afterwards.
        cx.defer(move |cx| begin_closing(h, instance, display, anchor, aside, cx));
        return;
    };
    let design = design.unwrap_or(theme(cx).design);
    let token = {
        let c = cx.default_global::<Closing>();
        c.next += 1;
        c.list.push(ClosingModal { handle: h, instance, display, anchor, token: c.next, design, aside });
        c.next
    };
    tracing::debug!("modal surface {:?} leaves ({} ms)", h.window_id(), wait.as_millis());
    cx.spawn(async move |cx| {
        cx.background_executor().timer(wait + std::time::Duration::from_millis(16)).await;
        cx.update(|cx| finish_closing(token, cx));
    })
    .detach();
}

/// The exit is over (or is cut short): `on_close`, then the surface goes (waiting for
/// held keys, see "key repeat across modal surfaces").
fn finish_closing(token: u64, cx: &mut App) {
    let c = cx.default_global::<Closing>();
    let Some(ix) = c.list.iter().position(|c| c.token == token) else { return };
    let done = c.list.remove(ix);
    done.gone(cx);
    retire_modal_surface(done.handle, cx);
}

/// Cut every exit short (on `display`, or everywhere): `on_close` and the surfaces go now.
pub(crate) fn flush_closing(display: Option<gpui::DisplayId>, cx: &mut App) {
    let c = cx.default_global::<Closing>();
    let (done, keep): (Vec<_>, Vec<_>) =
        std::mem::take(&mut c.list).into_iter().partition(|c| display.is_none_or(|d| c.display == d));
    c.list = keep;
    for d in done {
        d.gone(cx);
        end_linger(d.handle, cx);
    }
}

/// Take the leaving surface of `panel` on `display` back: true when there was one.
fn revive_closing(shell: &Entity<Shell>, panel: PanelId, display: gpui::DisplayId, cx: &mut App) -> bool {
    let c = cx.default_global::<Closing>();
    let Some(ix) = c.list.iter().position(|c| c.instance.id == panel && c.display == display) else { return false };
    let back = c.list.remove(ix);
    let now = Instant::now();
    let instance = back.instance.clone();
    let ok = back
        .handle
        .update(cx, |root, window, cx| {
            root.closing = false;
            root.presence.set_present(true, now);
            window.activate_window();
            instance.on_open(window, cx);
            if window.focused(cx).is_none()
                && let Some(f) = &root.focus
            {
                f.focus(window, cx);
            }
            cx.notify();
        })
        .is_ok();
    if !ok {
        // Cannot be reached any more: let it go the usual way.
        back.gone(cx);
        retire_modal_surface(back.handle, cx);
        return false;
    }
    shell.update(cx, |s, _| {
        if let Some(ds) = s.displays.get_mut(&display) {
            ds.windows.insert(SurfaceKind::OverlayModal, back.handle);
        }
    });
    tracing::debug!("modal surface {:?}: exit reversed", back.handle.window_id());
    true
}

/// Open `panel` on `on` (a known display), else on the focused display. Next to an open modal
/// their ranks decide (`rank.rs`).
pub(crate) fn open_modal(
    shell: &Entity<Shell>,
    panel: PanelId,
    on: Option<gpui::DisplayId>,
    anchor: Option<ModalAnchor>,
    cx: &mut App,
) {
    let (instance, display, prev, prev_rank) = {
        let s = shell.read(cx);
        let Some(instance) = s.modal_panels.iter().find(|p| p.id == panel).cloned() else {
            tracing::warn!("open_modal: `{panel}` is not a registered modal panel");
            return;
        };
        let Some(display) = on.filter(|d| s.displays.contains_key(d)).or_else(|| s.focused_display(cx)) else {
            return;
        };
        let prev = s.modal.clone();
        let prev_rank = prev.as_ref().and_then(|m| s.modal_panels.iter().find(|p| p.id == m.panel)).map(|p| p.rank);
        (instance, display, prev, prev_rank.unwrap_or_default())
    };
    // A bar button dispatching through `ShellHandle::request` supplies the anchor.
    let anchor = anchor.or(shell.read(cx).request_anchor).or_else(|| {
        // Keybind / CLI: the panel's named anchor on that display (`anchors.rs`).
        let info = shell.read(cx).displays.get(&display)?.info.clone();
        crate::anchors::resolve_first(&info, instance.anchors, cx)
    });
    let on = display;
    tracing::debug!("open modal {panel} on {on:?} anchor {anchor:?}");

    if let Some(prev) = prev {
        if prev.panel == panel && prev.display == display {
            // Already open: only the anchor may change.
            shell.update(cx, |s, cx| {
                s.modal = Some(ModalState { panel, display, anchor, design: prev.design });
                cx.notify();
            });
            return;
        }
        let entry = rank::entry(prev_rank, instance.rank, &shell.read(cx).waiting);
        if entry == Entry::Wait {
            tracing::debug!("{panel} waits for {}", prev.panel);
            shell.update(cx, |s, _| s.waiting.add(panel, instance.rank));
            return;
        }
        if prev.display != display && cx.try_global::<ModalKeys>().is_some() {
            cx.global_mut::<ModalKeys>().leaves_display();
        }
        close_open(shell, entry == Entry::SetAside, cx);
    }

    // The same panel is still leaving on this display (closed a moment ago): turn that exit
    // around instead of starting a second surface.
    let design = closing_design(panel, cx).unwrap_or(theme(cx).design);
    shell.update(cx, |s, _| {
        s.waiting.remove(panel);
        s.modal = Some(ModalState { panel, display, anchor, design });
    });
    hold_theme(shell, cx);
    if revive_closing(shell, panel, display, cx) {
        shell.update(cx, |_, cx| cx.notify());
        return;
    }
    if instance.survives_design()
        && let Err(e) = surfaces::open_surface(shell, display, SurfaceKind::OverlayPassive, cx)
    {
        tracing::warn!("no overlay under {panel}: {e:#}");
    }
    match surfaces::open_surface(shell, display, SurfaceKind::OverlayModal, cx) {
        Ok(handle) => {
            if let Some(keys) = cx.try_global::<ModalKeys>()
                && !keys.is_modal(handle.window_id())
            {
                cx.global_mut::<ModalKeys>().opened(handle.window_id());
            }
            let _ = handle.update(cx, |root, window, cx| {
                configure_modal(root, &instance, design);
                window.activate_window();
                instance.on_open(window, cx);
                // Key-ups must reach the surface root (they end a linger) even when the
                // panel focuses nothing.
                if window.focused(cx).is_none()
                    && let Some(f) = &root.focus
                {
                    f.focus(window, cx);
                }
            });
        }
        Err(e) => {
            tracing::error!("cannot open modal overlay: {e:#}");
            shell.update(cx, |s, _| s.modal = None);
            release_passive(cx);
            // Each try takes one out of the queue, so this ends.
            resume_waiting(shell, cx);
        }
    }
    shell.update(cx, |_, cx| cx.notify());
}

/// The theme waits while the capture overlay is open: it is a picture of the screen
/// ([`PanelMotion::Instant`]), in the colours and the design of the moment it was taken.
fn hold_theme(shell: &Entity<Shell>, cx: &mut App) {
    if capturing(shell, cx) {
        ashd_ui::theme::hold_theme(true, cx);
    } else if ashd_ui::theme::theme_is_held(cx) {
        // Not at once: a capture is taken when the overlay is off the screen.
        let shell = shell.downgrade();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(THEME_AFTER_CAPTURE).await;
            cx.update(|cx| {
                if !shell.upgrade().is_some_and(|s| capturing(&s, cx)) {
                    ashd_ui::theme::hold_theme(false, cx);
                }
            });
        })
        .detach();
    }
}

fn capturing(shell: &Entity<Shell>, cx: &App) -> bool {
    let s = shell.read(cx);
    let open = s.modal.as_ref().and_then(|m| s.modal_panels.iter().find(|p| p.id == m.panel));
    open.is_some_and(|p| p.motion == PanelMotion::Instant)
}

/// How long after the capture overlay went a theme asked for meanwhile comes.
const THEME_AFTER_CAPTURE: std::time::Duration = std::time::Duration::from_millis(600);

// ── another design ────────────────────────────────────────────────────────────

/// Before the panels change to another design: an ordinary popup closes, and exits still running
/// are over. Their contents are invisible by now, so nothing is seen of it.
pub(crate) fn design_closes(shell: &Entity<Shell>, cx: &mut App) {
    let open = {
        let s = shell.read(cx);
        s.modal.as_ref().and_then(|m| s.modal_panels.iter().find(|p| p.id == m.panel)).cloned()
    };
    if open.is_some_and(|p| !p.survives_design()) {
        close_open(shell, false, cx);
    }
    for done in std::mem::take(&mut cx.default_global::<Closing>().list) {
        done.gone(cx);
        // (waits, empty, for the release of keys still down)
        retire_modal_surface(done.handle, cx);
    }
}

/// Tell the modal panels that were there before (`kept`) about the new design. The open one, if it
/// is a request or an alarm, changes its face and gets the focus again.
pub(crate) fn design_changed(shell: &Entity<Shell>, design: Design, panels: &[PanelInstance], kept: &[PanelInstance], cx: &mut App) {
    let open = shell.read(cx).modal.clone();
    for p in panels.iter().filter(|p| kept.iter().any(|k| k.same(p))) {
        let Some(m) = open.as_ref().filter(|m| m.panel == p.id) else {
            p.on_design(design, None, cx);
            continue;
        };
        if p.keeps_design {
            continue; // `ClosingModal::gone` tells it
        }
        shell.update(cx, |s, _| {
            if let Some(m) = &mut s.modal {
                m.design = design;
            }
        });
        let handle = shell.read(cx).displays.get(&m.display).and_then(|d| d.windows.get(&SurfaceKind::OverlayModal).copied());
        surfaces::tell_design(p, design, handle, cx);
        let Some(h) = handle else { continue };
        let _ = h.update(cx, |root, window, cx| {
            root.design = Some(design);
            p.on_open(window, cx);
            cx.notify();
        });
    }
}

/// Close the open modal; the one that waited for it opens.
pub(crate) fn close_modal(shell: &Entity<Shell>, cx: &mut App) {
    close_open(shell, false, cx);
    resume_waiting(shell, cx);
}

/// Nothing is open: open the next modal that waits and is still wanted.
pub(crate) fn resume_waiting(shell: &Entity<Shell>, cx: &mut App) {
    let may = |s: &Shell, cx: &App| s.modal.is_none() && !s.shutting_down && s.focused_display(cx).is_some();
    while may(shell.read(cx), cx) {
        let Some(panel) = shell.update(cx, |s, _| s.waiting.next()) else { return };
        let wanted = shell.read(cx).modal_panels.iter().find(|p| p.id == panel).is_some_and(|p| p.still_wanted(cx));
        if wanted {
            tracing::info!("{panel} has its turn");
            open_modal(shell, panel, None, None, cx);
            return;
        }
    }
}

/// The rank of the open modal, if it is on `display`.
pub(crate) fn open_rank_on(shell: &Entity<Shell>, display: gpui::DisplayId, cx: &App) -> Option<crate::ModalRank> {
    let s = shell.read(cx);
    let open = s.modal.as_ref().filter(|m| m.display == display)?;
    Some(s.modal_panels.iter().find(|p| p.id == open.panel).map(|p| p.rank).unwrap_or_default())
}

/// Take the open modal off the screen, and nothing else. `aside`: it waits and comes back with
/// the state it has, instead of being closed.
pub(crate) fn close_open(shell: &Entity<Shell>, aside: bool, cx: &mut App) {
    let Some(prev) = shell.update(cx, |s, _| s.modal.take()) else { return };
    let instance = shell.read(cx).modal_panels.iter().find(|p| p.id == prev.panel).cloned();
    if aside && let Some(p) = &instance {
        tracing::info!("{} is set aside", p.id);
        shell.update(cx, |s, _| s.waiting.add(p.id, p.rank));
    }
    // Out of the registry at once (a new modal gets a fresh surface, or takes this one
    // back while it leaves).
    let handle = shell.update(cx, |s, _| s.displays.get_mut(&prev.display)?.windows.remove(&SurfaceKind::OverlayModal));
    match (handle, instance) {
        (Some(h), Some(instance)) if instance.motion != PanelMotion::Instant && !shell.read(cx).shutting_down => {
            tracing::info!("closing {} on {:?}", SurfaceKind::OverlayModal.name(), prev.display);
            begin_closing(h, instance, prev.display, prev.anchor, aside, cx);
        }
        (handle, instance) => {
            if let Some(p) = instance.filter(|_| !aside) {
                p.on_close(cx);
            }
            // Destroyed now or after the release of the keys still down (see "key repeat
            // across modal surfaces").
            if let Some(h) = handle {
                tracing::info!("closed {} on {:?}", SurfaceKind::OverlayModal.name(), prev.display);
                retire_modal_surface(h, cx);
            }
            release_passive(cx);
        }
    }
    hold_theme(shell, cx);
    shell.update(cx, |_, cx| cx.notify());
}

#[cfg(test)]
mod tests {
    use gpui::{Bounds, Keystroke, WindowId, point, px, size};

    use super::{ModalKeys, modal_region, rise, timings};
    use crate::{ModalInput, PanelMotion};
    use ashd_ui::Design;

    #[test]
    fn each_design_moves_its_popups_in_its_own_way() {
        let ms = |d, scrim| (timings(d, scrim).0.ms, timings(d, scrim).1.ms);
        assert_eq!((ms(Design::Lumen, false), ms(Design::Lumen, true)), ((180, 120), (180, 120)));
        assert_eq!((ms(Design::Classic, false), ms(Design::Classic, true)), ((120, 100), (140, 100)));
        let px = |d, scrim, closing| rise(d, PanelMotion::Auto, scrim, closing);
        assert_eq!((px(Design::Lumen, true, false), px(Design::Lumen, false, true)), (8., 0.));
        assert_eq!((px(Design::Classic, false, false), px(Design::Classic, false, true), px(Design::Classic, true, false)), (4., 4., 0.));
        assert_eq!(rise(Design::Classic, PanelMotion::Fade, false, false), 0.);
    }

    fn key(k: &'static str) -> Keystroke {
        Keystroke::parse(k).unwrap()
    }

    #[test]
    fn a_modal_never_acts_on_a_press_it_did_not_see_start() {
        let (a, b) = (WindowId::from(1u64), WindowId::from(2u64));
        let mut keys = ModalKeys::default();
        keys.opened(a);
        // Escape pressed in A (A closes on it), not released yet.
        assert!(!keys.record_down(a, &key("escape")));
        assert!(!keys.down.is_empty(), "A lingers");
        // B (the next queued request / the reopened launcher) opens meanwhile.
        keys.opened(b);
        assert!(keys.record_down(b, &key("escape")), "the repeat is swallowed");
        assert!(keys.record_down(b, &key("escape")));
        // The release ends the linger and B's inheritance.
        assert!(keys.record_up("escape"));
        assert!(!keys.record_down(b, &key("escape")), "a fresh press acts");
    }

    #[test]
    fn another_key_ends_the_inheritance_and_modifiers_are_ignored() {
        let (a, b) = (WindowId::from(1u64), WindowId::from(2u64));
        let mut keys = ModalKeys::default();
        keys.opened(a);
        keys.record_down(a, &key("enter"));
        keys.opened(b);
        assert!(!keys.record_down(b, &key("shift")), "modifiers never count");
        assert!(!keys.record_down(b, &key("a")), "a new key acts");
        assert!(!keys.record_down(b, &key("enter")), "the platform repeat moved to `a`");
    }

    #[test]
    fn a_modal_on_another_display_inherits_nothing() {
        let (a, b, c) = (WindowId::from(1u64), WindowId::from(2u64), WindowId::from(3u64));
        let mut keys = ModalKeys::default();
        keys.opened(a);
        // Ctrl+Right in A moves the focus to the other display: A loses the keyboard, nobody
        // hears the release, B opens there while A fades out.
        assert!(!keys.record_down(a, &key("right")));
        keys.leaves_display();
        keys.opened(b);
        assert!(!keys.record_down(b, &key("right")), "a fresh press acts");
        // C takes B's place on the same display with that key still down.
        keys.opened(c);
        assert!(keys.record_down(c, &key("right")), "its repeat is swallowed as ever");
    }

    #[test]
    fn nothing_down_without_modal_windows() {
        let a = WindowId::from(1u64);
        let mut keys = ModalKeys::default();
        keys.opened(a);
        keys.record_down(a, &key("escape"));
        keys.closed(a);
        keys.forget_if_alone();
        assert!(keys.down.is_empty());
        let b = WindowId::from(2u64);
        keys.opened(b);
        assert!(!keys.record_down(b, &key("escape")), "a stale press is not inherited");
    }

    #[test]
    fn modal_region_open_and_closing() {
        let field = Bounds::new(point(px(700.), px(24.)), size(px(520.), px(44.)));
        let results = Bounds::new(point(px(700.), px(76.)), size(px(520.), px(300.)));
        let hits = [field, results];

        assert_eq!(modal_region(ModalInput::Full, false, &hits), None, "the whole surface, marked areas or not");
        assert_eq!(modal_region(ModalInput::Hits, false, &hits), Some(hits.to_vec()));
        for input in [ModalInput::Full, ModalInput::Hits] {
            assert_eq!(modal_region(input, true, &hits), Some(vec![]), "{input:?}: a leaving modal takes nothing");
        }
    }

    #[test]
    fn modal_region_without_hits_never_means_the_whole_surface() {
        // Nothing marked or laid out yet: an invisible full-output surface must not take the
        // click meant for what is below it.
        assert_eq!(modal_region(ModalInput::Hits, false, &[]), Some(vec![]));
        assert_eq!(modal_region(ModalInput::Full, false, &[]), None);
    }
}
