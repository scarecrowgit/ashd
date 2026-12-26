//! [`light_chart`]: a value over time as one line of light (kit/mock-src/LightChart.dc.html).
//! Old is dim, now is white and ends in a node; a second series is grey; what lies ahead of a
//! "now" in the middle is drawn as unlit track. Under the pointer the node moves to the nearest
//! sample, a hair line stands on it and its value is written above.

use std::rc::Rc;

use gpui::{
    App, Bounds, Context, ElementId, IntoElement, MouseMoveEvent, PathBuilder, Pixels, Point, RenderOnce, SharedString,
    StyleRefinement, Styled, Window, canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, relative,
};

use crate::{
    light::share_at,
    metrics::{radius, text as ts},
    theme::theme,
    ui::alpha,
};

/// `points` from the oldest to the newest; `None` is a gap (no line is drawn across it).
///
/// ```ignore
/// light_chart("down", samples).unit("MB/s").ends("10 min ago", "now")
/// light_chart("battery", hours.map(Some)).top(100.).height(96.).ends("00:00", "24:00").at(0.6)
/// ```
pub fn light_chart(id: impl Into<ElementId>, points: impl IntoIterator<Item = Option<f32>>) -> LightChart {
    LightChart {
        id: id.into(),
        points: points.into_iter().collect(),
        second: Vec::new(),
        format: Rc::new(|v| format!("{v:.0}").into()),
        from: None,
        to: None,
        height: 64.,
        top: None,
        at: 1.,
        hover: true,
        style: StyleRefinement::default(),
    }
}

#[derive(IntoElement)]
pub struct LightChart {
    id: ElementId,
    points: Vec<Option<f32>>,
    second: Vec<Option<f32>>,
    format: Rc<dyn Fn(f32) -> SharedString>,
    from: Option<SharedString>,
    to: Option<SharedString>,
    height: f32,
    top: Option<f32>,
    at: f32,
    hover: bool,
    style: StyleRefinement,
}

impl LightChart {
    /// A quieter second series on the same scale (`line_3`): upload under download.
    pub fn second(mut self, points: impl IntoIterator<Item = Option<f32>>) -> Self {
        self.second = points.into_iter().collect();
        self
    }

    /// The unit of the readout: "24 MB/s".
    pub fn unit(self, unit: impl Into<SharedString>) -> Self {
        let unit: SharedString = unit.into();
        self.format(move |v| format!("{} {unit}", trim(v)).into())
    }

    /// The whole text of the readout.
    pub fn format(mut self, f: impl Fn(f32) -> SharedString + 'static) -> Self {
        self.format = Rc::new(f);
        self
    }

    /// What stands under the two ends.
    pub fn ends(mut self, from: impl Into<SharedString>, to: impl Into<SharedString>) -> Self {
        self.from = Some(from.into());
        self.to = Some(to.into());
        self
    }

    /// Height of the drawing without the labels (64).
    pub fn height(mut self, px: f32) -> Self {
        self.height = px;
        self
    }

    /// The value at the top edge; default the largest one and a tenth.
    pub fn top(mut self, v: f32) -> Self {
        self.top = Some(v);
        self
    }

    /// Where "now" is, 0..=1 of the width: the line after it is what is planned.
    pub fn at(mut self, share: f32) -> Self {
        self.at = share.clamp(0., 1.);
        self
    }

    /// `false`: no readout under the pointer.
    pub fn hover(mut self, yes: bool) -> Self {
        self.hover = yes;
        self
    }
}

impl Styled for LightChart {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

fn trim(v: f32) -> String {
    if v.fract().abs() < 0.05 || v.abs() >= 100. { format!("{v:.0}") } else { format!("{v:.1}") }
}

/// Index of the sample nearest to `share` of the width that has a value.
fn nearest(points: &[Option<f32>], share: f32) -> Option<usize> {
    let last = points.len().checked_sub(1)?;
    let want = (share * last as f32).round() as i64;
    points.iter().enumerate().filter(|(_, v)| v.is_some()).map(|(i, _)| i).min_by_key(|i| (*i as i64 - want).abs())
}

/// Maps samples to pixels like the mock: `y = h - 1 - v / top * (h - 9)`.
#[derive(Clone, Copy)]
struct Scale {
    b: Bounds<Pixels>,
    top: f32,
    n: usize,
}

impl Scale {
    fn at(&self, i: usize, v: f32) -> Point<Pixels> {
        let (w, h) = (f32::from(self.b.size.width), f32::from(self.b.size.height));
        let x = if self.n > 1 { i as f32 / (self.n - 1) as f32 * w } else { w };
        let y = h - 1. - (v / self.top).clamp(0., 1.) * (h - 9.);
        self.b.origin + point(px(x), px(y))
    }

    /// The runs of `points[range]` between gaps, as stroked paths of `width` with the x (from
    /// the left edge) they begin and end at.
    fn strokes(&self, points: &[Option<f32>], range: std::ops::RangeInclusive<usize>, width: f32) -> Vec<(gpui::Path, f32, f32)> {
        let mut out = Vec::new();
        let mut run: Vec<Point<Pixels>> = Vec::new();
        let mut flush = |run: &mut Vec<Point<Pixels>>| {
            if run.len() > 1 {
                let mut p = PathBuilder::stroke(px(width));
                p.move_to(run[0]);
                for q in &run[1..] {
                    p.line_to(*q);
                }
                let x = |p: &Point<Pixels>| f32::from(p.x - self.b.left());
                out.extend(p.build().ok().map(|p| (p, x(&run[0]), x(&run[run.len() - 1]))));
            }
            run.clear();
        };
        for i in range {
            match points.get(i).copied().flatten() {
                Some(v) => run.push(self.at(i, v)),
                None => flush(&mut run),
            }
        }
        flush(&mut run);
        out
    }
}

#[derive(Default)]
struct Hover {
    bounds: Bounds<Pixels>,
    at: Option<usize>,
}

impl RenderOnce for LightChart {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use gpui::Refineable as _;
        let key = ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "hover".into());
        let hover = window.use_keyed_state(key, cx, |_, _: &mut Context<Hover>| Hover::default());
        let t = theme(cx).clone();
        let points = Rc::new(self.points);
        let second = self.second;
        let n = points.len();
        let max = points.iter().chain(second.iter()).flatten().copied().fold(0f32, f32::max);
        let top = self.top.unwrap_or(max * 1.1).max(f32::MIN_POSITIVE);
        let now = if n == 0 { 0 } else { (self.at * (n - 1) as f32).round() as usize };
        let picked = hover.read(cx).at.filter(|i| points.get(*i).copied().flatten().is_some());
        let node = picked.or_else(|| (0..=now.min(n.saturating_sub(1))).rev().find(|i| points.get(*i).copied().flatten().is_some()));
        let light = t.light();

        let drawing = {
            let (points, hover) = (points.clone(), hover.clone());
            canvas(
                move |b, _, cx| {
                    if hover.read(cx).bounds != b {
                        hover.update(cx, |h, _| h.bounds = b);
                    }
                },
                move |b, _, window, _| {
                    let s = Scale { b, top, n: n.max(1) };
                    window.paint_quad(fill(Bounds::from_corners(point(b.left(), b.bottom() - px(1.)), b.bottom_right()), t.line_2));
                    if n == 0 {
                        return;
                    }
                    if !second.is_empty() {
                        let s2 = Scale { n: second.len(), ..s };
                        for (p, ..) in s2.strokes(&second, 0..=second.len() - 1, 1.) {
                            window.paint_path(p, t.line_3);
                        }
                    }
                    if now + 1 < n {
                        for (p, ..) in s.strokes(&points, now..=n - 1, 1.5) {
                            window.paint_path(p, t.line_2);
                        }
                    }
                    // Dim at the left end of the chart, white at "now": the gradient is given per
                    // run in shares of the run's own box.
                    let now_x = f32::from(s.at(now, 0.).x - b.left()).max(1.);
                    for (p, x0, x1) in s.strokes(&points, 0..=now, 1.5) {
                        let glow = |x: f32| 0.14 + 0.86 * (x / now_x).clamp(0., 1.);
                        let bg = linear_gradient(
                            90.,
                            linear_color_stop(alpha(light, glow(x0)), 0.),
                            linear_color_stop(alpha(light, glow(x1)), 1.),
                        );
                        window.paint_path(p, bg);
                    }
                    if let Some((i, v)) = node.and_then(|i| Some((i, points[i]?))) {
                        let c = s.at(i, v);
                        if picked.is_some() {
                            let x = c.x - px(0.5);
                            window.paint_quad(fill(Bounds::from_corners(point(x, b.top()), point(x + px(1.), b.bottom() - px(1.))), t.line_3));
                        }
                        for (r, color) in [(7., alpha(light, 0.16)), (3.5, light)] {
                            let o = point(px(r), px(r));
                            // the node of a light line, as on a slider
                            window.paint_quad(fill(Bounds::from_corners(c - o, c + o), color).corner_radii(px(radius::node(2. * r))));
                        }
                    }
                },
            )
            .w_full()
            .h(px(self.height))
        };

        let read = picked.and_then(|i| Some((i, points[i]?))).map(|(i, v)| {
            // Kept 12 % away from both ends, as in the mock. The box is a zero-wide anchor whose
            // child is centred on it.
            let share = (i as f32 / (n.max(2) - 1) as f32).clamp(0.12, 0.88);
            div().absolute().top(px(-4.)).left(relative(share)).w(px(0.)).flex().justify_center().child(
                div()
                    .flex_none()
                    .px(px(6.))
                    .bg(theme(cx).surface)
                    .font_family(theme(cx).font_mono.clone())
                    .text_size(px(ts::NUM.0))
                    .line_height(px(18.))
                    .whitespace_nowrap()
                    .text_color(theme(cx).strong)
                    .child((self.format)(v)),
            )
        });
        let ends = (self.from.is_some() || self.to.is_some()).then(|| {
            div()
                .flex()
                .justify_between()
                .mt(px(6.))
                .font_family(theme(cx).font_mono.clone())
                .text_size(px(ts::LABEL.0))
                .line_height(px(16.))
                .text_color(theme(cx).subtle)
                .child(self.from.unwrap_or_default())
                .child(self.to.unwrap_or_default())
        });
        let mut el = div().id(self.id).relative().w_full().flex().flex_col().flex_none().child(drawing).children(read).children(ends);
        if self.hover && n > 1 {
            let (h_move, h_leave) = (hover.clone(), hover);
            el = el
                .on_mouse_move(move |ev: &MouseMoveEvent, _, cx| {
                    let at = nearest(&points, share_at(h_move.read(cx).bounds, ev.position));
                    if h_move.read(cx).at != at {
                        h_move.update(cx, |h, cx| {
                            h.at = at;
                            cx.notify();
                        });
                    }
                })
                .on_hover(move |on, _, cx| {
                    if !*on && h_leave.read(cx).at.is_some() {
                        h_leave.update(cx, |h, cx| {
                            h.at = None;
                            cx.notify();
                        });
                    }
                });
        }
        el.style().refine(&self.style);
        el
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_finds_the_nearest_sample_with_a_value() {
        let p = [Some(1.), None, None, Some(4.), Some(5.)];
        assert_eq!(nearest(&p, 0.0), Some(0));
        assert_eq!(nearest(&p, 0.5), Some(3), "a gap has no value to read");
        assert_eq!(nearest(&p, 1.0), Some(4));
        assert_eq!(nearest(&[], 0.5), None);
        assert_eq!(nearest(&[None], 0.5), None);
    }

    #[test]
    fn gaps_split_the_line() {
        let b = Bounds::from_corners(point(px(0.), px(0.)), point(px(100.), px(64.)));
        let s = Scale { b, top: 10., n: 6 };
        let p = [Some(1.), Some(2.), None, Some(3.), Some(4.), Some(5.)];
        assert_eq!(s.strokes(&p, 0..=5, 1.5).len(), 2);
        assert_eq!(s.strokes(&p, 1..=3, 1.5).len(), 0, "a single sample is no line");
        assert_eq!(s.at(5, 10.), point(px(100.), px(8.)));
        assert_eq!(s.at(0, 0.), point(px(0.), px(63.)));
    }

    #[test]
    fn readouts_are_short() {
        assert_eq!((trim(24.0), trim(3.24), trim(128.4)), ("24".into(), "3.2".into(), "128".into()));
    }
}
