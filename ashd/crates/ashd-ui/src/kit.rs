//! The Lumen kit: text, boxes, controls and rows of the shell's panels as the design draws them
//! (kit/mock/RULES.md, `ashd.css`). Used through the module, so that the short names do not
//! collide with the older kit next to it:
//!
//! ```ignore
//! use ashd_ui::{kit, Icon};
//! kit::popup(cx).w(px(400.))
//!     .child(kit::head("Wi-Fi", cx).child(kit::toggle("wifi", on).on_change(cx.listener(Self::set_wifi))))
//!     .child(kit::item("home", selected).icon(Icon::Wifi).title("Home").trailing("5 GHz"))
//! ```
//!
//! - Text and boxes are functions returning a `Div`: style them further as you like.
//! - Controls are builders (`kit::button("ok", "Keep it").primary().on_click(..)`) that take part
//!   in the layout as elements. Every one of them can be styled (`.flex_1()`, `.ml_auto()`), has
//!   a tab stop, shows the focus outline when the keyboard is used, and answers Enter / Space
//!   (and the arrows where it has a value). Put [`focus_scope`] on the panel's root to get Tab,
//!   Shift+Tab, Up and Down between them.
//! - Callbacks take a reference first, so `cx.listener(|this, v: &bool, window, cx| ..)` fits.
//!
//! No red, no green: a state is said in words, brightness or the white card ([`now_card`]).

use std::{ops::Range, rc::Rc};

use gpui::{
    AnyElement, AnyView, App, Bounds, ClickEvent, Context, Div, ElementId, FocusHandle, FontWeight,
    HighlightStyle, Hsla, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, Pixels, Refineable as _, Render, RenderOnce, SharedString, Stateful, StatefulInteractiveElement,
    StyleRefinement, Styled, StyledText, UnderlineStyle, Window, canvas, div, fill, prelude::*, px, relative,
};

use crate::{
    anim::motion,
    fx::{follow, hover_wash, hovered, mix},
    icons::{Icon, icon},
    light::{self, Lit, light_line, lit},
    metrics::{control, light as lm, popup as pm, radius, text as ts},
    presence::Timing,
    theme::{Theme, theme},
    ui::alpha,
};

type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type Set<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

const FADE: Timing = Timing::new(motion::lumen::HOVER, motion::EASE_MOVE);
const KNOB: Timing = Timing::new(motion::lumen::BASE, motion::EASE_MOVE);

fn clear() -> Hsla {
    gpui::transparent_black()
}

// ── text ──────────────────────────────────────────────────────────────────────

fn sans(text: impl Into<SharedString>, (size, line): (f32, f32), weight: FontWeight, color: Hsla, t: &Theme) -> Div {
    div()
        .font_family(t.font_sans.clone())
        .text_size(px(size))
        .line_height(px(line))
        .font_weight(weight)
        .text_color(color)
        .child(text.into())
}

fn mono_text(text: impl Into<SharedString>, (size, line): (f32, f32), color: Hsla, t: &Theme) -> Div {
    div().font_family(t.font_mono.clone()).text_size(px(size)).line_height(px(line)).text_color(color).child(text.into())
}

/// 40/44 medium, strong: the day, "3%", a calculator's answer. (No letter-spacing in this GPUI:
/// display and title run a few percent wider than the mock.)
pub fn display(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    sans(text, ts::DISPLAY, FontWeight::MEDIUM, t.strong, t)
}

/// 26/31 medium, strong: "How should it look?", "Nothing playing".
pub fn title(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    sans(text, ts::TITLE, FontWeight::MEDIUM, t.strong, t)
}

/// 18/23.5 medium, strong: the name of a page or a dialog.
pub fn heading(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    sans(text, ts::HEADING, FontWeight::MEDIUM, t.strong, t)
}

/// 15/21 medium, strong: a toast's title.
pub fn lead(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    sans(text, ts::LEAD, FontWeight::MEDIUM, t.strong, t)
}

/// 14/20, `fg`. `.font_weight(FontWeight::MEDIUM).text_color(t.strong)` for a row's name.
pub fn body(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    sans(text, ts::BODY, FontWeight::NORMAL, t.fg, t)
}

/// 13/18, `fg_muted`: the sentence under a name.
pub fn small(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    sans(text, ts::SMALL, FontWeight::NORMAL, t.fg_muted, t)
}

/// [`small`] in `subtle`: ages, hints, what may be overlooked.
pub fn meta(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    sans(text, ts::SMALL, FontWeight::NORMAL, t.subtle, t)
}

/// 13/20 mono, `fg`: commands, paths, values.
pub fn mono(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    mono_text(text, ts::MONO, t.fg, t)
}

/// 12/16 mono, `fg`, never wraps: figures.
pub fn num(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    mono_text(text, ts::NUM, t.fg, t).whitespace_nowrap().flex_none()
}

/// 11/15.5 mono capitals, `subtle`: the name of a group.
pub fn label(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    let text: SharedString = text.into();
    mono_text(t.label_text(&text), ts::LABEL, t.subtle, t).whitespace_nowrap().flex_none()
}

/// One line that ends in "…" when it does not fit: wrap any text helper that shares a row with
/// something else. `clip(kit::body(name, cx)).flex_1()`.
pub fn clip(el: Div) -> Div {
    el.min_w(px(0.)).overflow_hidden().whitespace_nowrap().text_ellipsis()
}

/// `text` with the matched byte `ranges` strong and underlined (`.s-hit`); the rest keeps the
/// colour around it. Ranges must be in order, not overlap, and lie on char boundaries.
pub fn matched(text: impl Into<SharedString>, ranges: &[Range<usize>], cx: &App) -> StyledText {
    let strong = theme(cx).strong;
    let hit = HighlightStyle {
        color: Some(strong),
        underline: Some(UnderlineStyle { thickness: px(1.), color: Some(strong), wavy: false }),
        ..Default::default()
    };
    StyledText::new(text).with_highlights(ranges.iter().cloned().map(|r| (r, hit)).collect::<Vec<_>>())
}

/// Join neighbouring matched characters into the runs [`matched`] wants: `indices` are byte
/// offsets of matched characters in `text`, in order (a fuzzy matcher's answer).
pub fn match_runs(text: &str, indices: &[usize]) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    for &i in indices {
        let Some(c) = text.get(i..).and_then(|s| s.chars().next()) else { continue };
        let end = i + c.len_utf8();
        match runs.last_mut() {
            Some(r) if r.end == i => r.end = end,
            Some(r) if i < r.end => {}
            _ => runs.push(i..end),
        }
    }
    runs
}

// ── keyboard focus ────────────────────────────────────────────────────────────

/// Tab / Shift+Tab and Down / Up move the keyboard focus between the controls inside `el`.
/// For the root of a panel whose controls are used one by one (quick settings, dialogs); a panel
/// with a selection of its own (launcher, clipboard, session) keeps its own key handler. A text
/// input keeps its keys: move on from its `Tab` / `Down` event with `window.focus_next(cx)`.
pub fn focus_scope<E: InteractiveElement>(el: E) -> E {
    el.on_key_down(|ev: &KeyDownEvent, window, cx| {
        let m = &ev.keystroke.modifiers;
        if m.control || m.alt || m.platform {
            return;
        }
        match ev.keystroke.key.as_str() {
            "tab" if m.shift => window.focus_prev(cx),
            "tab" | "down" => window.focus_next(cx),
            "up" => window.focus_prev(cx),
            _ => return,
        }
        cx.stop_propagation();
    })
}

/// The control's own focus handle, kept as long as the control is on screen.
fn handle_of(id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    let key = ElementId::NamedChild(std::sync::Arc::new(id.clone()), "focus".into());
    window.use_keyed_state(key, cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone()
}

/// The keyboard focus outline: 2 px `strong`, 2 px outside the control. Child of a positioned
/// control that tracks `handle`; `radius` is the control's. Shown only while the keyboard is
/// used. The kit's controls have it already.
pub fn focus_mark(handle: &FocusHandle, radius: f32) -> impl IntoElement + use<> {
    focus_outline(handle, radius, false)
}

/// The outline's colour: it stands on what is around the control, a dark surface or the
/// "needs you now" card.
fn focus_color(on_white: bool, t: &Theme) -> Hsla {
    if on_white { t.on_accent } else { t.strong }
}

fn focus_outline(handle: &FocusHandle, radius: f32, on_white: bool) -> impl IntoElement + use<> {
    let handle = handle.clone();
    canvas(
        |_, _, _| {},
        move |b, _, window, cx| {
            if handle.is_focused(window) && window.last_input_was_keyboard() {
                let color = focus_color(on_white, theme(cx));
                window.paint_quad(
                    fill(b.dilate(px(4.)), clear()).corner_radii(px(radius + 4.)).border_widths(px(2.)).border_color(color),
                );
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// `Styled` for a builder with a `style` field; the refinement goes on its root element.
macro_rules! styled {
    ($($t:ty),*) => {$(
        impl Styled for $t {
            fn style(&mut self) -> &mut StyleRefinement {
                &mut self.style
            }
        }
    )*};
}

fn refined<E: Styled>(mut el: E, style: &StyleRefinement) -> E {
    el.style().refine(style);
    el
}

// ── boxes ─────────────────────────────────────────────────────────────────────

/// The popup box: `surface`, 1 px `line_2`, radius 14, a column, blocks the pointer, and the lit
/// frame around it (ring and glow, not clipped by the popup's own `overflow_hidden()`). Set the
/// width and add children. `.lit(false)` for a box without the light. No shadow.
#[track_caller]
pub fn popup(cx: &App) -> Lit<Div> {
    let t = theme(cx);
    lit(
        radius::POPUP,
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .bg(t.surface)
            .border_1()
            .border_color(t.line_2)
            .rounded(px(radius::POPUP))
            .font_family(t.font_sans.clone())
            .text_size(px(ts::BODY.0))
            .line_height(px(ts::BODY.1))
            .text_color(t.fg)
            .occlude(),
    )
}

/// A dialog inside a window, or the chosen card: `surface`, `line_2`, radius `radius`, with the
/// white top edge.
pub fn edge_card(r: f32, cx: &App) -> Div {
    let t = theme(cx);
    div().relative().bg(t.surface).border_1().border_color(clear()).rounded(px(r)).text_color(t.fg).child(light::lit_edge(r))
}

/// "It needs you now": the one filled card, `accent` with `on_accent` text, radius 14. Use
/// [`now_heading`], [`now_text`], `.on_white()` of buttons and light lines inside. For the card
/// inside quick settings: `.rounded(px(10.))`.
pub fn now_card(cx: &App) -> Div {
    let t = theme(cx);
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .bg(t.accent)
        .rounded(px(radius::POPUP))
        .font_family(t.font_sans.clone())
        .text_size(px(ts::BODY.0))
        .line_height(px(ts::BODY.1))
        .text_color(t.on_accent)
        .occlude()
}

/// Any strong text helper for the white card: `now_strong(kit::display("3%", cx), cx)`.
pub fn now_strong(el: Div, cx: &App) -> Div {
    el.text_color(theme(cx).on_accent)
}

/// The sentence on the white card (13/18, or give it another size).
pub fn now_text(text: impl Into<SharedString>, cx: &App) -> Div {
    small(text, cx).text_color(theme(cx).now_muted)
}

/// Header of a popup: 56 high at least, padding 0 20, the name takes the room. Add a
/// [`toggle`], a [`link`] or a count after it, [`back_button`] with [`head_back`].
pub fn head(text: impl Into<SharedString>, cx: &App) -> Div {
    head_empty().child(clip(heading(text, cx)).flex_1())
}

/// [`head`] without a name, for a header of your own.
pub fn head_empty() -> Div {
    div().flex().flex_none().items_center().gap(px(10.)).min_h(px(pm::HEAD_H)).px(px(pm::PAD))
}

/// [`head_empty`] with a hairline under it that [`tabs`] can stand on.
pub fn head_lined(cx: &App) -> Div {
    light::lined(head_empty(), light::Edge::Bottom, cx)
}

/// Header of a page inside a popup: "‹" (goes back) and the page's name.
pub fn head_back(
    text: impl Into<SharedString>,
    on_back: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    head_empty().child(icon_button("back", Icon::ChevronLeft).ghost().tiny().ml(px(-8.)).on_click(on_back)).child(clip(heading(text, cx)).flex_1())
}

/// Hairline inside a popup: 1 px `line`, 20 px in from both sides.
pub fn rule(cx: &App) -> Div {
    div().h(px(1.)).mx(px(pm::PAD)).flex_none().bg(theme(cx).line)
}

/// "Nothing playing": a title and a sentence, left aligned, 24 px around. Add a button.
pub fn empty(text: impl Into<SharedString>, hint: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    div()
        .flex()
        .flex_col()
        .items_start()
        .p(px(pm::PAD))
        .child(title(text, cx))
        .child(body(hint, cx).text_color(t.fg_muted).mt(px(8.)))
}

// ── keycaps ───────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum KeyTone {
    /// `subtle` text, `line_2` border: a hint.
    #[default]
    Subtle,
    /// `fg` text: the keys of the cheatsheet.
    Ink,
    /// `strong` text, `line_3` border: "Super goes with every key below".
    Strong,
}

/// A keycap: mono 11/18, radius 5, padding 0 6.
pub fn keycap(text: impl Into<SharedString>, tone: KeyTone, cx: &App) -> Div {
    let t = theme(cx);
    let (fg, line) = match tone {
        KeyTone::Subtle => (t.subtle, t.line_2),
        KeyTone::Ink => (t.fg, t.line_2),
        KeyTone::Strong => (t.strong, t.line_3),
    };
    div()
        .flex_none()
        .px(px(6.))
        .border_1()
        .border_color(line)
        .rounded(px(radius::KEY))
        .font_family(t.font_mono.clone())
        .text_size(px(ts::LABEL.0))
        .line_height(px(18.))
        .whitespace_nowrap()
        .text_color(fg)
        .child(text.into())
}

/// The row of hints at the end of a footer: `[(&["Enter"], "Paste"), (&["←", "→"], "Try")]`.
pub fn key_hints<'a>(hints: impl IntoIterator<Item = (&'a [&'a str], &'a str)>, cx: &App) -> Div {
    div().flex().flex_none().items_center().gap(px(18.)).children(hints.into_iter().map(|(keys, what)| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .children(keys.iter().map(|k| keycap(k.to_string(), KeyTone::Subtle, cx)))
            .child(meta(what.to_string(), cx).whitespace_nowrap())
    }))
}

// ── button ────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Face {
    #[default]
    Plain,
    Primary,
    /// No border: a glyph that gets a plate under the pointer.
    Ghost,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Size {
    #[default]
    Full,
    Small,
    /// 28 px, radius 8: back, close.
    Tiny,
    /// 36 px, radius 8: the capture toolbar.
    Tool,
}

/// A button, 40 high, 14 medium, radius 10, `line_2` border. `.primary()` is the one filled
/// button of a view.
pub fn button(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Button {
    Button::new(id.into(), Some(text.into()), None)
}

/// A square button with a glyph (40×40; `.small()` 32, `.tiny()` 28). `.ghost()` for one
/// without a border.
pub fn icon_button(id: impl Into<ElementId>, ic: Icon) -> Button {
    Button::new(id.into(), None, Some(ic))
}

/// The × of a note or a toast: 28×28, `subtle`, a plate under the pointer.
pub fn close_button(id: impl Into<ElementId>) -> Button {
    icon_button(id, Icon::Close).ghost().tiny()
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    text: Option<SharedString>,
    icon: Option<Icon>,
    icon_size: Option<f32>,
    face: Face,
    size: Size,
    round: bool,
    on_white: bool,
    disabled: bool,
    focusable: bool,
    on_click: Option<Click>,
    style: StyleRefinement,
}

impl Button {
    fn new(id: ElementId, text: Option<SharedString>, icon: Option<Icon>) -> Self {
        Self {
            id,
            text,
            icon,
            icon_size: None,
            face: Face::default(),
            size: Size::default(),
            round: false,
            on_white: false,
            disabled: false,
            focusable: true,
            on_click: None,
            style: StyleRefinement::default(),
        }
    }

    /// Filled with the light: the one main action of a view.
    pub fn primary(mut self) -> Self {
        self.face = Face::Primary;
        self
    }

    pub fn ghost(mut self) -> Self {
        self.face = Face::Ghost;
        self
    }

    /// 32 high, 13 px, radius 8.
    pub fn small(mut self) -> Self {
        self.size = Size::Small;
        self
    }

    /// 28 high, radius 8.
    pub fn tiny(mut self) -> Self {
        self.size = Size::Tiny;
        self
    }

    /// 36 high, 13 px, radius 8.
    pub fn tool(mut self) -> Self {
        self.size = Size::Tool;
        self
    }

    /// A circle (media controls); set the size with `.size(px(48.))`.
    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }

    /// A glyph before the text.
    pub fn icon(mut self, ic: Icon) -> Self {
        self.icon = Some(ic);
        self
    }

    pub fn icon_size(mut self, px: f32) -> Self {
        self.icon_size = Some(px);
        self
    }

    /// Colours for the white card.
    pub fn on_white(mut self) -> Self {
        self.on_white = true;
        self
    }

    /// 40 % opacity, no pointer, no focus.
    pub fn disabled(mut self, yes: bool) -> Self {
        self.disabled = yes;
        self
    }

    /// `false`: no tab stop (a panel that handles its keys itself).
    pub fn focusable(mut self, yes: bool) -> Self {
        self.focusable = yes;
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

styled!(Button);

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = (self.focusable && !self.disabled).then(|| handle_of(&self.id, window, cx));
        let t = theme(cx).clone();
        let (h, r, font, pad, glyph) = match self.size {
            Size::Full => (control::BUTTON_H, radius::CONTROL, ts::BODY.0, 16., 18.),
            Size::Small => (control::BUTTON_SM_H, radius::ROW, ts::SMALL.0, 12., 16.),
            Size::Tiny => (control::CLOSE, radius::ROW, ts::SMALL.0, 8., 16.),
            Size::Tool => (36., radius::ROW, ts::SMALL.0, 12., 18.),
        };
        // (fill, border, text) at rest and under the pointer
        let ink = t.on_accent;
        let (rest, over) = match (self.face, self.on_white) {
            (Face::Primary, false) => {
                let up = if t.prism.is_some() { t.fg } else { t.accent_hover() };
                ((t.accent, t.accent, t.on_accent), (up, up, t.on_accent))
            }
            (Face::Primary, true) => ((ink, ink, t.accent), (ink, ink, t.accent)),
            (Face::Plain, false) => ((clear(), t.line_2, t.fg), (t.surface_2, t.line_3, t.fg)),
            (Face::Plain, true) => ((clear(), alpha(ink, 0.24), ink), (alpha(ink, 0.06), alpha(ink, 0.5), ink)),
            (Face::Ghost, false) => ((clear(), clear(), t.fg_muted), (t.surface_2, clear(), t.strong)),
            (Face::Ghost, true) => ((clear(), clear(), t.now_muted), (alpha(ink, 0.06), clear(), ink)),
        };
        let r = if self.round { 999. } else { r };
        let (icon_only, icon_size) = (self.text.is_none(), self.icon_size.unwrap_or(glyph));
        let (text, ic, sans) = (self.text, self.icon, t.font_sans.clone());
        let enabled = !self.disabled;
        let face = hovered("face", move |p| {
            let p = if enabled { p } else { 0. };
            let fg = mix(rest.2, over.2, p);
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .when(!icon_only, |d| d.px(px(pad - 1.)))
                .border_1()
                .border_color(mix(rest.1, over.1, p))
                .bg(mix(rest.0, over.0, p))
                .rounded(px(r))
                .font_family(sans)
                .text_size(px(font))
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .text_color(fg)
                .children(ic.map(|ic| icon(ic, icon_size).text_color(fg)))
                .children(text)
        });
        let el = div()
            .id(self.id)
            .relative()
            .flex_none()
            .h(px(h))
            .when(icon_only, |d| d.w(px(h)))
            .rounded(px(r))
            .child(face)
            .when_some(focus.as_ref(), |d, f| d.track_focus(f).child(focus_outline(f, r.min(24.), self.on_white)))
            .when(self.disabled, |d| d.opacity(0.4).cursor_not_allowed())
            .when(enabled, |d| d.cursor_pointer().active(|s| s.opacity(0.86)))
            .when_some(self.on_click.filter(|_| enabled), |d, f| d.on_click(move |ev, window, cx| f(ev, window, cx)));
        refined(el, &self.style)
    }
}

// ── link ──────────────────────────────────────────────────────────────────────

/// An underlined action in a sentence or a footer (`.s-act`): 13/18, `fg_muted`, strong under the
/// pointer.
pub fn link(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Link {
    Link { id: id.into(), text: text.into(), focusable: true, on_click: None, style: StyleRefinement::default() }
}

#[derive(IntoElement)]
pub struct Link {
    id: ElementId,
    text: SharedString,
    focusable: bool,
    on_click: Option<Click>,
    style: StyleRefinement,
}

impl Link {
    pub fn focusable(mut self, yes: bool) -> Self {
        self.focusable = yes;
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

styled!(Link);

impl RenderOnce for Link {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.focusable.then(|| handle_of(&self.id, window, cx));
        let t = theme(cx).clone();
        let (muted, strong, line, text) = (t.fg_muted, t.strong, t.line_3, self.text);
        let el = div()
            .id(self.id)
            .relative()
            .flex_none()
            .cursor_pointer()
            .font_family(t.font_sans.clone())
            .text_size(px(ts::SMALL.0))
            .line_height(px(ts::SMALL.1))
            .whitespace_nowrap()
            // The underline is a border: GPUI's own has no offset, the mock's stands 3 px off.
            .child(hovered("text", move |p| div().text_color(mix(muted, strong, p)).border_b_1().border_color(line).child(text)))
            .when_some(focus.as_ref(), |d, f| d.track_focus(f).child(focus_mark(f, 2.)))
            .when_some(self.on_click, |d, f| d.on_click(move |ev, window, cx| f(ev, window, cx)));
        refined(el, &self.style)
    }
}

// ── toggle, check, choice, pick ───────────────────────────────────────────────

/// The switch: 36×20, a 16 px knob; on is the light with a dark knob. `on_change` gets the new
/// value.
pub fn toggle(id: impl Into<ElementId>, on: bool) -> Toggle {
    Toggle { id: id.into(), on, disabled: false, focusable: true, on_change: None, style: StyleRefinement::default() }
}

#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    on: bool,
    disabled: bool,
    focusable: bool,
    on_change: Option<Set<bool>>,
    style: StyleRefinement,
}

impl Toggle {
    pub fn disabled(mut self, yes: bool) -> Self {
        self.disabled = yes;
        self
    }

    pub fn focusable(mut self, yes: bool) -> Self {
        self.focusable = yes;
        self
    }

    pub fn on_change(mut self, f: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

styled!(Toggle);

impl RenderOnce for Toggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = (self.focusable && !self.disabled).then(|| handle_of(&self.id, window, cx));
        let t = theme(cx).clone();
        let (off, on_bg, knob_off, knob_on) = (t.control_off, t.light(), t.control_knob, t.on_accent);
        let to = if self.on { 1. } else { 0. };
        // The knob glides (280 ms), the colours are there sooner (180 ms).
        let track = follow("track", to, FADE, move |p| div().absolute().size_full().rounded_full().bg(mix(off, on_bg, p))).fade();
        let travel = control::TOGGLE_W - control::TOGGLE_KNOB - 4.;
        let knob = follow("knob", to, KNOB, move |p| {
            div()
                .absolute()
                .top(px(2.))
                .left(px(2. + travel * p))
                .size(px(control::TOGGLE_KNOB))
                .rounded_full()
                .bg(mix(knob_off, knob_on, (p * 1.5).min(1.)))
        });
        let next = !self.on;
        let el = div()
            .id(self.id)
            .relative()
            .flex_none()
            .w(px(control::TOGGLE_W))
            .h(px(control::TOGGLE_H))
            .child(track)
            .child(knob)
            .when_some(focus.as_ref(), |d, f| d.track_focus(f).child(focus_mark(f, 10.)))
            .when(self.disabled, |d| d.opacity(0.4).cursor_not_allowed())
            .when(!self.disabled, |d| d.cursor_pointer())
            .when_some(self.on_change.filter(|_| !self.disabled), |d, f| {
                d.on_click(move |_, window, cx| {
                    // Inside a row that opens something: the switch only switches.
                    cx.stop_propagation();
                    f(&next, window, cx)
                })
            });
        refined(el, &self.style)
    }
}

/// A tick box with its word (`.s-check`): 14 px box, radius 4, 13 px text.
pub fn check(id: impl Into<ElementId>, text: impl Into<SharedString>, on: bool) -> Check {
    Check { id: id.into(), text: text.into(), on, disabled: false, focusable: true, on_change: None, style: StyleRefinement::default() }
}

#[derive(IntoElement)]
pub struct Check {
    id: ElementId,
    text: SharedString,
    on: bool,
    disabled: bool,
    focusable: bool,
    on_change: Option<Set<bool>>,
    style: StyleRefinement,
}

impl Check {
    /// Stays as it is ("Shell" on the theme board): full brightness, no pointer.
    pub fn locked(mut self, yes: bool) -> Self {
        self.disabled = yes;
        self
    }

    pub fn focusable(mut self, yes: bool) -> Self {
        self.focusable = yes;
        self
    }

    pub fn on_change(mut self, f: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

styled!(Check);

impl RenderOnce for Check {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = (self.focusable && !self.disabled).then(|| handle_of(&self.id, window, cx));
        let t = theme(cx).clone();
        let (muted, strong, line, light) = (t.fg_muted, t.strong, t.line_3, t.light());
        let (text, next) = (self.text, !self.on);
        let el = div()
            .id(self.id)
            .relative()
            .flex_none()
            .h(px(32.))
            .child(
                follow("check", if self.on { 1. } else { 0. }, FADE, move |p| {
                    div().h_full().flex().items_center().gap(px(9.)).text_color(mix(muted, strong, p)).child(ring_mark(14., 4., 4., p, line, light)).child(text)
                }),
            )
            .font_family(t.font_sans.clone())
            .text_size(px(ts::SMALL.0))
            .line_height(px(ts::SMALL.1))
            .when_some(focus.as_ref(), |d, f| d.track_focus(f).child(focus_mark(f, 4.)))
            .when(!self.disabled, |d| d.cursor_pointer())
            .when_some(self.on_change.filter(|_| !self.disabled), |d, f| d.on_click(move |_, window, cx| f(&next, window, cx)));
        refined(el, &self.style)
    }
}

/// A box or circle whose border grows from 1 px to `full` px as `p` goes to 1.
fn ring_mark(size: f32, r: f32, full: f32, p: f32, off: Hsla, on: Hsla) -> Div {
    div().size(px(size)).flex_none().rounded(px(r)).border(px(1. + (full - 1.) * p)).border_color(mix(off, on, p))
}

/// One of several (`.s-choice`): a radio mark, a name, and what stands at the right end; 44 high
/// with a hairline above. `on_choose` also fires for the chosen one (ignore it).
pub fn choice(id: impl Into<ElementId>, text: impl Into<SharedString>, on: bool) -> Choice {
    Choice {
        id: id.into(),
        text: text.into(),
        on,
        line: true,
        focusable: true,
        trailing: None,
        on_choose: None,
        style: StyleRefinement::default(),
    }
}

#[derive(IntoElement)]
pub struct Choice {
    id: ElementId,
    text: SharedString,
    on: bool,
    line: bool,
    focusable: bool,
    trailing: Option<AnyElement>,
    on_choose: Option<Click>,
    style: StyleRefinement,
}

impl Choice {
    /// Right end: `kit::meta("84%", cx)`.
    pub fn trailing(mut self, el: impl IntoElement) -> Self {
        self.trailing = Some(el.into_any_element());
        self
    }

    /// `false`: no hairline above (the first of a list).
    pub fn line(mut self, yes: bool) -> Self {
        self.line = yes;
        self
    }

    pub fn focusable(mut self, yes: bool) -> Self {
        self.focusable = yes;
        self
    }

    pub fn on_choose(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_choose = Some(Rc::new(f));
        self
    }
}

styled!(Choice);

impl RenderOnce for Choice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.focusable.then(|| handle_of(&self.id, window, cx));
        let t = theme(cx).clone();
        let (muted, strong, line, light) = (t.fg_muted, t.strong, t.line_3, t.light());
        let text = self.text;
        let row = follow("choice", if self.on { 1. } else { 0. }, FADE, move |p| {
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .items_center()
                .gap(px(12.))
                .text_color(mix(muted, strong, p))
                .child(ring_mark(16., 8., 5., p, line, light))
                .child(clip(div()).flex_1().child(text))
        });
        let el = div()
            .id(self.id)
            .relative()
            .w_full()
            .min_h(px(control::CHOICE_H))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .when(self.line, |d| d.border_t_1().border_color(t.line))
            .font_family(t.font_sans.clone())
            .text_size(px(ts::BODY.0))
            .line_height(px(ts::BODY.1))
            .cursor_pointer()
            .child(row)
            .children(self.trailing)
            .when_some(focus.as_ref(), |d, f| d.track_focus(f).child(focus_mark(f, radius::ROW)))
            .when_some(self.on_choose, |d, f| d.on_click(move |ev, window, cx| f(ev, window, cx)));
        refined(el, &self.style)
    }
}

/// The segmented pick: 3 px inside a `line_2` box of radius 10, segments 30 high, the chosen one
/// on `line`. Left / Right change it when it has the focus.
pub fn pick(id: impl Into<ElementId>, chosen: usize) -> Pick {
    Pick {
        id: id.into(),
        chosen,
        items: Vec::new(),
        bare: false,
        focusable: true,
        on_pick: None,
        style: StyleRefinement::default(),
    }
}

#[derive(IntoElement)]
pub struct Pick {
    id: ElementId,
    chosen: usize,
    items: Vec<(Option<Icon>, SharedString)>,
    bare: bool,
    focusable: bool,
    on_pick: Option<Set<usize>>,
    style: StyleRefinement,
}

impl Pick {
    pub fn item(mut self, text: impl Into<SharedString>) -> Self {
        self.items.push((None, text.into()));
        self
    }

    pub fn icon_item(mut self, ic: Icon, text: impl Into<SharedString>) -> Self {
        self.items.push((Some(ic), text.into()));
        self
    }

    pub fn items<S: Into<SharedString>>(mut self, items: impl IntoIterator<Item = S>) -> Self {
        self.items.extend(items.into_iter().map(|s| (None, s.into())));
        self
    }

    /// Without the box, segments 36 high and as wide as their text: the capture toolbar.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    pub fn focusable(mut self, yes: bool) -> Self {
        self.focusable = yes;
        self
    }

    pub fn on_pick(mut self, f: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(f));
        self
    }
}

styled!(Pick);

impl RenderOnce for Pick {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.focusable.then(|| handle_of(&self.id, window, cx));
        let t = theme(cx).clone();
        let (bare, chosen, n) = (self.bare, self.chosen, self.items.len());
        let (h, r, pad) = if bare { (36., radius::ROW, 12.) } else { (control::PICK_H, 7., 10.) };
        let on_pick = self.on_pick;
        let segments = self.items.into_iter().enumerate().map(|(i, (ic, text))| {
            let (on, f) = (i == chosen, on_pick.clone());
            let (plate, muted, strong) = (t.line, t.fg_muted, t.strong);
            let sel = follow("sel", if on { 1. } else { 0. }, FADE, move |p| {
                div().absolute().size_full().top_0().left_0().rounded(px(r)).bg(alpha(plate, p))
            })
            .fade();
            div()
                .id(i)
                .relative()
                .h(px(h))
                .when(!bare, |d| d.flex_1())
                .cursor_pointer()
                .child(sel)
                .child(hovered("seg", move |p| {
                    let fg = if on { strong } else { mix(muted, strong, p) };
                    div()
                        .relative()
                        .size_full()
                        .px(px(pad))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .text_color(fg)
                        .children(ic.map(|ic| icon(ic, 18.).text_color(fg)))
                        .child(text)
                }))
                .when_some(f, |d, f| d.on_click(move |_, window, cx| f(&i, window, cx)))
        });
        let keys = on_pick.clone();
        let el = div()
            .id(self.id)
            .relative()
            .flex()
            .flex_none()
            .gap(px(2.))
            .when(!bare, |d| d.p(px(3.)).border_1().border_color(t.line_2).rounded(px(radius::CONTROL)))
            .font_family(t.font_sans.clone())
            .text_size(px(ts::SMALL.0))
            .line_height(px(ts::SMALL.1))
            .whitespace_nowrap()
            .children(segments)
            .when_some(focus.as_ref(), |d, f| d.track_focus(f).child(focus_mark(f, radius::CONTROL)))
            .when_some(keys, |d, f| {
                d.on_key_down(move |ev, window, cx| {
                    let to = match ev.keystroke.key.as_str() {
                        "left" => chosen.checked_sub(1),
                        "right" => Some(chosen + 1).filter(|i| *i < n),
                        _ => return,
                    };
                    cx.stop_propagation();
                    if let Some(i) = to {
                        f(&i, window, cx);
                    }
                })
            });
        refined(el, &self.style)
    }
}

/// Tabs in a popup's header: 48 high, 13 px, 20 px apart, the chosen one strong with a 1 px
/// white line over the header's hairline (use [`head_lined`]).
pub fn tabs(id: impl Into<ElementId>, chosen: usize) -> Tabs {
    Tabs { id: id.into(), chosen, items: Vec::new(), on_pick: None, style: StyleRefinement::default() }
}

#[derive(IntoElement)]
pub struct Tabs {
    id: ElementId,
    chosen: usize,
    items: Vec<SharedString>,
    on_pick: Option<Set<usize>>,
    style: StyleRefinement,
}

impl Tabs {
    pub fn items<S: Into<SharedString>>(mut self, items: impl IntoIterator<Item = S>) -> Self {
        self.items.extend(items.into_iter().map(Into::into));
        self
    }

    pub fn on_pick(mut self, f: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(f));
        self
    }
}

styled!(Tabs);

impl RenderOnce for Tabs {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = theme(cx).clone();
        let (chosen, on_pick) = (self.chosen, self.on_pick);
        let el = div()
            .id(self.id)
            .flex()
            .flex_none()
            .gap(px(20.))
            .h(px(control::TABS_H))
            .font_family(t.font_sans.clone())
            .text_size(px(ts::SMALL.0))
            .line_height(px(ts::SMALL.1))
            .children(self.items.into_iter().enumerate().map(|(i, text)| {
                let (on, f) = (i == chosen, on_pick.clone());
                let (subtle, fg, strong) = (t.subtle, t.fg, t.strong);
                div()
                    .id(i)
                    .relative()
                    .h_full()
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .child(hovered("tab", move |p| {
                        div().h_full().flex().items_center().text_color(if on { strong } else { mix(subtle, fg, p) }).child(text)
                    }))
                    .child(light::tab_line(on, cx))
                    .when_some(f, |d, f| d.on_click(move |_, window, cx| f(&i, window, cx)))
            }));
        refined(el, &self.style)
    }
}

// ── slider ────────────────────────────────────────────────────────────────────

/// A value one can drag: a light line that ends in a 12 px node, 32 px high to the pointer.
/// `on_change` gets the new value (0..=1) on every move. With the focus: Left / Right by
/// `step` (.05), Home / End; the focus is a 5 px halo around the node and the kit's outline.
pub fn slider(id: impl Into<ElementId>, value: f32) -> Slider {
    Slider {
        id: id.into(),
        value: value.clamp(0., 1.),
        step: 0.05,
        disabled: false,
        focusable: true,
        on_change: None,
        on_release: None,
        style: StyleRefinement::default(),
    }
}

#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f32,
    step: f32,
    disabled: bool,
    focusable: bool,
    on_change: Option<Set<f32>>,
    on_release: Option<Set<f32>>,
    style: StyleRefinement,
}

impl Slider {
    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    /// The line without its node and without a pointer (a player that cannot seek).
    pub fn disabled(mut self, yes: bool) -> Self {
        self.disabled = yes;
        self
    }

    pub fn focusable(mut self, yes: bool) -> Self {
        self.focusable = yes;
        self
    }

    pub fn on_change(mut self, f: impl Fn(&f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// The drag is over (seek only then): the last value.
    pub fn on_release(mut self, f: impl Fn(&f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_release = Some(Rc::new(f));
        self
    }
}

styled!(Slider);

#[derive(Default)]
struct Drag {
    bounds: Bounds<Pixels>,
    /// The value under the pointer while it is held.
    at: Option<f32>,
}

/// Slider value after a key, `None` for a key it does not take.
fn slider_key(key: &str, value: f32, step: f32) -> Option<f32> {
    let v = match key {
        "left" => value - step,
        "right" => value + step,
        "home" => 0.,
        "end" => 1.,
        _ => return None,
    };
    Some(v.clamp(0., 1.))
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = (self.focusable && !self.disabled).then(|| handle_of(&self.id, window, cx));
        let drag = window.use_keyed_state(ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "drag".into()), cx, |_, _| Drag::default());
        let halo = focus.as_ref().is_some_and(|f| f.is_focused(window) && window.last_input_was_keyboard());
        let t = theme(cx).clone();
        let dragging = drag.read(cx).at.is_some();
        // While dragging the node is under the pointer, whatever the service says meanwhile.
        let shown = drag.read(cx).at.unwrap_or(self.value);
        let (value, step, enabled) = (self.value, self.step, !self.disabled);
        let line = light_line(shown).from(0.12).when_enabled(enabled).immediate_if(dragging);
        let (halo_color, ring, node) = (alpha(t.light(), 0.2), t.strong, lm::SLIDER_NODE);
        let el = div()
            .id(self.id)
            .relative()
            .h(px(32.))
            .min_w(px(0.))
            .flex_1()
            .flex()
            .items_center()
            .when(halo, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(relative(shown))
                        .top(relative(0.5))
                        .mt(px(-(node / 2. + 5.)))
                        .ml(px(-(node / 2. + 5.)))
                        .size(px(node + 10.))
                        .rounded_full()
                        .bg(halo_color),
                )
                // The outline of every control: 2 px, 2 px off the node.
                .child(
                    div()
                        .absolute()
                        .left(relative(shown))
                        .top(relative(0.5))
                        .mt(px(-(node / 2. + 4.)))
                        .ml(px(-(node / 2. + 4.)))
                        .size(px(node + 8.))
                        .rounded_full()
                        .border_2()
                        .border_color(ring),
                )
            })
            .child(line)
            .child({
                let drag = drag.clone();
                canvas(
                    move |b, _, cx| {
                        if drag.read(cx).bounds != b {
                            // Not a notify: nothing on screen depends on it.
                            drag.update(cx, |d, _| d.bounds = b);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full()
            });
        let el = el.when_some(focus.as_ref(), |d, f| d.track_focus(f));
        let el = match (enabled, self.on_change) {
            (true, Some(f)) => {
                let (d_down, d_up) = (drag.clone(), drag.clone());
                let (f_down, f_key, f_move, f_up) = (f.clone(), f.clone(), f, self.on_release.clone());
                let release = self.on_release;
                // At 0 and 1 half of the node stands beyond the line: it can be grabbed there too.
                let grab = div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(-node / 2.))
                    .right(px(-node / 2.))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                        let v = d_down.update(cx, |d, cx| {
                            let v = light::share_at(d.bounds, ev.position);
                            d.at = Some(v);
                            cx.notify();
                            v
                        });
                        f_down(&v, window, cx);
                    });
                el.child(grab)
                    .child(
                        // Window-wide while the button is held: the pointer may leave the line.
                        canvas(
                            |_, _, _| {},
                            move |_, _, window, cx| {
                                if d_up.read(cx).at.is_none() {
                                    return;
                                }
                                let (d_move, d_end) = (d_up.clone(), d_up.clone());
                                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                                    if !phase.bubble() || d_move.read(cx).at.is_none() {
                                        return;
                                    }
                                    let v = d_move.update(cx, |d, cx| {
                                        let v = light::share_at(d.bounds, ev.position);
                                        // The release may have happened outside the surface.
                                        d.at = (ev.pressed_button == Some(MouseButton::Left)).then_some(v);
                                        cx.notify();
                                        d.at
                                    });
                                    if let Some(v) = v {
                                        f_move(&v, window, cx);
                                    }
                                });
                                window.on_mouse_event(move |ev: &gpui::MouseUpEvent, phase, window, cx| {
                                    if !phase.bubble() || ev.button != MouseButton::Left {
                                        return;
                                    }
                                    let last = d_end.update(cx, |d, cx| {
                                        cx.notify();
                                        d.at.take()
                                    });
                                    if let (Some(v), Some(f)) = (last, &f_up) {
                                        f(&v, window, cx);
                                    }
                                });
                            },
                        )
                        .absolute()
                        .size_0(),
                    )
                    .on_key_down(move |ev, window, cx| {
                        if let Some(v) = slider_key(&ev.keystroke.key, value, step) {
                            cx.stop_propagation();
                            f_key(&v, window, cx);
                            if let Some(f) = &release {
                                f(&v, window, cx);
                            }
                        }
                    })
            }
            _ => el,
        };
        refined(el, &self.style)
    }
}

impl light::LightLine {
    fn when_enabled(self, yes: bool) -> Self {
        if yes { self.node(lm::SLIDER_NODE) } else { self }
    }

    fn immediate_if(self, yes: bool) -> Self {
        if yes { self.immediate() } else { self }
    }
}

/// The row of a slider in quick settings: glyph (20 px, `fg_muted`), the slider, its number (28
/// px, right aligned); 44 high, 14 px apart.
pub fn slider_row(ic: Icon, slider: Slider, value: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(14.))
        .h(px(control::SLIDER_H))
        .child(icon(ic, 20.).flex_none().text_color(t.fg_muted))
        .child(slider)
        .child(num(value, cx).w(px(28.)).text_color(t.strong).flex().justify_end())
}

// ── field ─────────────────────────────────────────────────────────────────────

/// The frame of a text field: 40 high, radius 10, `bg` fill, the border goes from `line_2` to
/// `line_3` with the focus. Put a [`crate::TextInput`] inside: `.child(div().flex_1().child(input))`.
/// What is wrong is said in words under it ([`small`]), not by a colour.
pub fn field(focused: bool, cx: &App) -> Div {
    let t = theme(cx);
    div()
        .relative()
        .w_full()
        .h(px(control::FIELD_H))
        .px(px(12.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .bg(t.bg)
        .border_1()
        .border_color(if focused { t.line_3 } else { t.line_2 })
        .rounded(px(radius::CONTROL))
        .font_family(t.font_sans.clone())
        .text_size(px(ts::BODY.0))
        .line_height(px(ts::BODY.1))
        .text_color(t.strong)
}

/// The small mono field (a time of day): 34 high, mono 12.
pub fn field_small(focused: bool, cx: &App) -> Div {
    let t = theme(cx);
    field(focused, cx).h(px(control::FIELD_SM_H)).px(px(10.)).font_family(t.font_mono.clone()).text_size(px(ts::NUM.0)).line_height(px(ts::NUM.1))
}

// ── rows ──────────────────────────────────────────────────────────────────────

/// A row of a list one picks from (`.s-item`): 40 high, radius 8, the chosen one and the one under
/// the pointer on `line`. Glyph 20 px `fg_muted` (strong when chosen), text 14. Children go
/// after the title. It has no tab stop (lists have a selection of their own) unless
/// `.focusable(true)`.
pub fn item(id: impl Into<ElementId>, on: bool) -> Item {
    Item {
        id: id.into(),
        on,
        icon: None,
        lead: None,
        title: None,
        trailing: None,
        disabled: false,
        focusable: false,
        icon_size: 20.,
        children: Vec::new(),
        on_click: None,
        on_hover: None,
        style: StyleRefinement::default(),
    }
}

#[derive(IntoElement)]
pub struct Item {
    id: ElementId,
    on: bool,
    icon: Option<Icon>,
    lead: Option<AnyElement>,
    title: Option<SharedString>,
    trailing: Option<SharedString>,
    disabled: bool,
    focusable: bool,
    icon_size: f32,
    children: Vec<AnyElement>,
    on_click: Option<Click>,
    on_hover: Option<Set<bool>>,
    style: StyleRefinement,
}

impl Item {
    /// The glyph's size; 20 unless set.
    pub fn icon_size(mut self, px: f32) -> Self {
        self.icon_size = px;
        self
    }

    pub fn icon(mut self, ic: Icon) -> Self {
        self.icon = Some(ic);
        self
    }

    /// Something else in the glyph's place (an app icon, a number).
    pub fn lead(mut self, el: impl IntoElement) -> Self {
        self.lead = Some(el.into_any_element());
        self
    }

    /// One line, cut with "…".
    pub fn title(mut self, text: impl Into<SharedString>) -> Self {
        self.title = Some(text.into());
        self
    }

    /// Right end, 13 px `subtle`: an age, a key. For a keycap use `.child(..)`.
    pub fn trailing(mut self, text: impl Into<SharedString>) -> Self {
        self.trailing = Some(text.into());
        self
    }

    pub fn disabled(mut self, yes: bool) -> Self {
        self.disabled = yes;
        self
    }

    pub fn focusable(mut self, yes: bool) -> Self {
        self.focusable = yes;
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }

    /// The pointer came or went (a list whose selection follows it).
    pub fn on_hover(mut self, f: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Rc::new(f));
        self
    }
}

styled!(Item);

impl ParentElement for Item {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

impl RenderOnce for Item {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = (self.focusable && !self.disabled).then(|| handle_of(&self.id, window, cx));
        let t = theme(cx).clone();
        let plate = t.line;
        let (fg, glyph) = if self.on { (t.strong, t.strong) } else { (t.fg, t.fg_muted) };
        let strong = t.strong;
        let el = div()
            .id(self.id)
            .relative()
            .w_full()
            .min_h(px(control::ITEM_H))
            .px(px(12.))
            .py(px(6.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .rounded(px(radius::ROW))
            .font_family(t.font_sans.clone())
            .text_size(px(ts::BODY.0))
            .line_height(px(ts::BODY.1))
            .text_color(fg)
            .child(
                follow("on", if self.on { 1. } else { 0. }, FADE, move |p| {
                    div().absolute().top_0().left_0().size_full().rounded(px(radius::ROW)).bg(alpha(plate, p))
                })
                .fade(),
            )
            .when(!self.disabled && !self.on, |d| d.child(hover_wash(plate, None, px(radius::ROW))).hover(move |s| s.text_color(strong)))
            .children(self.lead)
            .children(self.icon.map(|ic| icon(ic, self.icon_size).flex_none().text_color(glyph)))
            .children(self.title.map(|s| clip(div()).flex_1().child(s)))
            .children(self.children)
            .children(self.trailing.map(|s| meta(s, cx).flex_none()))
            .when(self.disabled, |d| d.opacity(0.4))
            .when(!self.disabled, |d| d.cursor_pointer())
            .when_some(focus.as_ref(), |d, f| d.track_focus(f).child(focus_mark(f, radius::ROW)))
            .when_some(self.on_hover, |d, f| d.on_hover(move |on, window, cx| f(on, window, cx)))
            .when_some(self.on_click.filter(|_| !self.disabled), |d, f| d.on_click(move |ev, window, cx| f(ev, window, cx)));
        refined(el, &self.style)
    }
}

/// A row of quick settings (`.s-set`): glyph 20, name 14 medium and a sentence 13 under it, a
/// chevron after the name when the row opens a page, a control at the right end; 58 high, 20 px
/// in from the sides, a hairline above.
pub fn setting(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Setting {
    Setting {
        id: id.into(),
        name: name.into(),
        icon: None,
        sub: None,
        line: true,
        focusable: true,
        control: None,
        on_open: None,
        style: StyleRefinement::default(),
    }
}

#[derive(IntoElement)]
pub struct Setting {
    id: ElementId,
    name: SharedString,
    icon: Option<Icon>,
    sub: Option<SharedString>,
    line: bool,
    focusable: bool,
    control: Option<AnyElement>,
    on_open: Option<Click>,
    style: StyleRefinement,
}

impl Setting {
    pub fn icon(mut self, ic: Icon) -> Self {
        self.icon = Some(ic);
        self
    }

    /// The sentence under the name.
    // Named after what it is in the design; nobody subtracts settings.
    #[allow(clippy::should_implement_trait)]
    pub fn sub(mut self, text: impl Into<SharedString>) -> Self {
        self.sub = Some(text.into());
        self
    }

    /// `false`: no hairline above (the first row).
    pub fn line(mut self, yes: bool) -> Self {
        self.line = yes;
        self
    }

    pub fn focusable(mut self, yes: bool) -> Self {
        self.focusable = yes;
        self
    }

    /// The right end: a [`toggle`], a number, a button. It is not part of what opens.
    pub fn control(mut self, el: impl IntoElement) -> Self {
        self.control = Some(el.into_any_element());
        self
    }

    /// The row opens a page: the chevron appears, the glyph lights up under the pointer.
    pub fn on_open(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(f));
        self
    }
}

styled!(Setting);

impl RenderOnce for Setting {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let opens = self.on_open.is_some();
        let focus = (self.focusable && opens).then(|| handle_of(&self.id, window, cx));
        let t = theme(cx).clone();
        let (name, sub, ic) = (self.name, self.sub, self.icon);
        let (muted, strong, subtle, chev) = (t.fg_muted, t.strong, t.subtle, t.line_3);
        let content = hovered("open", move |p| {
            let p = if opens { p } else { 0. };
            div()
                .min_h(px(control::SETTING_H - 1.))
                .flex()
                .items_center()
                .gap(px(14.))
                .children(ic.map(|ic| icon(ic, 20.).flex_none().text_color(mix(muted, strong, p))))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .text_size(px(ts::BODY.0))
                                .line_height(px(ts::BODY.1))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(strong)
                                .child(clip(div()).child(name))
                                .when(opens, |d| {
                                    d.child(
                                        div()
                                            .flex_none()
                                            .relative()
                                            .ml(px(4.))
                                            .left(px(2. * p))
                                            .child(icon(Icon::ChevronRight, 16.).text_color(mix(chev, strong, p))),
                                    )
                                }),
                        )
                        .children(sub.map(|s| {
                            clip(div()).text_size(px(ts::SMALL.0)).line_height(px(ts::SMALL.1)).text_color(subtle).child(s)
                        })),
                )
        });
        let el = div()
            .relative()
            .mx(px(pm::PAD))
            .min_h(px(control::SETTING_H))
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
                    .when_some(focus.as_ref(), |d, f| d.track_focus(f).child(focus_mark(f, radius::ROW)))
                    .when_some(self.on_open, |d, f| d.cursor_pointer().on_click(move |ev, window, cx| f(ev, window, cx))),
            )
            .children(self.control);
        refined(el, &self.style)
    }
}

/// Facts (`.s-facts`): names 96 px wide in 13 `subtle`, values in mono 13, 28 px a row. A value
/// is one line cut with "…"; build your own with [`fact`] when it must wrap or be clicked.
pub fn facts<K: Into<SharedString>, V: Into<SharedString>>(rows: impl IntoIterator<Item = (K, V)>, cx: &App) -> Div {
    let rows: Vec<_> = rows.into_iter().map(|(k, v)| fact(k, clip(mono(v, cx).line_height(px(control::FACT_H))).flex_1(), cx)).collect();
    div().flex().flex_col().children(rows)
}

/// One row of [`facts`] with any element as its value.
pub fn fact(name: impl Into<SharedString>, value: impl IntoElement, cx: &App) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(12.))
        .min_h(px(control::FACT_H))
        .child(meta(name, cx).w(px(96.)).flex_none().line_height(px(control::FACT_H)))
        .child(value)
}

/// A load with its name and number (`.s-use`): 96 px name, the light line, 48 px number; 32 high.
pub fn usage(name: impl Into<SharedString>, share: f32, value: impl Into<SharedString>, cx: &App) -> Div {
    let name: SharedString = name.into();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .min_h(px(32.))
        .child(clip(small(name.clone(), cx)).w(px(96.)).flex_none())
        .child(div().flex_1().min_w(px(0.)).child(light_line(share).key(name)))
        .child(num(value, cx).w(px(48.)).flex().justify_end())
}

// ── menu, tip ─────────────────────────────────────────────────────────────────

/// A context menu: the popup box, 240 wide, 6 px inside its border. Rows are [`item`]s with an icon, a
/// title and a trailing hint; [`rule`] with `.mx(px(12.)).my(px(6.))` between groups.
#[track_caller]
pub fn menu(cx: &App) -> Lit<Div> {
    popup(cx).w(px(240.)).p(px(6.))
}

/// The tooltip (`.s-tip`): 32 high, `surface`, `line_2`, radius 8, 13 strong, a keycap after it.
pub fn tip(text: impl Into<SharedString>, key: Option<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    div()
        .h(px(32.))
        .pl(px(12.))
        .pr(px(if key.is_some() { 10. } else { 12. }))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .bg(t.surface)
        .border_1()
        .border_color(t.line_2)
        .rounded(px(radius::ROW))
        .font_family(t.font_sans.clone())
        .text_size(px(ts::SMALL.0))
        .line_height(px(ts::SMALL.1))
        .whitespace_nowrap()
        .text_color(t.strong)
        // In a box too narrow for both the text gives way ("…"), never the keycap.
        .child(clip(div()).child(text.into()))
        .children(key.map(|k| keycap(k, KeyTone::Subtle, cx)))
}

struct TipView {
    text: SharedString,
    key: Option<SharedString>,
}

impl Render for TipView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        tip(self.text.clone(), self.key.clone(), cx)
    }
}

/// `.kit_tip("Files", Some("Super+E"))` on an element with an id (GPUI's tooltip, inside the
/// surface; for the bar, which is too low for one, use a passive panel with [`tip`]).
pub trait TipExt: StatefulInteractiveElement + Sized {
    fn kit_tip(self, text: impl Into<SharedString>, key: Option<&str>) -> Self {
        let (text, key): (SharedString, _) = (text.into(), key.map(|k| SharedString::from(k.to_string())));
        self.tooltip(move |_, cx| -> AnyView {
            let (text, key) = (text.clone(), key.clone());
            cx.new(|_| TipView { text, key }).into()
        })
    }
}

impl<T: StatefulInteractiveElement + Sized> TipExt for T {}

// ── toasts ────────────────────────────────────────────────────────────────────

/// A toast card (`.s-toast`): 380 wide, who and when, a title, a text, buttons, and the line of
/// the time it stays along the bottom. Never lit. `.now(true)` is the white card. Used by the
/// notification toasts and by the capture's "saved" card (its preview goes in `.above(..)`).
pub fn toast(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Toast {
    Toast {
        id: id.into(),
        title: title.into(),
        icon: None,
        from: None,
        time: None,
        text: None,
        above: None,
        below: None,
        actions: Vec::new(),
        left: None,
        now: false,
        on_close: None,
        on_click: None,
        on_hover: None,
        style: StyleRefinement::default(),
    }
}

#[derive(IntoElement)]
pub struct Toast {
    id: ElementId,
    title: SharedString,
    icon: Option<AnyElement>,
    from: Option<SharedString>,
    time: Option<SharedString>,
    text: Option<SharedString>,
    above: Option<AnyElement>,
    below: Option<AnyElement>,
    actions: Vec<Button>,
    left: Option<f32>,
    now: bool,
    on_close: Option<Click>,
    on_click: Option<Click>,
    on_hover: Option<Set<bool>>,
    style: StyleRefinement,
}

impl Toast {
    /// The sender: a glyph or an app icon of 18 px, and its name.
    pub fn from(mut self, icon: impl IntoElement, name: impl Into<SharedString>) -> Self {
        self.icon = Some(icon.into_any_element());
        self.from = Some(name.into());
        self
    }

    pub fn time(mut self, time: impl Into<SharedString>) -> Self {
        self.time = Some(time.into());
        self
    }

    pub fn text(mut self, text: impl Into<SharedString>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Between the sender and the title (a picture).
    pub fn above(mut self, el: impl IntoElement) -> Self {
        self.above = Some(el.into_any_element());
        self
    }

    /// Between the text and the buttons (a progress line, a field).
    pub fn below(mut self, el: impl IntoElement) -> Self {
        self.below = Some(el.into_any_element());
        self
    }

    /// A button; it is made small, and dark-on-white on the white card.
    pub fn action(mut self, button: Button) -> Self {
        self.actions.push(button);
        self
    }

    /// The share of its time that is left (1 → 0): the line at the bottom.
    pub fn left(mut self, share: f32) -> Self {
        self.left = Some(share.clamp(0., 1.));
        self
    }

    /// The white "needs you now" card.
    pub fn now(mut self, yes: bool) -> Self {
        self.now = yes;
        self
    }

    /// A × that shows under the pointer in place of the time.
    pub fn on_close(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(f));
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }

    pub fn on_hover(mut self, f: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Rc::new(f));
        self
    }
}

styled!(Toast);

const TOAST_GROUP: &str = "kit-toast";

/// The time line at the bottom edge of a toast, 16 px in from the sides.
fn stay(left: f32, on_white: bool) -> Div {
    let line = light_line(left).track(false).height(1.5).immediate();
    let line = if on_white { line.on_white().track(false) } else { line };
    div().absolute().left(px(15.)).right(px(15.)).bottom_0().child(line)
}

impl RenderOnce for Toast {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = theme(cx).clone();
        let now = self.now;
        let (bg, border, strong, muted) =
            if now { (t.accent, t.accent, t.on_accent, t.now_muted) } else { (t.surface, t.line_2, t.strong, t.fg_muted) };
        let closes = self.on_close.is_some();
        let from = (self.from.is_some() || self.time.is_some() || closes).then(|| {
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(9.))
                .min_h(px(18.))
                .text_size(px(ts::SMALL.0))
                .line_height(px(ts::SMALL.1))
                .text_color(muted)
                .children(self.icon)
                .child(clip(div()).flex_1().children(self.from))
                .children(self.time.map(|s| {
                    num(s, cx).text_color(muted).when(closes, |d| d.group_hover(TOAST_GROUP, |s| s.opacity(0.)))
                }))
                .children(self.on_close.map(|f| {
                    let x = close_button("close").focusable(false).on_click(move |ev, window, cx| {
                        cx.stop_propagation();
                        f(ev, window, cx)
                    });
                    let x = if now { x.on_white() } else { x };
                    div().absolute().right(px(-6.)).top(px(-5.)).opacity(0.).group_hover(TOAST_GROUP, |s| s.opacity(1.)).child(x)
                }))
        });
        let has_from = from.is_some() || self.above.is_some();
        let actions: Vec<_> = self.actions.into_iter().map(|b| if now { b.small().on_white() } else { b.small() }).collect();
        let el = div()
            .id(self.id)
            .group(TOAST_GROUP)
            .relative()
            .w(px(pm::TOAST_W))
            .flex_none()
            .flex()
            .flex_col()
            .pt(px(14.))
            .px(px(16.))
            .pb(px(16.))
            .bg(bg)
            .border_1()
            .border_color(border)
            .rounded(px(radius::POPUP))
            .font_family(t.font_sans.clone())
            .text_size(px(ts::BODY.0))
            .line_height(px(ts::BODY.1))
            .occlude()
            .children(from)
            .children(self.above)
            .child(lead(self.title, cx).text_color(strong).when(has_from, |d| d.mt(px(8.))))
            .children(self.text.map(|s| div().text_color(muted).child(s)))
            .children(self.below)
            .when(!actions.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(8.)).mt(px(12.)).children(actions)))
            .children(self.left.map(|l| stay(l, now)))
            .when_some(self.on_hover, |d, f| d.on_hover(move |on, window, cx| f(on, window, cx)))
            .when_some(self.on_click, |d, f| d.cursor_pointer().on_click(move |ev, window, cx| f(ev, window, cx)));
        refined(el, &self.style)
    }
}

/// The one-line toast (network, devices): 340×48, a 20 px glyph, what happened, one short value.
pub fn toast_line(
    id: impl Into<ElementId>,
    icon: impl IntoElement,
    text: impl Into<SharedString>,
    value: impl Into<SharedString>,
    left: Option<f32>,
    cx: &App,
) -> Stateful<Div> {
    let t = theme(cx);
    div()
        .id(id)
        .relative()
        .w(px(pm::TOAST_LINE_W))
        .h(px(pm::TOAST_LINE_H))
        .px(px(15.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .bg(t.surface)
        .border_1()
        .border_color(t.line_2)
        .rounded(px(radius::POPUP))
        .occlude()
        .child(div().flex_none().text_color(t.fg_muted).child(icon))
        .child(clip(body(text, cx).font_weight(FontWeight::MEDIUM).text_color(t.strong)).flex_1())
        .child(meta(value, cx).flex_none().whitespace_nowrap())
        .children(left.map(|l| stay(l, false)))
}

/// "15 more" over the toasts: 40 high; add a [`link`] "Show all".
pub fn toast_tail(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme(cx);
    div()
        .w(px(pm::TOAST_W))
        .h(px(40.))
        .px(px(15.))
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .bg(t.surface)
        .border_1()
        .border_color(t.line_2)
        .rounded(px(radius::POPUP))
        .occlude()
        .child(small(text, cx))
}

/// The OSD box (300×56, radius 14, 14 px apart): glyph 20, [`light_line`] with a 10 px node, the
/// number in mono 13.
pub fn osd(cx: &App) -> Div {
    let t = theme(cx);
    div()
        .w(px(pm::OSD_W))
        .h(px(pm::OSD_H))
        .px(px(19.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(14.))
        .bg(t.surface)
        .border_1()
        .border_color(t.line_2)
        .rounded(px(radius::POPUP))
        .font_family(t.font_sans.clone())
        .text_size(px(ts::BODY.0))
        .line_height(px(ts::BODY.1))
        .text_color(t.strong)
}

// ── hold ──────────────────────────────────────────────────────────────────────

/// The line that fills along the bottom of a destructive row while it is held: `p` 0..=1 (the
/// panel owns the clock, `motion::lumen::HOLD`). Child of the row.
pub fn hold_line(p: f32) -> Div {
    div().absolute().left_0().right_0().bottom_0().child(light_line(p).track(false).from(0.15).immediate())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_hits_become_runs() {
        assert_eq!(match_runs("nixos", &[0, 1, 3]), vec![0..2, 3..4]);
        assert_eq!(match_runs("héllo", &[1, 3]), vec![1..4], "é is two bytes");
        assert_eq!(match_runs("abc", &[2, 2, 9]), vec![2..3], "repeats and strays are dropped");
        assert!(match_runs("abc", &[]).is_empty());
    }

    #[test]
    fn the_focus_outline_shows_on_the_dark_and_on_the_white_card() {
        for name in ashd_tokens::ThemeName::ALL {
            let (t, c) = (Theme::get(name), &ashd_tokens::tokens(name).colors);
            let r = &ashd_tokens::tokens(name).roles;
            assert_eq!((focus_color(false, &t), focus_color(true, &t)), (t.strong, t.on_accent));
            // WCAG 1.4.11: 3:1 for what shows the focus
            assert!(r.strong.contrast(c.surface) >= 3., "{name}: on a popup");
            assert!(c.on_accent.contrast(c.accent) >= 3., "{name}: on the card");
        }
    }

    #[test]
    fn slider_keys() {
        assert_eq!(slider_key("left", 0.5, 0.05), Some(0.45));
        assert_eq!(slider_key("right", 0.98, 0.05), Some(1.0));
        assert_eq!((slider_key("home", 0.5, 0.1), slider_key("end", 0.5, 0.1)), (Some(0.), Some(1.)));
        assert_eq!(slider_key("up", 0.5, 0.1), None, "up and down move the focus");
    }
}
