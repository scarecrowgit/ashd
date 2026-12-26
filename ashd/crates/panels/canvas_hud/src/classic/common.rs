//! What the canvas chip and the strip header of the Classic design share, over today's
//! [`crate::common`]: the workspace label, label / button / card styling, sticky-hover-free hover
//! tracking and key pairs.

use gpui::{
    Context, Div, ElementId, Hsla, InteractiveElement as _, IntoElement, MouseExitEvent, ParentElement as _, Pixels, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, div, px,
};
use ashd_niri::{NiriState, niri_ipc::{Window as NiriWindow, Workspace}};
use ashd_tokens::metrics;
use ashd_ui::{Icon, Theme, hover_wash, icon};

use crate::common::KeyBinds;

/// Inner radius of a control in a bordered one: the control radius minus the 1 px border.
pub fn nested_radius(t: &Theme) -> Pixels {
    (t.radius_control - px(1.)).max(px(0.))
}

/// "Super+Left / Super+Right" when both exist, the one that exists, else `None`.
pub fn pair(binds: &KeyBinds, a: &str, b: &str, canvas: bool) -> Option<String> {
    match (binds.keys_for(a, canvas), binds.keys_for(b, canvas)) {
        (Some(x), Some(y)) => Some(format!("{x} / {y}")),
        (Some(x), None) | (None, Some(x)) => Some(x.to_string()),
        (None, None) => None,
    }
}

/// "02 code" — number and name as in the mockups. The number counts the *visible*
/// workspaces of the output (niri's `idx` also counts the hidden scratch workspace).
pub fn workspace_label(niri: &NiriState, ws: &Workspace) -> String {
    // a fullscreen workspace is labelled as its desk
    let ws = niri.desk(ws.id).unwrap_or(ws);
    let n = niri.visible_number(ws.id).unwrap_or((ws.idx as usize).max(1));
    match ws.name.as_deref().filter(|n| !n.is_empty()) {
        Some(name) => format!("{n:02} {name}"),
        None => format!("{n:02}"),
    }
}

/// Short name of a window for "focus: …": its title, else its app id.
pub fn window_label(w: &NiriWindow) -> String {
    let s = w.title.as_deref().filter(|t| !t.trim().is_empty()).or(w.app_id.as_deref()).unwrap_or("window");
    // Terminal titles are often the whole prompt: keep the chip short.
    const MAX: usize = 28;
    let mut out: String = s.chars().take(MAX).collect();
    if s.chars().count() > MAX {
        out.push('…');
    }
    out
}

/// The window "focus: …" names on workspace `ws`: the focused window if it is there,
/// else the workspace's active window.
pub fn focus_window<'a>(niri: &'a NiriState, ws: &Workspace) -> Option<&'a NiriWindow> {
    niri.focused_window()
        .filter(|w| w.workspace_id == Some(ws.id))
        .or_else(|| ws.active_window_id.and_then(|id| niri.windows.get(&id)))
}

// ── niri actions on a workspace ───────────────────────────────────────────────

// ── styling ───────────────────────────────────────────────────────────────────

/// Label role text (mono 10.5, caps per theme) in `color`.
pub fn label(text: impl AsRef<str>, color: Hsla, t: &Theme) -> Div {
    label_sized(text, metrics::type_scale::LABEL.0, color, t)
}

/// [`label`] at `size_px`.
pub fn label_sized(text: impl AsRef<str>, size_px: f32, color: Hsla, t: &Theme) -> Div {
    div()
        .flex_none()
        .whitespace_nowrap()
        .font_family(t.font_mono.clone())
        .text_size(px(size_px))
        .line_height(px(metrics::type_scale::LABEL.1))
        .text_color(color)
        .child(t.label_text(text.as_ref()))
}

/// A square bordered ghost button (desk-05: header prev/next 24, minimap zoom 28) with a
/// 13px icon. `hovered` comes from [`Hover`].
pub fn square_button(id: impl Into<ElementId>, ic: Icon, side: f32, _hovered: bool, t: &Theme) -> Stateful<Div> {
    // (the hover fill is eased by the wash itself; `_hovered` is kept for the callers)
    div()
        .id(id)
        .flex_none()
        .size(px(side))
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(t.line)
        .rounded(nested_radius(t))
        .cursor_pointer()
        .child(hover_wash(t.surface_2, Some(t.line), nested_radius(t)))
        .child(icon(ic, 13.).text_color(t.fg))
}

/// The floating chip/card look: `surface` fill, 1px `frame` border.
pub fn card(t: &Theme, radius: Pixels) -> Div {
    div().bg(t.surface).border_1().border_color(t.frame).rounded(radius)
}

// ── hover without stickiness ──────────────────────────────────────────────────

/// Which control of a passive panel is hovered. GPUI's `.hover()` style sticks in a
/// passive overlay once the pointer leaves the input region (no leave reaches the
/// element), so panels track hover themselves: `on_hover` transitions plus the window's
/// `MouseExitEvent` ([`hover_reset`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hover(pub Option<&'static str>);

impl Hover {
    pub fn is(&self, key: &'static str) -> bool {
        self.0 == Some(key)
    }

    /// Apply an `on_hover` transition of control `key`. `true` if it changed.
    pub fn set(&mut self, key: &'static str, inside: bool) -> bool {
        let next = if inside {
            Some(key)
        } else if self.0 == Some(key) {
            None
        } else {
            self.0
        };
        let changed = next != self.0;
        self.0 = next;
        changed
    }
}

/// Attach hover tracking of control `key` (stored where `get` points) to `el`.
pub fn track_hover<T: 'static>(
    el: Stateful<Div>,
    key: &'static str,
    get: fn(&mut T) -> &mut Hover,
    cx: &mut Context<T>,
) -> Stateful<Div> {
    el.on_hover(cx.listener(move |this, inside: &bool, _, cx| {
        if get(this).set(key, *inside) {
            cx.notify();
        }
    }))
}

/// An invisible element that clears the hover state when the pointer leaves the surface.
pub fn hover_reset<T: 'static>(get: fn(&mut T) -> &mut Hover, cx: &mut Context<T>) -> impl IntoElement {
    let this = cx.entity().downgrade();
    canvas(
        |_, _, _| {},
        move |_, _, window: &mut Window, _| {
            let this = this.clone();
            window.on_mouse_event(move |_: &MouseExitEvent, _, _, cx| {
                let _ = this.update(cx, |t, cx| {
                    if get(t).0.take().is_some() {
                        cx.notify();
                    }
                });
            });
        },
    )
    .absolute()
    .size_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_transitions() {
        let mut h = Hover::default();
        assert!(h.set("a", true) && h.is("a"));
        assert!(h.set("b", true) && h.is("b"));
        assert!(!h.set("a", false), "a late leave of another control changes nothing");
        assert!(h.set("b", false) && h.0.is_none());
    }
}
