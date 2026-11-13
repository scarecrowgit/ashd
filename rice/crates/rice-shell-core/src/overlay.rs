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
//!   Escape (`ModalDismiss` in key context `RiceModal`) dismisses it.

use std::collections::HashMap;

use gpui::{
    App, Bounds, Context, Div, Entity, Global, IntoElement, KeyBinding, MouseButton, ParentElement as _, Pixels,
    Styled as _, Window, WindowId, actions, canvas, div, prelude::*,
};
use rice_ui::theme;

use crate::{
    ModalAnchor, ModalState, PanelId, Placement, Shell,
    surfaces::{self, SurfaceKind, SurfaceRoot},
};

actions!(rice_shell, [ModalDismiss]);

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", ModalDismiss, Some("RiceModal"))]);
}

// ── passive input regions ─────────────────────────────────────────────────────

#[derive(Default)]
struct HitRegions {
    by_window: HashMap<WindowId, Vec<Bounds<Pixels>>>,
}

impl Global for HitRegions {}

#[derive(Default)]
pub(crate) struct HitState {
    pub(crate) applied: Option<Vec<Bounds<Pixels>>>,
}

/// Drop the hit rects recorded for a window that is going away.
pub(crate) fn forget_window(id: WindowId, cx: &mut App) {
    if let Some(h) = cx.try_global::<HitRegions>()
        && h.by_window.contains_key(&id)
    {
        cx.global_mut::<HitRegions>().by_window.remove(&id);
    }
}

/// Wrap the interactive part of a passive-overlay panel (a toast, the OSD, a flyout):
/// its bounds are added to the passive surface's input region every frame. Outside all
/// hit areas the passive overlay is click-through.
///
/// ```ignore
/// rice_shell_core::hit_area(toast_card.on_click(…))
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

pub(crate) fn render_passive(root: &mut SurfaceRoot, _window: &mut Window, cx: &mut Context<SurfaceRoot>) -> impl IntoElement {
    let views = root
        .shell
        .upgrade()
        .and_then(|s| s.read(cx).displays.get(&root.display).map(|d| d.passive_views()))
        .unwrap_or_default();
    let hit = root.hit.clone();
    div()
        .size_full()
        .relative()
        .children(views.into_iter().map(|v| div().absolute().top_0().left_0().size_full().child(v)))
        // Last child: its prepaint runs after every hit_area's, so the region is complete.
        .child(
            canvas(
                move |_, window, cx| {
                    let id = window.window_handle().window_id();
                    let rects = cx.default_global::<HitRegions>().by_window.remove(&id).unwrap_or_default();
                    let mut hit = hit.borrow_mut();
                    if hit.applied.as_ref() != Some(&rects) {
                        window.set_input_region(Some(&rects));
                        hit.applied = Some(rects);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_0(),
        )
}

/// Create / destroy passive overlays according to `Panel::is_live`.
pub(crate) fn refresh_passive(shell: &Entity<Shell>, cx: &mut App) {
    let wanted: Vec<(gpui::DisplayId, bool, bool)> = {
        let s = shell.read(cx);
        s.displays
            .iter()
            .map(|(id, d)| {
                let live = d.panels.iter().any(|p| p.placement == Placement::Passive && p.is_live(cx));
                (*id, live, d.windows.contains_key(&SurfaceKind::OverlayPassive))
            })
            .collect()
    };
    for (id, live, open) in wanted {
        if live && !open {
            if let Err(e) = surfaces::open_surface(shell, id, SurfaceKind::OverlayPassive, cx) {
                tracing::error!("cannot open passive overlay: {e:#}");
            }
        } else if !live && open {
            surfaces::close_surface(shell, id, SurfaceKind::OverlayPassive, cx);
        }
    }
}

// ── modal ─────────────────────────────────────────────────────────────────────

pub(crate) fn render_modal(root: &mut SurfaceRoot, _window: &mut Window, cx: &mut Context<SurfaceRoot>) -> impl IntoElement {
    let t = theme(cx).clone();
    let (view, scrim) = root
        .shell
        .upgrade()
        .and_then(|s| {
            let s = s.read(cx);
            let m = s.modal.as_ref()?;
            let p = s.modal_panels.iter().find(|p| p.id == m.panel)?;
            let scrim = matches!(p.placement, Placement::Modal(style) if style.scrim);
            Some((p.view.clone(), scrim))
        })
        .unzip();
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
    div()
        .size_full()
        .relative()
        .key_context("RiceModal")
        .on_action(move |_: &ModalDismiss, _, cx| dismiss(cx))
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .when(scrim == Some(true), |d| d.bg(t.scrim_power()))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| dismiss2(cx))
                .on_mouse_down(MouseButton::Right, |_, _, _| {}),
        )
        .children(view.map(|v| div().absolute().top_0().left_0().size_full().child(v)))
}

/// Open `panel` on `on` (a known display), else on the focused display.
pub(crate) fn open_modal(
    shell: &Entity<Shell>,
    panel: PanelId,
    on: Option<gpui::DisplayId>,
    anchor: Option<ModalAnchor>,
    cx: &mut App,
) {
    let (instance, display, prev) = {
        let s = shell.read(cx);
        let Some(instance) = s.modal_panels.iter().find(|p| p.id == panel).cloned() else {
            tracing::warn!("open_modal: `{panel}` is not a registered modal panel");
            return;
        };
        let Some(display) = on.filter(|d| s.displays.contains_key(d)).or_else(|| s.focused_display(cx)) else {
            return;
        };
        (instance, display, s.modal.clone())
    };
    // A bar button dispatching through `ShellHandle::request` supplies the anchor.
    let anchor = anchor.or(shell.read(cx).request_anchor);
    let on = display;
    tracing::debug!("open modal {panel} on {on:?} anchor {anchor:?}");

    if let Some(prev) = prev {
        if prev.panel == panel && prev.display == display {
            // Already open: only the anchor may change.
            shell.update(cx, |s, cx| {
                s.modal = Some(ModalState { panel, display, anchor });
                cx.notify();
            });
            return;
        }
        close_modal(shell, cx);
    }

    shell.update(cx, |s, _| s.modal = Some(ModalState { panel, display, anchor }));
    match surfaces::open_surface(shell, display, SurfaceKind::OverlayModal, cx) {
        Ok(handle) => {
            let _ = handle.update(cx, |_, window, cx| {
                window.activate_window();
                instance.on_open(window, cx);
            });
        }
        Err(e) => {
            tracing::error!("cannot open modal overlay: {e:#}");
            shell.update(cx, |s, _| s.modal = None);
        }
    }
    shell.update(cx, |_, cx| cx.notify());
}

pub(crate) fn close_modal(shell: &Entity<Shell>, cx: &mut App) {
    let Some(prev) = shell.update(cx, |s, _| s.modal.take()) else { return };
    let instance = shell.read(cx).modal_panels.iter().find(|p| p.id == prev.panel).cloned();
    if let Some(p) = instance {
        p.on_close(cx);
    }
    surfaces::close_surface(shell, prev.display, SurfaceKind::OverlayModal, cx);
    shell.update(cx, |_, cx| cx.notify());
}
