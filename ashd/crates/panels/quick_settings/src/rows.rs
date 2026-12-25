//! The pieces every page of quick settings is made of and the shared kit does not have: a row
//! that is one button without a chevron, the value rows of the main page, page sections, the
//! footer of links, "Looking for …", and a wrapper that scrolls to what the keyboard reached.

use std::rc::Rc;

use ashd_tokens::metrics::{control, popup, text as ts};
use ashd_ui::{
    Icon, TextInput, anim, hovered, icon,
    kit::{self, focus_mark},
    mix, theme,
};
use gpui::{
    AnimationExt as _, AnyElement, App, ClickEvent, Div, ElementId, Entity, FocusHandle, FontWeight, HighlightStyle, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, StyledText, Window, canvas, div, point,
    prelude::*, px,
};

type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Text of a group starts here: after the glyph (20) and its gap (14).
pub const INDENT: f32 = popup::PAD + 34.0;

/// A section of a page (`.sec`): 16 px above, 20 at the sides.
pub fn sec() -> Div {
    div().flex().flex_col().flex_none().pt(px(16.)).px(px(popup::PAD))
}

/// The caption over a list, with a link at its right end.
pub fn sec_label(text: &'static str, right: Option<AnyElement>, cx: &App) -> Div {
    div().flex().items_center().justify_between().mb(px(8.)).child(kit::label(text, cx)).children(right)
}

/// The links at the end of a page (`margin 0 20; padding 14 0 8`), under a hairline.
pub fn foot(cx: &App) -> Div {
    div().flex().flex_none().items_center().gap(px(20.)).mx(px(popup::PAD)).pt(px(14.)).pb(px(8.)).border_t_1().border_color(theme(cx).line)
}

/// The focus handle of a control of our own, kept while it is on screen.
pub fn stop(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> FocusHandle {
    let key = ElementId::NamedChild(std::sync::Arc::new(id.into()), "stop".into());
    window.use_keyed_state(key, cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone()
}

/// A named text field: 13 px name, the 40 px field under it.
pub fn text_field(name: &'static str, input: &Entity<TextInput>, window: &Window, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.))
        .child(kit::meta(name, cx).mb(px(6.)))
        .child(kit::field(input.read(cx).is_focused(window), cx).child(div().flex_1().min_w(px(0.)).child(input.clone())))
}

// ── a row that is one button ──────────────────────────────────────────────────

/// `.s-set` without the chevron: a device (it unfolds), "Do not disturb" (it flips). The kit's
/// `setting` shows a chevron as soon as it can be clicked.
#[derive(IntoElement)]
pub struct Row {
    id: ElementId,
    icon: Icon,
    name: SharedString,
    sub: SharedString,
    line: bool,
    height: f32,
    control: Option<AnyElement>,
    on_click: Option<Click>,
}

pub fn row(id: impl Into<ElementId>, ic: Icon, name: impl Into<SharedString>, sub: impl Into<SharedString>) -> Row {
    Row { id: id.into(), icon: ic, name: name.into(), sub: sub.into(), line: true, height: control::SETTING_H, control: None, on_click: None }
}

impl Row {
    pub fn line(mut self, yes: bool) -> Self {
        self.line = yes;
        self
    }
    pub fn height(mut self, px: f32) -> Self {
        self.height = px;
        self
    }
    pub fn control(mut self, el: impl IntoElement) -> Self {
        self.control = Some(el.into_any_element());
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Row {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let active = self.on_click.is_some();
        let focus = active.then(|| stop(self.id.clone(), window, cx));
        let t = theme(cx).clone();
        let (muted, strong, subtle) = (t.fg_muted, t.strong, t.subtle);
        let (ic, name, sub, h) = (self.icon, self.name, self.sub, self.height);
        let content = hovered("row", move |p| {
            div()
                .min_h(px(h - 1.))
                .flex()
                .items_center()
                .gap(px(14.))
                .child(icon(ic, 20.).flex_none().text_color(mix(muted, strong, if active { p } else { 0. })))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .child(kit::clip(div()).text_size(px(ts::BODY.0)).line_height(px(ts::BODY.1)).font_weight(FontWeight::MEDIUM).text_color(strong).child(name))
                        .child(kit::clip(div()).text_size(px(ts::SMALL.0)).line_height(px(ts::SMALL.1)).text_color(subtle).child(sub)),
                )
        });
        div()
            .mx(px(popup::PAD))
            .min_h(px(h))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(14.))
            .when(self.line, |d| d.border_t_1().border_color(t.line))
            .font_family(t.font_sans.clone())
            .child(
                div()
                    .id(self.id)
                    .relative()
                    .flex_1()
                    .min_w(px(0.))
                    .child(content)
                    .when_some(focus.as_ref(), |d, f| d.track_focus(f).child(focus_mark(f, 8.)))
                    .when_some(self.on_click, |d, f| d.cursor_pointer().on_click(move |ev, window, cx| f(ev, window, cx))),
            )
            .children(self.control)
    }
}

// ── value rows ────────────────────────────────────────────────────────────────

/// `.s-light` with its glyph as a button (mute): glyph, slider, number.
pub fn value_row(
    id: impl Into<ElementId>,
    ic: Icon,
    on_icon: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
    slider: kit::Slider,
    value: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let Some(f) = on_icon else { return kit::slider_row(ic, slider, value, cx) };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(14.))
        .h(px(control::SLIDER_H))
        // 28 px to the pointer, 20 in the row
        .child(kit::icon_button(id, ic).ghost().tiny().icon_size(20.).m(px(-4.)).on_click(f))
        .child(slider)
        .child(kit::num(value, cx).w(px(28.)).text_color(theme(cx).strong).flex().justify_end())
}

// ── a chart, or why there is none yet ─────────────────────────────────────────

/// Do the points make a line? A single one is only a dot.
pub fn has_line(points: &[Option<f32>]) -> bool {
    points.windows(2).any(|w| w[0].is_some() && w[1].is_some())
}

/// In the place of a chart (`height` and its labels, so that the page does not jump when the line
/// comes): what is going to stand there.
pub fn no_line_yet(text: &'static str, height: f32, cx: &App) -> Div {
    div().flex().flex_col().justify_center().h(px(height + 22.)).child(kit::meta(text, cx))
}

// ── "Looking for …" ───────────────────────────────────────────────────────────

/// How bright the letter at `at` (0..=1 of the text) is when a sweep of 1.8 s is at `phase`:
/// `.lm-thinking`, a band 40 % wide that crosses a picture twice as wide as the text.
pub fn sweep(at: f32, phase: f32) -> f32 {
    // The band starts beyond the left end and leaves beyond the right one.
    let centre = -0.4 + 1.8 * phase;
    (1. - (at - centre).abs() / 0.4).clamp(0., 1.)
}

/// A sentence that says something is going on. Draw it only while it is: it asks for frames.
pub fn looking(text: &'static str, cx: &App) -> AnyElement {
    let t = theme(cx).clone();
    if anim::reduced_motion() {
        return kit::small(text, cx).into_any_element();
    }
    let n = text.chars().count().max(2) as f32 - 1.;
    div()
        .font_family(t.font_sans.clone())
        .text_size(px(ts::SMALL.0))
        .line_height(px(ts::SMALL.1))
        .with_animation("looking", gpui::Animation::new(std::time::Duration::from_millis(1800)).repeat(), move |el, phase| {
            let runs: Vec<_> = text
                .char_indices()
                .enumerate()
                .map(|(i, (at, c))| {
                    let color = mix(t.subtle, t.strong, sweep(i as f32 / n, phase));
                    (at..at + c.len_utf8(), HighlightStyle { color: Some(color), ..Default::default() })
                })
                .collect();
            el.child(StyledText::new(text).with_highlights(runs))
        })
        .into_any_element()
}

// ── the keyboard stays in the panel ───────────────────────────────────────────

/// Notices that the control with the keyboard focus went off the screen ("Disconnect" on the page
/// it takes away). GPUI then sends keys to the window's root, past the panel and past the host's
/// Escape: the panel has to take the focus back.
///
/// Asked once after every frame. A control that has just been given the focus is drawn only with
/// the next one, so a missing one counts when it is missing twice running.
pub struct Lost<T>(Option<T>);

impl<T> Default for Lost<T> {
    fn default() -> Self {
        Self(None)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Keyboard {
    /// It is on something one can see.
    Here,
    /// Ask again after the next frame.
    Unsure,
    /// Take it back.
    Gone,
}

impl<T: PartialEq> Lost<T> {
    /// `focused`: what has the focus, and whether the last frame drew it.
    pub fn look(&mut self, focused: Option<(T, bool)>) -> Keyboard {
        match focused {
            Some((_, true)) => {
                self.0 = None;
                Keyboard::Here
            }
            Some((f, false)) if self.0.as_ref() != Some(&f) => {
                self.0 = Some(f);
                Keyboard::Unsure
            }
            _ => {
                self.0 = None;
                Keyboard::Gone
            }
        }
    }
}

// ── the keyboard brings its row into view ─────────────────────────────────────

/// Room for a focus outline (2 px, 2 px off the control) inside a scrolling box, which clips
/// what stands out of it. The box takes it back with a margin of the same size: nothing moves.
pub const OUTLINE: f32 = 4.0;

/// The scroll offset (0 or less) that shows `top..bottom` in a view of `view` px; the three are
/// measured from the view's top edge at the present `offset`. What is taller than the view shows
/// its beginning.
pub fn offset_for(offset: f32, view: f32, top: f32, bottom: f32) -> f32 {
    if top < 0. || bottom - top > view {
        offset - top
    } else if bottom > view {
        offset - (bottom - view)
    } else {
        offset
    }
}

/// `el` inside the box of `scroll`: when Tab or an arrow moves the focus into it, the box scrolls
/// until it is seen.
pub fn in_view(id: impl Into<ElementId>, el: impl IntoElement, scroll: &ScrollHandle, window: &mut Window, cx: &mut App) -> Div {
    let state = window.use_keyed_state(id.into(), cx, |_, cx| (cx.focus_handle(), None::<FocusHandle>));
    let handle = state.read(cx).0.clone();
    let (scroll, inside) = (scroll.clone(), handle.clone());
    div().relative().flex_none().track_focus(&handle).child(el).child(
        canvas(
            |_, _, _| {},
            move |b, _, window, cx| {
                let now = window.focused(cx).filter(|_| inside.contains_focused(window, cx));
                if now == state.read(cx).1 {
                    return;
                }
                let left = now.is_none();
                state.update(cx, |s, _| s.1 = now);
                if left || !window.last_input_was_keyboard() {
                    return;
                }
                let view = scroll.bounds();
                let offset = scroll.offset();
                // with its outline
                let top = f32::from(b.top() - view.top()) - OUTLINE;
                let to = offset_for(f32::from(offset.y), f32::from(view.size.height), top, top + f32::from(b.size.height) + 2. * OUTLINE).min(0.);
                if (to - f32::from(offset.y)).abs() > 0.5 {
                    scroll.set_offset(point(offset.x, px(to)));
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_measurement_is_no_line() {
        assert!(!has_line(&[]));
        assert!(!has_line(&[None, None, Some(6.2)]), "right after the start");
        assert!(!has_line(&[Some(6.), None, Some(6.2)]));
        assert!(has_line(&[None, Some(6.), Some(6.2)]));
    }

    #[test]
    fn the_band_crosses_the_text_and_leaves_it() {
        assert_eq!(sweep(0., 0.), 0., "a new round starts dark");
        assert!(sweep(1., 1.) < 1e-5, "and ends dark");
        assert!((sweep(0.5, 0.5) - 1.).abs() < 1e-5);
        assert_eq!(sweep(0., 0.5), 0.);
    }

    #[test]
    fn a_control_that_left_the_screen_gives_the_keyboard_back() {
        // "Disconnect" had the focus and went with its page
        let mut l = Lost::default();
        assert_eq!(l.look(Some(("disconnect", true))), Keyboard::Here);
        assert_eq!(l.look(Some(("disconnect", false))), Keyboard::Unsure);
        assert_eq!(l.look(Some(("disconnect", false))), Keyboard::Gone);
        assert_eq!(l.look(Some(("panel", true))), Keyboard::Here);
        // a password field gets the focus before it is drawn: hands off
        assert_eq!(l.look(Some(("password", false))), Keyboard::Unsure);
        assert_eq!(l.look(Some(("password", true))), Keyboard::Here);
        // one goes and a new field takes over in between
        assert_eq!(l.look(Some(("row", false))), Keyboard::Unsure);
        assert_eq!(l.look(Some(("password", false))), Keyboard::Unsure);
        assert_eq!(l.look(None), Keyboard::Gone, "nothing has it");
    }

    #[test]
    fn the_focused_row_is_brought_into_view() {
        assert_eq!(offset_for(-100., 400., 50., 100.), -100., "seen: stay");
        assert_eq!(offset_for(-100., 400., -30., 28.), -70., "above");
        assert_eq!(offset_for(-100., 400., 380., 438.), -138., "below");
        assert_eq!(offset_for(0., 400., 20., 620.), -20., "taller than the view: its beginning");
    }
}
