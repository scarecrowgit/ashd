//! Shared building blocks (docs/design/pages/sys-04-components-ash.html). Everything reads
//! the [`Theme`](crate::Theme) global; nothing here owns state except [`slider`]'s drag
//! state (kept in GPUI element state, keyed by the slider id).
//!
//! Interactive components return `Stateful<Div>`; attach behaviour with `.on_click(..)`.
//! Components with a value take a callback compatible with `cx.listener`:
//! `toggle("wifi", on, cx.listener(|this, on: &bool, _, cx| …), cx)`.

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Div, ElementId, FontWeight, Hsla, InteractiveElement as _,
    MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, SharedString, Stateful, Window, canvas, div,
    prelude::*, px, relative,
};

use crate::{
    icons::{Icon, icon},
    metrics,
    theme::theme,
};

/// `color` at `alpha` opacity.
pub fn alpha(color: Hsla, alpha: f32) -> Hsla {
    Hsla { a: alpha, ..color }
}

/// Label role: mono 10.5, UPPERCASE, `fg-muted`. (GPUI has no letter-spacing; the
/// +0.08em tracking is dropped.)
pub fn label(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    let text: SharedString = text.into();
    div()
        .font_family(t.font_mono.clone())
        .text_size(px(metrics::type_scale::LABEL.0))
        .line_height(px(metrics::type_scale::LABEL.1))
        .text_color(t.fg_muted)
        .flex_none()
        .child(SharedString::from(text.to_uppercase()))
}

/// Mono text at the code size (12).
pub fn mono(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    div().font_family(t.font_mono.clone()).text_size(px(metrics::type_scale::CODE.0)).child(text.into())
}

/// Numeric role: mono 16/500 (clock, percentages).
pub fn numeric(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    div()
        .font_family(t.font_mono.clone())
        .text_size(px(metrics::type_scale::NUMERIC.0))
        .line_height(px(metrics::type_scale::NUMERIC.1))
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.fg)
        .child(text.into())
}

/// Title role: sans 15/600.
pub fn title(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    div()
        .font_family(t.font_sans.clone())
        .text_size(px(metrics::type_scale::TITLE.0))
        .line_height(px(metrics::type_scale::TITLE.1))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.fg)
        .child(text.into())
}

/// Keycap: 20 high, mono 10.5, 1px line border with a 2px bottom border.
pub fn keycap(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    div()
        .h(px(20.))
        .min_w(px(20.))
        .px(px(5.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .border_1()
        .border_b_2()
        .border_color(t.line)
        .rounded(t.radius_control)
        .font_family(t.font_mono.clone())
        .text_size(px(10.5))
        .text_color(t.fg_muted)
        .child(text.into())
}

/// 30×30 ghost icon button. Add `.on_click(..)` yourself.
pub fn icon_button(id: impl Into<ElementId>, ic: Icon, cx: &App) -> Stateful<Div> {
    icon_button_sized(id, ic, 30., 15., cx)
}

pub fn icon_button_sized(id: impl Into<ElementId>, ic: Icon, box_size: f32, icon_size: f32, cx: &App) -> Stateful<Div> {
    let t = theme(cx);
    let (hover_bg, fg) = (t.surface_2, t.fg);
    div()
        .id(id)
        .size(px(box_size))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(t.radius_control)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(icon(ic, icon_size).text_color(fg))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonKind {
    /// Accent fill, `on-accent` text.
    Primary,
    /// 1px line border.
    Secondary,
    /// No border.
    Ghost,
    /// `err` text, `err` border.
    Danger,
}

/// Text button, 30 high, sans 12.5/500. Add `.on_click(..)` yourself.
pub fn button(id: impl Into<ElementId>, text: impl Into<SharedString>, kind: ButtonKind, cx: &App) -> Stateful<Div> {
    let t = theme(cx);
    let base = div()
        .id(id)
        .h(px(metrics::CONTROL_H))
        .px(px(12.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .rounded(t.radius_control)
        .font_family(t.font_sans.clone())
        .text_size(px(metrics::type_scale::UI.0))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .child(text.into());
    let (accent, on_accent, line, fg, s2, err) = (t.accent, t.on_accent, t.line, t.fg, t.surface_2, t.err);
    match kind {
        ButtonKind::Primary => base.bg(accent).text_color(on_accent).hover(|s| s.opacity(0.9)),
        ButtonKind::Secondary => base.border_1().border_color(line).text_color(fg).hover(move |s| s.bg(s2)),
        ButtonKind::Ghost => base.text_color(fg).hover(move |s| s.bg(s2)),
        ButtonKind::Danger => base.border_1().border_color(err).text_color(err).hover(move |s| s.bg(s2)),
    }
}

/// Segmented control (Scroll | Canvas). Active segment: accent bg, `on-accent` text.
pub fn segmented(
    id: impl Into<ElementId>,
    items: impl IntoIterator<Item = impl Into<SharedString>>,
    selected: usize,
    on_select: impl Fn(&usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let t = theme(cx);
    let on_select = std::rc::Rc::new(on_select);
    let id: ElementId = id.into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .h(px(24.))
        .border_1()
        .border_color(t.line)
        .rounded(t.radius_control)
        .overflow_hidden()
        .font_family(t.font_mono.clone())
        .text_size(px(metrics::type_scale::LABEL.0))
        .children(items.into_iter().enumerate().map(|(ix, item)| {
            let active = ix == selected;
            let on_select = on_select.clone();
            let text: SharedString = item.into();
            let s2 = t.surface_2;
            div()
                .id(ix)
                .px(px(10.))
                .h_full()
                .flex()
                .items_center()
                .cursor_pointer()
                .when(active, |d| d.bg(t.accent).text_color(t.on_accent))
                .when(!active, |d| d.text_color(t.fg_muted).hover(move |s| s.bg(s2)))
                .child(SharedString::from(text.to_uppercase()))
                .on_click(move |_: &ClickEvent, window, cx| on_select(&ix, window, cx))
        }))
}

/// 28×16 switch. Accent track when on.
pub fn toggle(
    id: impl Into<ElementId>,
    on: bool,
    on_toggle: impl Fn(&bool, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let t = theme(cx);
    let (track, knob) = if on { (t.accent, t.on_accent) } else { (t.line, t.fg_muted) };
    div()
        .id(id)
        .w(px(28.))
        .h(px(16.))
        .flex_none()
        .rounded(px(8.).min(t.radius_control * 4.))
        .bg(track)
        .cursor_pointer()
        .relative()
        .child(
            div()
                .absolute()
                .top(px(3.))
                .left(if on { px(15.) } else { px(3.) })
                .size(px(10.))
                .rounded(px(5.).min(t.radius_control * 4.))
                .bg(knob),
        )
        .on_click(move |_, window, cx| on_toggle(&!on, window, cx))
}

/// Horizontal meter (cpu/mem in the status bar, volume in the OSD). `value` in 0..=1.
pub fn meter(value: f32, width: f32, cx: &App) -> Div {
    let t = theme(cx);
    let v = value.clamp(0.0, 1.0);
    div()
        .w(px(width))
        .h(px(4.))
        .flex_none()
        .bg(t.line)
        .rounded(t.radius_control)
        .child(div().h_full().w(relative(v)).bg(t.accent).rounded(t.radius_control))
}

#[derive(Default)]
struct SliderState {
    bounds: Option<Bounds<Pixels>>,
    dragging: bool,
}

/// Slider with click-to-set and drag. `value` in 0..=1; `on_change` gets the new value
/// on every move while dragging.
pub fn slider(
    id: impl Into<ElementId>,
    value: f32,
    on_change: impl Fn(&f32, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let id: ElementId = id.into();
    let state = window.use_keyed_state(id.clone(), cx, |_, _| SliderState::default());
    let t = theme(cx).clone();
    let v = value.clamp(0.0, 1.0);
    let on_change = std::rc::Rc::new(on_change);
    let value_at = |state: &SliderState, x: Pixels| -> Option<f32> {
        let b = state.bounds?;
        Some(((x - b.left()) / b.size.width).clamp(0.0, 1.0))
    };
    let (s_down, s_move, s_up, s_bounds) = (state.clone(), state.clone(), state.clone(), state);
    let (c_down, c_move) = (on_change.clone(), on_change);
    div()
        .id(id)
        .h(px(18.))
        .w_full()
        .flex()
        .items_center()
        .cursor_pointer()
        .child(
            div()
                .relative()
                .w_full()
                .h(px(4.))
                .bg(t.line)
                .rounded(t.radius_control)
                .child(div().h_full().w(relative(v)).bg(t.accent).rounded(t.radius_control))
                .child(
                    canvas(
                        move |bounds, _, cx| s_bounds.update(cx, |s, _| s.bounds = Some(bounds)),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                ),
        )
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
            let v = s_down.update(cx, |s, _| {
                s.dragging = true;
                value_at(s, ev.position.x)
            });
            if let Some(v) = v {
                c_down(&v, window, cx);
            }
        })
        .on_mouse_move(move |ev: &MouseMoveEvent, window, cx| {
            let v = s_move.read(cx);
            if v.dragging
                && ev.pressed_button == Some(MouseButton::Left)
                && let Some(v) = value_at(v, ev.position.x)
            {
                c_move(&v, window, cx);
            }
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| s_up.update(cx, |s, _| s.dragging = false))
}

/// 30-high list row with hover; `selected` uses `surface-2` + accent text.
pub fn list_row(id: impl Into<ElementId>, selected: bool, cx: &App) -> Stateful<Div> {
    let t = theme(cx);
    let s2 = t.surface_2;
    div()
        .id(id)
        .h(px(metrics::ROW_H))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(t.radius_control)
        .font_family(t.font_sans.clone())
        .text_size(px(metrics::type_scale::UI.0))
        .text_color(t.fg)
        .cursor_pointer()
        .when(selected, |d| d.bg(t.surface_2))
        .when(!selected, |d| d.hover(move |s| s.bg(s2)))
}

/// Flat panel (layer 0): `surface`, 1px `frame` border, panel radius. No shadow.
pub fn panel(cx: &App) -> Div {
    let t = theme(cx);
    div().bg(t.surface).border_1().border_color(t.frame).rounded(t.radius_panel)
}

/// Overlay panel (layer 2): like [`panel`] plus the overlay shadow. Menus, popups,
/// launcher.
pub fn overlay_panel(cx: &App) -> Div {
    let t = theme(cx);
    panel(cx).shadow(t.shadow_overlay())
}

/// 1px horizontal divider.
pub fn hline(cx: &App) -> Div {
    div().h(px(1.)).w_full().flex_none().bg(theme(cx).line)
}

/// 1px vertical divider.
pub fn vline(cx: &App) -> Div {
    div().w(px(1.)).h_full().flex_none().bg(theme(cx).line)
}

/// An empty element (for `Option`-less "render nothing" returns).
pub fn empty() -> AnyElement {
    div().into_any_element()
}
