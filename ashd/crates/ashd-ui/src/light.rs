//! Light, the one thing the Lumen design allows to shine (kit/mock/RULES.md "Light"):
//!
//! - [`lit`] / [`lit_frame`]: the rainbow ring and its glow, "you are here". One at a time.
//! - [`lit_edge`]: the white top edge, "a dialog inside a window" or the chosen card.
//! - [`tick`], [`tab_line`], [`open_line`]: the white mark on a hairline, "the choice inside".
//! - [`light_line`]: a value, from dim to white. [`shares`]: a whole cut into its parts.
//! - [`spectrum_bar`]: a small solid piece of the spectrum (the dock's focus pip).
//!
//! In a theme without a spectrum (Ash) the ring is a plain 1 px accent frame with no glow and
//! everything white is the accent ([`Theme::light`]).
//!
//! How it is painted. This GPUI has two-stop gradients, one colour per border and per shadow.
//! The ring is one path (outer contour minus inner contour) painted several times, each time
//! through a content mask that lets one stretch of it through, with the gradient of that
//! stretch. The glow is one blurred shadow painted once per small cell in the cell's colour,
//! only outside the box. Cells and masks sit on whole device pixels, so no seam shows. Both
//! cost nothing while nothing redraws; the light-up runs once.

use std::time::Instant;

use gpui::{
    AnyElement, App, Bounds, BoxShadow, ContentMask, Corners, Div, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, InteractiveElement, Interactivity, IntoElement, LayoutId, ParentElement, Path, PathBuilder, Pixels,
    Point, StatefulInteractiveElement, Style, StyleRefinement, Styled, Window, div, fill, linear_color_stop,
    linear_gradient, point, prelude::*, px, relative,
};
#[cfg(test)]
use gpui::size;
use ashd_tokens::{SPECTRUM_ANGLE, SPECTRUM_STOPS};

use crate::{
    anim::{self, motion},
    fx::{follow, mix},
    metrics::{light as m, radius},
    presence::Timing,
    theme::{Theme, theme},
    ui::alpha,
};

// ── the spectrum over a box ───────────────────────────────────────────────────

/// `linear-gradient(100deg, …)` laid over a box, evaluated the way CSS does.
#[derive(Clone, Copy, Debug)]
struct Spread {
    dir: (f32, f32),
    center: (f32, f32),
    len: f32,
}

impl Spread {
    fn over(b: Bounds<Pixels>) -> Self {
        let a = SPECTRUM_ANGLE.to_radians();
        let dir = (a.sin(), -a.cos());
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        Self {
            dir,
            center: (f32::from(b.origin.x) + w / 2., f32::from(b.origin.y) + h / 2.),
            len: (w * dir.0.abs() + h * dir.1.abs()).max(1.),
        }
    }

    /// Position on the gradient, 0..=1 inside the box.
    fn at(&self, x: f32, y: f32) -> f32 {
        ((x - self.center.0) * self.dir.0 + (y - self.center.1) * self.dir.1) / self.len + 0.5
    }

    /// The x where the gradient reaches `t` on the row `y`.
    fn x_of(&self, t: f32, y: f32) -> f32 {
        self.center.0 + ((t - 0.5) * self.len - (y - self.center.1) * self.dir.1) / self.dir.0
    }

    /// The y where it reaches `t` on the column `x`.
    fn y_of(&self, t: f32, x: f32) -> f32 {
        self.center.1 + ((t - 0.5) * self.len - (x - self.center.0) * self.dir.0) / self.dir.1
    }
}

/// Opacity of the ring at height `y` of the box: 80 % at the top, 28 % at the bottom.
fn ring_alpha(y: f32, top: f32, bottom: f32) -> f32 {
    let f = if bottom > top { ((y - top) / (bottom - top)).clamp(0., 1.) } else { 0. };
    m::RING_TOP + (m::RING_BOTTOM - m::RING_TOP) * f
}

/// `a..b` cut at the points of `cuts` that lie inside.
fn cut(a: f32, b: f32, cuts: impl IntoIterator<Item = f32>) -> Vec<f32> {
    let mut v: Vec<f32> = cuts.into_iter().filter(|c| *c > a + 0.5 && *c < b - 0.5).collect();
    v.push(a);
    v.push(b);
    v.sort_by(f32::total_cmp);
    v.dedup_by(|x, y| (*x - *y).abs() < 0.5);
    v
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> Bounds<Pixels> {
    Bounds::from_corners(point(px(l), px(t)), point(px(r), px(b)))
}

fn masked(window: &mut Window, bounds: Bounds<Pixels>, f: impl FnOnce(&mut Window)) {
    window.with_content_mask(Some(ContentMask { bounds }), f);
}

/// A closed rounded rectangle as a contour of `p`.
fn contour(p: &mut PathBuilder, b: Bounds<Pixels>, r: f32) {
    let (l, t, right, bottom) = (b.left(), b.top(), b.right(), b.bottom());
    let r = px(r.max(0.).min(f32::from(b.size.width.min(b.size.height)) / 2.));
    if r <= px(0.) {
        p.move_to(point(l, t));
        for c in [point(right, t), point(right, bottom), point(l, bottom)] {
            p.line_to(c);
        }
        p.close();
        return;
    }
    // Quarter circles as cubics (k = the usual 0.5523).
    let c = r * (1. - 0.552_284_8);
    p.move_to(point(l + r, t));
    p.line_to(point(right - r, t));
    p.cubic_bezier_to(point(right, t + r), point(right - c, t), point(right, t + c));
    p.line_to(point(right, bottom - r));
    p.cubic_bezier_to(point(right - r, bottom), point(right, bottom - c), point(right - c, bottom));
    p.line_to(point(l + r, bottom));
    p.cubic_bezier_to(point(l, bottom - r), point(l + c, bottom), point(l, bottom - c));
    p.line_to(point(l, t + r));
    p.cubic_bezier_to(point(l + r, t), point(l, t + c), point(l + c, t));
    p.close();
}

fn ring_path(outer: Bounds<Pixels>, radius: f32, width: f32) -> Option<Path> {
    let mut p = PathBuilder::fill();
    contour(&mut p, outer, radius);
    contour(&mut p, outer.dilate(px(-width)), (radius - width).max(0.));
    p.build().ok()
}

/// The lit ring around the border box `b` with corner radius `radius`, drawn up to the share
/// `reveal` of its width.
pub(crate) fn paint_ring(b: Bounds<Pixels>, radius: f32, reveal: f32, t: &Theme, window: &mut Window) {
    if reveal <= 0. || b.size.width <= px(0.) || b.size.height <= px(0.) {
        return;
    }
    let shown = rect(
        f32::from(b.left()) - 4.,
        f32::from(b.top()) - 4.,
        f32::from(b.left()) - 4. + (f32::from(b.size.width) + 8.) * reveal.min(1.),
        f32::from(b.bottom()) + 4.,
    );
    if t.prism.is_none() {
        let quad = fill(b, gpui::transparent_black()).corner_radii(Corners::all(px(radius))).border_widths(px(1.)).border_color(t.accent);
        masked(window, shown, |w| w.paint_quad(quad));
        return;
    }
    let outer = b.dilate(px(m::RING_OUT));
    let r = if radius > 0. { radius + m::RING_OUT } else { 0. };
    let Some(path) = ring_path(outer, r, m::RING_W) else { return };
    let spread = Spread::over(outer);
    let sf = window.scale_factor();
    let snap = |v: f32| (v * sf).round() / sf;
    let (l, top, right, bottom) =
        (f32::from(outer.left()), f32::from(outer.top()), f32::from(outer.right()), f32::from(outer.bottom()));
    // The box of the path in device pixels, which the gradient percentages refer to.
    let (w, h) = ((right - l).max(1.), (bottom - top).max(1.));
    let color = |x: f32, y: f32| alpha(t.spectrum_at(spread.at(x, y)), ring_alpha(y, top, bottom));
    // Depth of the top and bottom stretches: the corner, at least the ring itself.
    let deep = snap((r + 1.).max(m::RING_W + 1.).min(h / 2.));
    let (y1, y2) = (snap(top) + deep, snap(bottom) - deep);
    let pad = 2.;

    masked(window, shown, |window| {
        // Top and bottom: the colour runs along x, the opacity hardly changes over the corner.
        for (from, to, y) in [(top - pad, y1, top + deep / 3.), (y2, bottom + pad, bottom - deep / 3.)] {
            let xs = cut(l, right, SPECTRUM_STOPS.map(|s| snap(spread.x_of(s, y))));
            for (i, p) in xs.windows(2).enumerate() {
                let (a, z) = (p[0], p[1]);
                let first = if i == 0 { a - pad } else { a };
                let last = if i + 2 == xs.len() { z + pad } else { z };
                let bg = linear_gradient(
                    90.,
                    linear_color_stop(color(a, y), (a - l) / w),
                    linear_color_stop(color(z, y), (z - l) / w),
                );
                masked(window, rect(first, snap(from), last, to), |w| w.paint_path(path.clone(), bg));
            }
        }
        // The sides: colour and opacity both change with y.
        if y2 > y1 {
            for (from, to, x) in [(l - pad, l + w / 2., l), (l + w / 2., right + pad, right)] {
                let stops = SPECTRUM_STOPS.map(|s| snap(spread.y_of(s, x)));
                let steps = (1..4).map(|i| snap(y1 + (y2 - y1) * i as f32 / 4.));
                let ys = cut(y1, y2, stops.into_iter().chain(steps));
                for p in ys.windows(2) {
                    let (a, z) = (p[0], p[1]);
                    let bg = linear_gradient(
                        180.,
                        linear_color_stop(color(x, a), (a - top) / h),
                        linear_color_stop(color(x, z), (z - top) / h),
                    );
                    masked(window, rect(from, a, to, z), |w| w.paint_path(path.clone(), bg));
                }
            }
        }
    });
}

/// The cells the glow outside `b` is painted in: `(mask, where its colour is taken)`. Every edge
/// is on a whole device pixel.
fn glow_cells(b: Bounds<Pixels>, radius: f32, sf: f32, spread: &Spread) -> Vec<(Bounds<Pixels>, (f32, f32))> {
    let snap = |v: f32| (v * sf).round() / sf;
    let (l, t, r, bot) = (snap(b.left().into()), snap(b.top().into()), snap(b.right().into()), snap(b.bottom().into()));
    let reach = snap(m::GLOW_REACH);
    let (ol, ot, or, ob) = (l - reach, t - reach, r + reach, bot + reach);
    // One cell spans at most 1.5 % of the gradient: under one step of an 8-bit channel at 30 %.
    let dx = snap((0.015 * spread.len / spread.dir.0.abs()).clamp(4., 64.));
    let dy = snap((0.015 * spread.len / spread.dir.1.abs()).clamp(16., 256.));
    let near = |x: f32, y: f32| {
        // A blur mixes in what lies further inside: take the colour a little inside the edge.
        let k = 14f32.min((r - l) / 2.).min((bot - t) / 2.);
        (x.clamp(l + k, (r - k).max(l + k)), y.clamp(t + k, (bot - k).max(t + k)))
    };
    let mut cells = Vec::new();
    let mut region = |x0: f32, y0: f32, x1: f32, y1: f32| {
        let mut y = y0;
        while y < y1 - 1e-3 {
            let yn = (y + dy).min(y1);
            let mut x = x0;
            while x < x1 - 1e-3 {
                let xn = (x + dx).min(x1);
                cells.push((rect(x, y, xn, yn), near((x + xn) / 2., (y + yn) / 2.)));
                x = xn;
            }
            y = yn;
        }
    };
    region(ol, ot, or, t);
    region(ol, bot, or, ob);
    region(ol, t, l, bot);
    region(r, t, or, bot);
    // The notches between the round corners and the box, one device row at a time.
    let rows = (radius * sf).ceil() as i32;
    for i in 0..rows {
        let d = radius - (i as f32 + 0.5) / sf;
        let off = snap(radius - (radius * radius - d * d).max(0.).sqrt() + 0.5);
        if off <= 0. {
            continue;
        }
        let (y0, y1) = (i as f32 / sf, (i + 1) as f32 / sf);
        for (a, z) in [(t + y0, t + y1), (bot - y1, bot - y0)] {
            for (x0, x1) in [(l, l + off), (r - off, r)] {
                cells.push((rect(x0, a, x1, z), near((x0 + x1) / 2., (a + z) / 2.)));
            }
        }
    }
    cells
}

/// The coloured glow outside the border box `b`, at `strength` (0..=1) of its 30 %.
pub(crate) fn paint_glow(b: Bounds<Pixels>, radius: f32, strength: f32, t: &Theme, window: &mut Window) {
    if t.prism.is_none() || strength <= 0. || b.size.width <= px(0.) || b.size.height <= px(0.) {
        return;
    }
    let spread = Spread::over(b);
    for (cell, (x, y)) in glow_cells(b, radius, window.scale_factor(), &spread) {
        let shadow = BoxShadow {
            color: alpha(t.spectrum_at(spread.at(x, y)), m::GLOW_OPACITY * strength.min(1.)),
            offset: point(px(0.), px(0.)),
            blur_radius: px(m::GLOW_BLUR),
            spread_radius: px(0.),
            inset: false,
        };
        // Half a device pixel in from the edges: the mask is rounded outwards again, to them.
        let e = px(0.25 / window.scale_factor());
        masked(window, cell.dilate(-e), |w| w.paint_drop_shadows(b, Corners::all(px(radius)), &[shadow]));
    }
}

// ── the light coming on ───────────────────────────────────────────────────────

/// When the light came on (element state of a lit element).
#[derive(Clone, Copy)]
struct On(Instant);

/// `(ring reveal, glow strength, still moving)` this long after the light came on.
fn light_up(since: Instant, now: Instant) -> (f32, f32, bool) {
    if anim::reduced_motion() {
        return (1., 1., false);
    }
    let ms = now.saturating_duration_since(since).as_secs_f32() * 1000.;
    let part = |full: u64| {
        let d = anim::duration_ms(full) as f32;
        if d <= 0. || ms >= d { 1. } else { motion::EASE_LIGHT.eval(ms / d) }
    };
    let (ring, glow) = (part(motion::lumen::RING), part(motion::lumen::GLOW));
    (ring, glow, ring < 1. || glow < 1.)
}

fn progress(id: Option<&GlobalElementId>, animate: bool, window: &mut Window) -> (f32, f32) {
    let Some(id) = id.filter(|_| animate) else { return (1., 1.) };
    let now = Instant::now();
    let on = window.with_element_state(id, |s: Option<On>, _| {
        let s = s.unwrap_or(On(now));
        (s, s)
    });
    let (ring, glow, moving) = light_up(on.0, now);
    if moving {
        window.request_animation_frame();
    }
    (ring, glow)
}

// ── lit: a box with the frame around it ───────────────────────────────────────

/// Put the lit frame around `child` (whose border box it follows): the glow under it, the ring
/// over it. Neither is clipped by the child's own `overflow_hidden()`, only by what is around
/// it. The light comes on once, when the element first appears (ring 520 ms left to right, glow
/// 700 ms). [`crate::kit::popup`] is this around the popup box.
#[track_caller]
pub fn lit<E: IntoElement + 'static>(radius: f32, child: E) -> Lit<E> {
    Lit { id: ElementId::CodeLocation(*core::panic::Location::caller()), radius, lit: true, animate: true, child: Some(child) }
}

pub struct Lit<E> {
    id: ElementId,
    radius: f32,
    lit: bool,
    animate: bool,
    child: Option<E>,
}

impl<E> Lit<E> {
    /// Tell two lit boxes built at the same place of the code apart.
    pub fn key(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    /// `false`: the box without the light (a rail flyout, the capture toolbar, a popup under a
    /// dialog). When it turns on the light comes on again.
    pub fn lit(mut self, on: bool) -> Self {
        self.lit = on;
        self
    }

    /// `false`: the light is simply there.
    pub fn animate(mut self, yes: bool) -> Self {
        self.animate = yes;
        self
    }

    fn inner(&mut self) -> &mut E {
        self.child.as_mut().expect("built once")
    }
}

impl<E: Styled> Styled for Lit<E> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner().style()
    }
}

impl<E: ParentElement> ParentElement for Lit<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.inner().extend(elements)
    }
}

impl<E: InteractiveElement> InteractiveElement for Lit<E> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner().interactivity()
    }
}

impl<E: StatefulInteractiveElement> StatefulInteractiveElement for Lit<E> {}

impl<E: IntoElement + 'static> Element for Lit<E> {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let mut el = self.child.take().expect("request_layout runs once").into_any_element();
        (el.request_layout(window, cx), el)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        el: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        el.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        el: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if !self.lit {
            el.paint(window, cx);
            return;
        }
        let t = theme(cx).clone();
        let (ring, glow) = progress(id, self.animate, window);
        paint_glow(bounds, self.radius, glow, &t, window);
        el.paint(window, cx);
        paint_ring(bounds, self.radius, ring, &t, window);
    }
}

/// The frame alone, as the **last child** of a positioned box that has a **transparent** 1 px
/// border (GPUI paints a visible one over its children; use [`LitFrame::flush`] when the box has
/// no border) and does not clip. For boxes that cannot be wrapped in
/// [`lit`]: a tile on the canvas map, the scratchpad. `radius` is the box's outer radius.
#[track_caller]
pub fn lit_frame(radius: f32) -> LitFrame {
    LitFrame {
        id: ElementId::CodeLocation(*core::panic::Location::caller()),
        radius,
        animate: true,
        style: StyleRefinement::default(),
    }
    .absolute()
    .top(px(-1.))
    .left(px(-1.))
    .right(px(-1.))
    .bottom(px(-1.))
}

pub struct LitFrame {
    id: ElementId,
    radius: f32,
    animate: bool,
    style: StyleRefinement,
}

impl LitFrame {
    pub fn key(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    /// `false`: the light is simply there.
    pub fn animate(mut self, yes: bool) -> Self {
        self.animate = yes;
        self
    }

    /// The parent has no border: the frame follows its edge.
    pub fn flush(self) -> Self {
        self.top_0().left_0().right_0().bottom_0()
    }
}

impl Styled for LitFrame {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Element for LitFrame {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        use gpui::Refineable as _;
        let mut style = Style::default();
        style.refine(&self.style);
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let t = theme(cx).clone();
        let (ring, glow) = progress(id, self.animate, window);
        paint_glow(bounds, self.radius, glow, &t, window);
        paint_ring(bounds, self.radius, ring, &t, window);
    }
}

// ── the white edge ────────────────────────────────────────────────────────────

/// The white top edge that fades down the sides over 90 px: a dialog inside a window, the
/// chosen card. The last child of a box with a **transparent** 1 px border and the outer radius
/// `radius`: it draws the whole border (GPUI would paint the box's own over it).
pub fn lit_edge(radius: f32) -> LitEdge {
    LitEdge { radius, fall: m::EDGE_FALL, style: StyleRefinement::default() }
        .absolute()
        .top(px(-1.))
        .left(px(-1.))
        .right(px(-1.))
        .bottom(px(-1.))
}

pub struct LitEdge {
    radius: f32,
    fall: f32,
    style: StyleRefinement,
}

impl LitEdge {
    /// Height over which the light fades out (the mock's `--fall`).
    pub fn fall(mut self, px: f32) -> Self {
        self.fall = px.max(4.);
        self
    }
}

impl Styled for LitEdge {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Opacity of the edge `y` px under the top: 1 on the first pixel, .55 on the second, then down
/// to 0 at `fall`.
fn edge_alpha(y: f32, fall: f32) -> f32 {
    if y <= 1. {
        1.
    } else if y <= 2. {
        1. - 0.45 * (y - 1.)
    } else {
        0.55 * (1. - (y - 2.) / (fall - 2.)).clamp(0., 1.)
    }
}

impl Element for LitEdge {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        use gpui::Refineable as _;
        let mut style = Style::default();
        style.refine(&self.style);
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        b: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let (light, line) = (theme(cx).light(), theme(cx).line_2);
        window.paint_quad(fill(b, gpui::transparent_black()).corner_radii(Corners::all(px(self.radius))).border_widths(px(1.)).border_color(line));
        let Some(path) = ring_path(b, self.radius, 1.) else { return };
        let (top, h) = (f32::from(b.top()), f32::from(b.size.height).max(1.));
        let sf = window.scale_factor();
        let snap = |v: f32| (v * sf).round() / sf;
        let end = self.fall.min(h);
        for p in [0., 1., 2., end].windows(2).filter(|p| p[1] > p[0]) {
            let (a, z) = (p[0], p[1]);
            // The first pixel is solid, the second starts at .55.
            let from = if a < 1. { 1. } else if a < 2. { 0.55 } else { edge_alpha(a, self.fall) };
            let to = if z <= 1. { 1. } else if z <= 2. { 0.55 } else { edge_alpha(z, self.fall) };
            let bg = linear_gradient(180., linear_color_stop(alpha(light, from), a / h), linear_color_stop(alpha(light, to), z / h));
            let mask = rect(f32::from(b.left()) - 1., snap(top + a), f32::from(b.right()) + 1., snap(top + z));
            masked(window, mask, |w| w.paint_path(path.clone(), bg));
        }
    }
}

// ── hairlines that carry a mark ───────────────────────────────────────────────

/// A side of a box.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    Top,
    Right,
    Bottom,
    Left,
}

/// `el` with a hairline (`line`) along one edge that a tick, a [`tab_line`] or an [`open_line`]
/// can stand on. A border cannot carry them: GPUI paints it over the children. The line takes
/// 1 px of padding on that side, like a border would; call this before adding children, and do
/// not set the padding of that side afterwards.
pub fn lined(el: Div, edge: Edge, cx: &App) -> Div {
    let line = div().absolute().bg(theme(cx).line);
    match edge {
        Edge::Top => el.pt(px(1.)).child(line.top_0().left_0().right_0().h(px(1.))),
        Edge::Right => el.pr(px(1.)).child(line.right_0().top_0().bottom_0().w(px(1.))),
        Edge::Bottom => el.pb(px(1.)).child(line.bottom_0().left_0().right_0().h(px(1.))),
        Edge::Left => el.pl(px(1.)).child(line.left_0().top_0().bottom_0().w(px(1.))),
    }
    .relative()
}

// ── ticks ─────────────────────────────────────────────────────────────────────

/// The white tick standing on a hairline, 2 px wide and `h` high (18 in a list or a sidebar, 20
/// on the rail). Place it: `.child(tick(18., cx).absolute().right(px(-1.)).top(..))`.
/// The hairline under it must be [`lined`], not a border.
pub fn tick(h: f32, cx: &App) -> Div {
    div().w(px(m::TICK_W)).h(px(h)).flex_none().bg(theme(cx).light())
}

/// The tick of a row whose right (or left, with `.left(px(-1.)).right_auto()`) edge is the
/// hairline: centred on the row, fading in and out (180 ms) as `on` changes. The row must be
/// positioned and have an element id.
pub fn row_tick(on: bool, h: f32, cx: &App) -> impl IntoElement + use<> {
    let light = theme(cx).light();
    follow("row-tick", if on { 1. } else { 0. }, Timing::new(motion::lumen::HOVER, motion::EASE_MOVE), move |p| {
        div().absolute().right(px(-1.)).top(relative(0.5)).mt(px(-h / 2.)).w(px(m::TICK_W)).h(px(h)).bg(alpha(light, p))
    })
    .fade()
}

/// The 1 px line under the chosen tab, over the hairline the tabs stand on. Child of the tab
/// (positioned, with an element id).
pub fn tab_line(on: bool, cx: &App) -> impl IntoElement + use<> {
    let light = theme(cx).light();
    follow("tab-line", if on { 1. } else { 0. }, Timing::new(motion::lumen::HOVER, motion::EASE_MOVE), move |p| {
        div().absolute().left_0().right_0().bottom(px(-1.)).h(px(1.)).bg(alpha(light, p))
    })
    .fade()
}

/// "My popup is open": the 1 px line over the bar's top hairline, as wide as the button. Child
/// of a bar button that is 51 high, positioned and has an element id.
pub fn open_line(open: bool, cx: &App) -> impl IntoElement + use<> {
    let light = theme(cx).light();
    follow("open-line", if open { 1. } else { 0. }, Timing::new(motion::lumen::HOVER, motion::EASE_MOVE), move |p| {
        div().absolute().left_0().right_0().top(px(-1.)).h(px(1.)).bg(alpha(light, p))
    })
    .fade()
}

// ── the light line ────────────────────────────────────────────────────────────

/// A value as a line of light: `value` (0..=1) of the width, dim at its beginning and white at
/// its end, on a `line_2` track. 2 px high and as wide as its parent by default. The value eases
/// (160 ms) when it changes; give two lines under one id'd parent keys of their own.
///
/// ```ignore
/// light_line(0.62)                         // a load
/// light_line(0.3).height(1.5)              // the bar's meters
/// light_line(0.8).node(10.)                // the OSD
/// light_line(left).on_white()              // on the "needs you now" card
/// light_line(left).track(false)            // the time line of a toast
/// ```
pub fn light_line(value: f32) -> LightLine {
    LightLine {
        id: ElementId::Name("light-line".into()),
        value: value.clamp(0., 1.),
        height: m::LINE_H,
        from: 0.25,
        node: 0.,
        track: true,
        on_white: false,
        ease: true,
        mark: None,
    }
}

#[derive(IntoElement)]
pub struct LightLine {
    id: ElementId,
    value: f32,
    height: f32,
    from: f32,
    node: f32,
    track: bool,
    on_white: bool,
    ease: bool,
    mark: Option<f32>,
}

impl LightLine {
    pub fn key(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    pub fn height(mut self, px: f32) -> Self {
        self.height = px;
        self
    }

    /// Opacity at the beginning of the line: .25 on a load, .12 on a value one can drag (the
    /// default with a node), .10 on a time line (the default without a track).
    pub fn from(mut self, alpha: f32) -> Self {
        self.from = alpha;
        self
    }

    /// End in a node of this size.
    pub fn node(mut self, d: f32) -> Self {
        self.node = d;
        self.from = 0.12;
        self
    }

    /// `false`: no unlit part (toasts, a held row).
    pub fn track(mut self, yes: bool) -> Self {
        self.track = yes;
        if !yes {
            self.from = 0.10;
        }
        self
    }

    /// Dark on the white card.
    pub fn on_white(mut self) -> Self {
        self.on_white = true;
        self.from = 0.20;
        self
    }

    /// Follow `value` at once (a drag, a timer that calls every frame).
    pub fn immediate(mut self) -> Self {
        self.ease = false;
        self
    }

    /// A 1×10 mark at this share of the width (100 % on a volume line that goes to 150).
    pub fn mark(mut self, at: f32) -> Self {
        self.mark = Some(at);
        self
    }
}

impl RenderOnce for LightLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = theme(cx);
        let light = if self.on_white { t.on_accent } else { t.light() };
        let track = if self.on_white { alpha(t.on_accent, 0.14) } else { t.line_2 };
        let (h, node, from, mark) = (self.height, self.node, self.from, t.subtle);
        let timing = Timing::new(motion::timing::VALUE, motion::EASE_MOVE);
        div()
            .id(self.id)
            .relative()
            .w_full()
            .h(px(h))
            .flex_none()
            .when(self.track, |d| d.bg(track))
            .children(self.mark.map(|at| {
                div().absolute().left(relative(at)).top(px(h / 2. - 5.)).w(px(1.)).h(px(10.)).bg(mark)
            }))
            .child(
                follow("value", self.value, timing, move |v| {
                    div()
                        .absolute()
                        .size_full()
                        .child(div().h_full().w(relative(v)).bg(linear_gradient(
                            90.,
                            linear_color_stop(alpha(light, from), 0.),
                            linear_color_stop(light, 1.),
                        )))
                        .when(node > 0., |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .left(relative(v))
                                    .top(px((h - node) / 2.))
                                    .ml(px(-node / 2.))
                                    .size(px(node))
                                    .rounded(px(radius::node(node)))
                                    .bg(light),
                            )
                        })
                })
                .immediate(!self.ease),
            )
    }
}

// ── pieces of the spectrum ────────────────────────────────────────────────────

/// A solid piece of spectrum, left to right (the accent in a theme without one), `radius` at
/// its corners. The dock's focus pip is `spectrum_bar(16., 4., 2.)`.
pub fn spectrum_bar(w: f32, h: f32, radius: f32) -> SpectrumBar {
    SpectrumBar { radius, style: StyleRefinement::default() }.w(px(w)).h(px(h)).flex_none()
}

pub struct SpectrumBar {
    radius: f32,
    style: StyleRefinement,
}

impl Styled for SpectrumBar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Element for SpectrumBar {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        use gpui::Refineable as _;
        let mut style = Style::default();
        style.refine(&self.style);
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        b: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let t = theme(cx).clone();
        let radii = Corners::all(px(self.radius));
        if t.prism.is_none() {
            window.paint_quad(fill(b, t.accent).corner_radii(radii));
            return;
        }
        let sf = window.scale_factor();
        let snap = |v: f32| (v * sf).round() / sf;
        let (l, w) = (f32::from(b.left()), f32::from(b.size.width).max(1.));
        let xs = cut(snap(l), snap(l + w), SPECTRUM_STOPS.map(|s| snap(l + w * s)));
        for p in xs.windows(2) {
            let (a, z) = ((p[0] - l) / w, (p[1] - l) / w);
            let bg = linear_gradient(90., linear_color_stop(t.spectrum_at(a), a), linear_color_stop(t.spectrum_at(z), z));
            // (the mask is rounded outwards: a quarter of a device pixel in from both edges)
            let e = 0.25 / sf;
            masked(window, rect(p[0] + e, f32::from(b.top()) - 1., p[1] - e, f32::from(b.bottom()) + 1.), |win| {
                win.paint_quad(fill(b, bg).corner_radii(radii))
            });
        }
    }
}

/// A whole cut into its shares: 6 px high, 3 px apart, one colour each, at least 4 px wide.
/// `dim`: every share but this one goes to 28 %.
pub fn shares(parts: impl IntoIterator<Item = (f32, Hsla)>, dim: Option<usize>) -> Div {
    let parts: Vec<_> = parts.into_iter().filter(|(v, _)| *v > 0.).collect();
    let n = parts.len();
    div().w_full().h(px(m::SHARES_H)).flex().flex_none().gap(px(m::SHARES_GAP)).children(parts.into_iter().enumerate().map(
        move |(i, (v, c))| {
            let c = if dim.is_some_and(|d| d != i) { alpha(c, c.a * 0.28) } else { c };
            let (end, inner) = (radius::by([3., 1., 0.]), radius::by([1., 1., 0.]));
            let (first, last) = (if i == 0 { end } else { inner }, if i + 1 == n { end } else { inner });
            div()
                .h_full()
                .min_w(px(4.))
                .flex_grow(v)
                .flex_basis(px(0.))
                .rounded_tl(px(first))
                .rounded_bl(px(first))
                .rounded_tr(px(last))
                .rounded_br(px(last))
                .bg(c)
        },
    ))
}

/// A border colour on its way from `line_2` to `line_3` as a field takes focus, for callers that
/// draw their own.
pub fn focus_line(t: &Theme, p: f32) -> Hsla {
    mix(t.line_2, t.line_3, p)
}

/// Position of `at` relative to `b`, 0..=1 along x.
pub(crate) fn share_at(b: Bounds<Pixels>, at: Point<Pixels>) -> f32 {
    if b.size.width <= px(0.) { 0. } else { ((at.x - b.left()) / b.size.width).clamp(0., 1.) }
}

#[cfg(test)]
fn unit_box(w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(0.), px(0.)), size(px(w), px(h)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gradient_runs_from_corner_to_corner_like_css() {
        let s = Spread::over(unit_box(400., 900.));
        // 100deg: starts at the top left, ends at the bottom right
        assert!(s.at(0., 0.).abs() < 1e-4 && (s.at(400., 900.) - 1.).abs() < 1e-4);
        assert!((s.at(200., 450.) - 0.5).abs() < 1e-5);
        for t in [0.26, 0.5, 0.75] {
            assert!((s.at(s.x_of(t, 100.), 100.) - t).abs() < 1e-4);
            assert!((s.at(30., s.y_of(t, 30.)) - t).abs() < 1e-4);
        }
    }

    #[test]
    fn the_ring_fades_from_80_to_28_percent() {
        assert!((ring_alpha(0., 0., 100.) - 0.80).abs() < 1e-6);
        assert!((ring_alpha(100., 0., 100.) - 0.28).abs() < 1e-6);
        assert!((ring_alpha(50., 0., 100.) - 0.54).abs() < 1e-6);
        assert_eq!(edge_alpha(0.5, 90.), 1.);
        assert!((edge_alpha(2., 90.) - 0.55).abs() < 1e-6 && edge_alpha(90., 90.) == 0.);
    }

    #[test]
    fn glow_cells_tile_the_outside_without_overlap() {
        for sf in [1.0f32, 1.5, 2.0] {
            let b = Bounds::new(point(px(76.), px(300.)), size(px(400.), px(548.)));
            let cells = glow_cells(b, 14., sf, &Spread::over(b));
            // device-pixel edges
            for (c, _) in &cells {
                for v in [c.left(), c.right(), c.top(), c.bottom()] {
                    let d = f32::from(v) * sf;
                    assert!((d - d.round()).abs() < 1e-2, "{d}");
                }
            }
            // the area is exactly the outside plus the four notches: nothing painted twice
            let area: f32 = cells.iter().map(|(c, _)| f32::from(c.size.width) * f32::from(c.size.height)).sum();
            let reach = (m::GLOW_REACH * sf).round() / sf;
            let ring = (400. + 2. * reach) * (548. + 2. * reach) - 400. * 548.;
            let notches = area - ring;
            let exact = 4. * (14. * 14. - std::f32::consts::PI * 14. * 14. / 4.);
            assert!(notches > 0. && (notches - exact).abs() < 40., "{notches} vs {exact}");
            assert!(cells.len() < 700, "{}", cells.len());
        }
    }

    #[test]
    fn cuts_stay_inside_and_in_order() {
        assert_eq!(cut(0., 10., [5., -3., 20., 5.2]), vec![0., 5., 10.]);
    }
}
