//! Grid-fitting ("hinting") of the stroke glyphs for one device pixel size.
//!
//! GPUI rasterises a monochrome SVG at twice the device size and lets the GPU average it 2:1
//! (`Window::paint_svg`, `SMOOTH_SVG_SCALE_FACTOR`); with the sprite on whole device pixels
//! that is an accurate area coverage. The softness of a small glyph is therefore its
//! geometry: a 1.6 unit stroke of the 24 grid is 1.27 px wide at 19 px and lands anywhere
//! between two pixel centres, so it covers two or three half-lit pixels. [`hint`] rewrites a
//! glyph for an `n`×`n` device box before it is rasterised:
//!
//! - every axis-parallel stretch of a stroke (straight segments, the extremes of curves,
//!   circles, ellipses and rect sides) is centred so that its core covers whole pixels (on a
//!   pixel centre for an odd core width, on a pixel edge for an even one), leaving an even
//!   faint fringe for the fraction (1.27 px: one full pixel and 0.14 on each side);
//! - every axis-parallel edge of a filled shape lands on a pixel edge;
//! - everything between those edges follows by piecewise-linear interpolation of their moves
//!   (per axis), so curves and diagonals stay smooth; no edge moves by more than half a pixel
//!   (one pixel when two features would otherwise merge into one);
//! - strokes are at least one device pixel wide (a 0.8 px line at 12 px only greys out).
//!
//! The input is the icon subset of `ashd/assets/icons` (a root `<svg>` with paint defaults and
//! `path`, `circle`, `ellipse`, `rect`, `line`, `polyline`, `polygon` children; no groups or
//! transforms, which `icons::tests` enforces). The output is an SVG whose user units are
//! device pixels (`viewBox="0 0 n n"`); colours stay `#000` (the alpha is the mask).

use std::fmt::Write as _;

/// Thinnest stroke drawn, in device pixels.
const MIN_STROKE: f32 = 1.0;
/// Two edges closer than this (device px) move together.
const CLUSTER: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq)]
struct P {
    x: f32,
    y: f32,
}

fn p(x: f32, y: f32) -> P {
    P { x, y }
}

#[derive(Clone, Copy, Debug)]
enum Seg {
    M(P),
    L(P),
    C(P, P, P),
    Z,
}

#[derive(Clone, Debug)]
enum Shape {
    Path(Vec<Seg>),
    Ellipse { cx: f32, cy: f32, rx: f32, ry: f32 },
    Rect { x: f32, y: f32, w: f32, h: f32, rx: f32, ry: f32 },
}

#[derive(Clone, Debug)]
struct Elem {
    shape: Shape,
    fill: bool,
    /// Stroke width in source units, `None` = no stroke.
    stroke: Option<f32>,
    /// Pass-through presentation attributes (`stroke-linecap`, `stroke-linejoin`).
    extra: Vec<(String, String)>,
}

/// The glyph `src` (24 grid) fitted to an `n`×`n` device pixel box. `None` if `src` is not of
/// the supported subset (the caller then draws it unhinted).
pub(crate) fn hint(src: &str, n: u32) -> Option<String> {
    let (root, children) = tags(src)?;
    let view = attr(&root, "viewBox").and_then(|v| {
        let v: Vec<f32> = numbers(v);
        (v.len() == 4 && v[2] > 0.0 && v[3] > 0.0).then(|| (v[0], v[1], v[2], v[3]))
    })?;
    let root_fill = attr(&root, "fill").is_none_or(|f| f != "none");
    let root_stroke = attr(&root, "stroke").is_some_and(|s| s != "none");
    let root_sw = attr(&root, "stroke-width").and_then(|w| w.parse().ok()).unwrap_or(1.0);

    let mut elems = Vec::new();
    for (tag, attrs) in &children {
        let num = |k: &str| attr(attrs, k).and_then(|v| v.trim().parse::<f32>().ok());
        let shape = match tag.as_str() {
            "path" => Shape::Path(parse_path(attr(attrs, "d")?)?),
            "circle" => {
                let r = num("r")?;
                Shape::Ellipse { cx: num("cx").unwrap_or(0.0), cy: num("cy").unwrap_or(0.0), rx: r, ry: r }
            }
            "ellipse" => Shape::Ellipse {
                cx: num("cx").unwrap_or(0.0),
                cy: num("cy").unwrap_or(0.0),
                rx: num("rx")?,
                ry: num("ry")?,
            },
            "rect" => {
                let (w, h) = (num("width")?, num("height")?);
                let (rx, ry) = match (num("rx"), num("ry")) {
                    (Some(a), Some(b)) => (a, b),
                    (Some(a), None) | (None, Some(a)) => (a, a),
                    (None, None) => (0.0, 0.0),
                };
                Shape::Rect { x: num("x").unwrap_or(0.0), y: num("y").unwrap_or(0.0), w, h, rx: rx.min(w / 2.0), ry: ry.min(h / 2.0) }
            }
            "line" => Shape::Path(vec![
                Seg::M(p(num("x1").unwrap_or(0.0), num("y1").unwrap_or(0.0))),
                Seg::L(p(num("x2").unwrap_or(0.0), num("y2").unwrap_or(0.0))),
            ]),
            "polyline" | "polygon" => {
                let v = numbers(attr(attrs, "points")?);
                let mut segs: Vec<Seg> = v
                    .chunks_exact(2)
                    .enumerate()
                    .map(|(i, c)| if i == 0 { Seg::M(p(c[0], c[1])) } else { Seg::L(p(c[0], c[1])) })
                    .collect();
                if tag == "polygon" {
                    segs.push(Seg::Z);
                }
                Shape::Path(segs)
            }
            _ => return None,
        };
        let fill = attr(attrs, "fill").map_or(root_fill, |f| f != "none");
        let stroked = attr(attrs, "stroke").map_or(root_stroke, |s| s != "none");
        let sw = attr(attrs, "stroke-width").and_then(|w| w.parse().ok()).unwrap_or(root_sw);
        let extra = ["stroke-linecap", "stroke-linejoin"]
            .iter()
            .filter_map(|k| attr(attrs, k).map(|v| (k.to_string(), v.to_string())))
            .collect();
        elems.push(Elem { shape, fill, stroke: stroked.then_some(sw), extra });
    }

    let (vx, vy, vw, vh) = view;
    let nf = n as f32;
    let s = (nf / vw).min(nf / vh);
    // the viewBox centred in the box (square glyphs: no offset)
    let (ox, oy) = ((nf - vw * s) / 2.0 - vx * s, (nf - vh * s) / 2.0 - vy * s);
    let dev = |q: P| p(q.x * s + ox, q.y * s + oy);
    let width = |sw: f32| (sw * s).max(MIN_STROKE);

    // edges to fit, per axis, in device px
    let (mut kx, mut ky) = (Vec::new(), Vec::new());
    for e in &elems {
        let kind = match e.stroke {
            Some(sw) => Kind::Stroke(width(sw)),
            None if e.fill => Kind::Fill,
            None => continue,
        };
        let mut add = |axis_x: bool, u: f32| {
            let k = Key { u, kind };
            if axis_x { kx.push(k) } else { ky.push(k) }
        };
        match &e.shape {
            Shape::Ellipse { cx, cy, rx, ry } => {
                let (a, b) = (dev(p(cx - rx, cy - ry)), dev(p(cx + rx, cy + ry)));
                add(true, a.x);
                add(true, b.x);
                add(false, a.y);
                add(false, b.y);
            }
            Shape::Rect { x, y, w, h, .. } => {
                let (a, b) = (dev(p(*x, *y)), dev(p(x + w, y + h)));
                add(true, a.x);
                add(true, b.x);
                add(false, a.y);
                add(false, b.y);
            }
            Shape::Path(segs) => {
                for_each_segment(segs, |seg| match seg {
                    Piece::Line(a, b) => {
                        let (a, b) = (dev(a), dev(b));
                        let len = (b.x - a.x).hypot(b.y - a.y);
                        if len < 1e-3 {
                            return;
                        }
                        if (b.x - a.x).abs() < 1e-3 * len.max(1.0) {
                            add(true, a.x);
                        } else if (b.y - a.y).abs() < 1e-3 * len.max(1.0) {
                            add(false, a.y);
                        }
                    }
                    Piece::Cubic(a, c1, c2, b) => {
                        let (a, c1, c2, b) = (dev(a), dev(c1), dev(c2), dev(b));
                        for t in extrema(a.x, c1.x, c2.x, b.x) {
                            add(true, cubic(a.x, c1.x, c2.x, b.x, t));
                        }
                        for t in extrema(a.y, c1.y, c2.y, b.y) {
                            add(false, cubic(a.y, c1.y, c2.y, b.y, t));
                        }
                    }
                });
            }
        }
    }
    let fx = fit_axis(kx, nf);
    let fy = fit_axis(ky, nf);
    let map = |q: P| {
        let d = dev(q);
        p(d.x + delta(&fx, d.x), d.y + delta(&fy, d.y))
    };

    let mut out = String::with_capacity(src.len() + 256);
    let _ = write!(
        out,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{n}" height="{n}" viewBox="0 0 {n} {n}" fill="none" stroke="#000" stroke-linecap="{}" stroke-linejoin="{}">"##,
        attr(&root, "stroke-linecap").unwrap_or("butt"),
        attr(&root, "stroke-linejoin").unwrap_or("miter"),
    );
    for e in &elems {
        match &e.shape {
            Shape::Path(segs) => {
                out.push_str("<path d=\"");
                for seg in segs {
                    match *seg {
                        Seg::M(a) => {
                            let a = map(a);
                            let _ = write!(out, "M{} {}", f(a.x), f(a.y));
                        }
                        Seg::L(a) => {
                            let a = map(a);
                            let _ = write!(out, "L{} {}", f(a.x), f(a.y));
                        }
                        Seg::C(c1, c2, b) => {
                            let (c1, c2, b) = (map(c1), map(c2), map(b));
                            let _ = write!(out, "C{} {} {} {} {} {}", f(c1.x), f(c1.y), f(c2.x), f(c2.y), f(b.x), f(b.y));
                        }
                        Seg::Z => out.push('Z'),
                    }
                }
                out.push('"');
            }
            Shape::Ellipse { cx, cy, rx, ry } => {
                let (a, b) = (map(p(cx - rx, cy - ry)), map(p(cx + rx, cy + ry)));
                let _ = write!(
                    out,
                    r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}""#,
                    f((a.x + b.x) / 2.0),
                    f((a.y + b.y) / 2.0),
                    f((b.x - a.x).max(0.0) / 2.0),
                    f((b.y - a.y).max(0.0) / 2.0)
                );
            }
            Shape::Rect { x, y, w, h, rx, ry } => {
                let (a, b) = (map(p(*x, *y)), map(p(x + w, y + h)));
                let (w, h) = ((b.x - a.x).max(0.0), (b.y - a.y).max(0.0));
                let _ = write!(
                    out,
                    r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}" ry="{}""#,
                    f(a.x),
                    f(a.y),
                    f(w),
                    f(h),
                    f((rx * s).min(w / 2.0)),
                    f((ry * s).min(h / 2.0))
                );
            }
        }
        let _ = write!(out, r##" fill="{}""##, if e.fill { "#000" } else { "none" });
        match e.stroke {
            Some(sw) => {
                let _ = write!(out, r#" stroke-width="{}""#, f(width(sw)));
            }
            None => out.push_str(r#" stroke="none""#),
        }
        for (k, v) in &e.extra {
            let _ = write!(out, r#" {k}="{v}""#);
        }
        out.push_str("/>");
    }
    out.push_str("</svg>");
    Some(out)
}

fn f(v: f32) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

// ── fitting ─────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// A stroke of this device width: its centre goes where its core covers whole pixels.
    Stroke(f32),
    /// The edge of a filled shape: on a pixel edge.
    Fill,
}

#[derive(Clone, Copy, Debug)]
struct Key {
    u: f32,
    kind: Kind,
}

/// Where the edge `k` should go in a box of `n` device px.
fn snap(k: Key, n: f32) -> f32 {
    let (off, half) = match k.kind {
        Kind::Fill => (0.0, 0.0),
        Kind::Stroke(w) => {
            // the whole pixels it can cover; the rest is an even fringe on both sides
            let core = (w + 0.25).floor().max(1.0);
            (if core as i32 % 2 == 1 { 0.5 } else { 0.0 }, w / 2.0)
        }
    };
    let v = k.u - off;
    let lo = v.floor();
    let frac = v - lo;
    // exact ties go toward the centre, so symmetric glyphs stay symmetric
    let toward_centre_up = k.u < n / 2.0;
    let mut t = if (frac - 0.5).abs() < 1e-3 {
        if toward_centre_up { lo + 1.0 } else { lo }
    } else {
        v.round()
    } + off;
    // keep the stroke inside the box
    if t - half < -1e-3 && t + 1.0 + half <= n + 1e-3 {
        t += 1.0;
    } else if t + half > n + 1e-3 && t - 1.0 - half >= -1e-3 {
        t -= 1.0;
    }
    t
}

/// Sorted `(edge, move)` pairs for one axis.
fn fit_axis(mut keys: Vec<Key>, n: f32) -> Vec<(f32, f32)> {
    keys.sort_by(|a, b| a.u.total_cmp(&b.u));
    // one key per position: a stroke wins over a fill, the widest stroke over a thinner one
    let mut merged: Vec<Key> = Vec::with_capacity(keys.len());
    for k in keys {
        match merged.last_mut() {
            Some(m) if (k.u - m.u).abs() < 0.02 => {
                m.kind = match (m.kind, k.kind) {
                    (Kind::Stroke(a), Kind::Stroke(b)) => Kind::Stroke(a.max(b)),
                    (Kind::Stroke(a), Kind::Fill) | (Kind::Fill, Kind::Stroke(a)) => Kind::Stroke(a),
                    (Kind::Fill, Kind::Fill) => Kind::Fill,
                };
            }
            _ => merged.push(k),
        }
    }
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(merged.len());
    let mut prev: Option<(f32, f32)> = None; // (u, target)
    for k in merged {
        let mut t = snap(k, n);
        if let Some((pu, pt)) = prev {
            if k.u - pu < CLUSTER {
                // features this close move as one
                t = k.u + (pt - pu);
            } else if t <= pt + 0.25 {
                // distinct features would merge (or swap): keep them a pixel apart
                t += 1.0;
            }
        }
        prev = Some((k.u, t));
        out.push((k.u, t - k.u));
    }
    out
}

/// The move at `u`: the moves of the fitted edges, linearly interpolated between them and
/// constant beyond the outermost ones.
fn delta(fit: &[(f32, f32)], u: f32) -> f32 {
    match fit {
        [] => 0.0,
        [only] => only.1,
        _ => {
            let i = fit.partition_point(|e| e.0 <= u);
            if i == 0 {
                fit[0].1
            } else if i == fit.len() {
                fit[i - 1].1
            } else {
                let (a, b) = (fit[i - 1], fit[i]);
                let t = if b.0 - a.0 > 1e-6 { (u - a.0) / (b.0 - a.0) } else { 0.0 };
                a.1 + (b.1 - a.1) * t
            }
        }
    }
}

// ── geometry ────────────────────────────────────────────────────────────────

enum Piece {
    Line(P, P),
    Cubic(P, P, P, P),
}

fn for_each_segment(segs: &[Seg], mut f: impl FnMut(Piece)) {
    let (mut cur, mut start) = (p(0.0, 0.0), p(0.0, 0.0));
    for seg in segs {
        match *seg {
            Seg::M(a) => {
                cur = a;
                start = a;
            }
            Seg::L(a) => {
                f(Piece::Line(cur, a));
                cur = a;
            }
            Seg::C(c1, c2, b) => {
                f(Piece::Cubic(cur, c1, c2, b));
                cur = b;
            }
            Seg::Z => {
                f(Piece::Line(cur, start));
                cur = start;
            }
        }
    }
}

fn cubic(a: f32, b: f32, c: f32, d: f32, t: f32) -> f32 {
    let mt = 1.0 - t;
    mt * mt * mt * a + 3.0 * mt * mt * t * b + 3.0 * mt * t * t * c + t * t * t * d
}

/// Parameters in [0, 1] where the cubic's coordinate has a zero derivative.
fn extrema(a: f32, b: f32, c: f32, d: f32) -> Vec<f32> {
    // derivative / 3: qa t² + qb t + qc
    let qa = -a + 3.0 * b - 3.0 * c + d;
    let qb = 2.0 * (a - 2.0 * b + c);
    let qc = b - a;
    let scale = a.abs().max(b.abs()).max(c.abs()).max(d.abs()).max(1.0);
    let eps = 1e-5 * scale;
    let mut ts = Vec::new();
    if qa.abs() < eps {
        if qb.abs() > eps {
            ts.push(-qc / qb);
        } else if qc.abs() < eps {
            return ts; // constant
        }
    } else {
        let disc = qb * qb - 4.0 * qa * qc;
        if disc >= -eps * eps {
            let r = disc.max(0.0).sqrt();
            ts.push((-qb + r) / (2.0 * qa));
            ts.push((-qb - r) / (2.0 * qa));
        }
    }
    // an endpoint whose tangent is already axis-parallel
    if qc.abs() < eps {
        ts.push(0.0);
    }
    if (qa + qb + qc).abs() < eps {
        ts.push(1.0);
    }
    ts.retain(|t| (-1e-4..=1.0 + 1e-4).contains(t));
    ts.iter_mut().for_each(|t| *t = t.clamp(0.0, 1.0));
    ts
}

// ── parsing ─────────────────────────────────────────────────────────────────

type Attrs = Vec<(String, String)>;

fn attr<'a>(attrs: &'a Attrs, k: &str) -> Option<&'a str> {
    attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
}

/// The root element's attributes and the child elements (name, attributes).
fn tags(src: &str) -> Option<(Attrs, Vec<(String, Attrs)>)> {
    let mut root = None;
    let mut children = Vec::new();
    let mut rest = src;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let end = rest.find('>')?;
        let body = &rest[..end];
        rest = &rest[end + 1..];
        if body.starts_with('/') || body.starts_with('?') || body.starts_with('!') {
            continue;
        }
        let body = body.strip_suffix('/').unwrap_or(body);
        let name_end = body.find(|c: char| c.is_whitespace()).unwrap_or(body.len());
        let (name, mut a) = (body[..name_end].to_string(), &body[name_end..]);
        let mut attrs = Vec::new();
        loop {
            a = a.trim_start();
            let Some(eq) = a.find('=') else { break };
            let key = a[..eq].trim().to_string();
            let v = a[eq + 1..].trim_start();
            let q = v.chars().next()?;
            if q != '"' && q != '\'' {
                return None;
            }
            let close = v[1..].find(q)?;
            attrs.push((key, v[1..1 + close].to_string()));
            a = &v[close + 2..];
        }
        if root.is_none() {
            if name != "svg" {
                return None;
            }
            root = Some(attrs);
        } else {
            children.push((name, attrs));
        }
    }
    Some((root?, children))
}

fn numbers(s: &str) -> Vec<f32> {
    let mut lx = Lexer { s: s.as_bytes(), i: 0 };
    let mut v = Vec::new();
    while let Some(n) = lx.number() {
        v.push(n);
    }
    v
}

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl Lexer<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len() && (self.s[self.i].is_ascii_whitespace() || self.s[self.i] == b',') {
            self.i += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip();
        self.s.get(self.i).copied()
    }

    fn number(&mut self) -> Option<f32> {
        self.skip();
        let start = self.i;
        let s = self.s;
        let mut j = self.i;
        if j < s.len() && (s[j] == b'+' || s[j] == b'-') {
            j += 1;
        }
        let mut digits = false;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
            digits = true;
        }
        if j < s.len() && s[j] == b'.' {
            j += 1;
            while j < s.len() && s[j].is_ascii_digit() {
                j += 1;
                digits = true;
            }
        }
        if !digits {
            return None;
        }
        if j < s.len() && (s[j] == b'e' || s[j] == b'E') {
            let mut k = j + 1;
            if k < s.len() && (s[k] == b'+' || s[k] == b'-') {
                k += 1;
            }
            if k < s.len() && s[k].is_ascii_digit() {
                while k < s.len() && s[k].is_ascii_digit() {
                    k += 1;
                }
                j = k;
            }
        }
        self.i = j;
        std::str::from_utf8(&s[start..j]).ok()?.parse().ok()
    }

    /// An arc flag: a single `0` or `1`, which may be written without separators.
    fn flag(&mut self) -> Option<bool> {
        match self.peek()? {
            b'0' => {
                self.i += 1;
                Some(false)
            }
            b'1' => {
                self.i += 1;
                Some(true)
            }
            _ => None,
        }
    }
}

fn parse_path(d: &str) -> Option<Vec<Seg>> {
    let mut lx = Lexer { s: d.as_bytes(), i: 0 };
    let mut segs = Vec::new();
    let (mut cur, mut start) = (p(0.0, 0.0), p(0.0, 0.0));
    // last control point, for S / T
    let mut last_c2: Option<P> = None;
    let mut last_q: Option<P> = None;
    let mut cmd = 0u8;
    while let Some(c) = lx.peek() {
        if c.is_ascii_alphabetic() {
            cmd = c;
            lx.i += 1;
        } else if cmd == 0 {
            return None;
        }
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { cur } else { p(0.0, 0.0) };
        let pt = |lx: &mut Lexer<'_>| -> Option<P> {
            let x = lx.number()?;
            let y = lx.number()?;
            Some(p(base.x + x, base.y + y))
        };
        let (mut nc2, mut nq) = (None, None);
        match cmd.to_ascii_uppercase() {
            b'M' => {
                let a = pt(&mut lx)?;
                segs.push(Seg::M(a));
                cur = a;
                start = a;
                // further pairs are line-tos
                cmd = if rel { b'l' } else { b'L' };
            }
            b'L' => {
                let a = pt(&mut lx)?;
                segs.push(Seg::L(a));
                cur = a;
            }
            b'H' => {
                let x = lx.number()?;
                let a = p(if rel { cur.x + x } else { x }, cur.y);
                segs.push(Seg::L(a));
                cur = a;
            }
            b'V' => {
                let y = lx.number()?;
                let a = p(cur.x, if rel { cur.y + y } else { y });
                segs.push(Seg::L(a));
                cur = a;
            }
            b'C' => {
                let (c1, c2, b) = (pt(&mut lx)?, pt(&mut lx)?, pt(&mut lx)?);
                segs.push(Seg::C(c1, c2, b));
                cur = b;
                nc2 = Some(c2);
            }
            b'S' => {
                let c1 = last_c2.map_or(cur, |c| p(2.0 * cur.x - c.x, 2.0 * cur.y - c.y));
                let (c2, b) = (pt(&mut lx)?, pt(&mut lx)?);
                segs.push(Seg::C(c1, c2, b));
                cur = b;
                nc2 = Some(c2);
            }
            b'Q' | b'T' => {
                let q = if cmd.eq_ignore_ascii_case(&b'Q') {
                    pt(&mut lx)?
                } else {
                    last_q.map_or(cur, |c| p(2.0 * cur.x - c.x, 2.0 * cur.y - c.y))
                };
                let b = pt(&mut lx)?;
                let c1 = p(cur.x + 2.0 / 3.0 * (q.x - cur.x), cur.y + 2.0 / 3.0 * (q.y - cur.y));
                let c2 = p(b.x + 2.0 / 3.0 * (q.x - b.x), b.y + 2.0 / 3.0 * (q.y - b.y));
                segs.push(Seg::C(c1, c2, b));
                cur = b;
                nq = Some(q);
            }
            b'A' => {
                let (rx, ry, rot) = (lx.number()?, lx.number()?, lx.number()?);
                let (large, sweep) = (lx.flag()?, lx.flag()?);
                let b = pt(&mut lx)?;
                arc(&mut segs, cur, rx, ry, rot, large, sweep, b);
                cur = b;
            }
            b'Z' => {
                segs.push(Seg::Z);
                cur = start;
                // a number right after Z would be an error; the loop treats it as a repeat
                if lx.peek().is_some_and(|c| !c.is_ascii_alphabetic()) {
                    return None;
                }
            }
            _ => return None,
        }
        last_c2 = nc2;
        last_q = nq;
    }
    Some(segs)
}

/// SVG endpoint arc → cubic Béziers (SVG 1.1 F.6.5), at most a quarter turn each.
#[allow(clippy::too_many_arguments)]
fn arc(segs: &mut Vec<Seg>, a: P, rx: f32, ry: f32, rot_deg: f32, large: bool, sweep: bool, b: P) {
    if (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6 {
        return;
    }
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-6 || ry < 1e-6 {
        segs.push(Seg::L(b));
        return;
    }
    let phi = rot_deg.to_radians();
    let (sin, cos) = phi.sin_cos();
    let (dx2, dy2) = ((a.x - b.x) / 2.0, (a.y - b.y) / 2.0);
    let x1p = cos * dx2 + sin * dy2;
    let y1p = -sin * dx2 + cos * dy2;
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let l = lambda.sqrt();
        rx *= l;
        ry *= l;
    }
    let num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut coef = if den > 0.0 { (num / den).max(0.0).sqrt() } else { 0.0 };
    if large == sweep {
        coef = -coef;
    }
    let cxp = coef * rx * y1p / ry;
    let cyp = -coef * ry * x1p / rx;
    let cx = cos * cxp - sin * cyp + (a.x + b.x) / 2.0;
    let cy = sin * cxp + cos * cyp + (a.y + b.y) / 2.0;
    let ang = |ux: f32, uy: f32, vx: f32, vy: f32| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let (ux, uy) = ((x1p - cxp) / rx, (y1p - cyp) / ry);
    let (vx, vy) = ((-x1p - cxp) / rx, (-y1p - cyp) / ry);
    let theta1 = ang(1.0, 0.0, ux, uy);
    let mut dtheta = ang(ux, uy, vx, vy);
    let tau = std::f32::consts::TAU;
    if !sweep && dtheta > 0.0 {
        dtheta -= tau;
    } else if sweep && dtheta < 0.0 {
        dtheta += tau;
    }
    let count = (dtheta.abs() / (std::f32::consts::FRAC_PI_2 + 1e-3)).ceil().max(1.0) as usize;
    let d = dtheta / count as f32;
    let alpha = 4.0 / 3.0 * (d / 4.0).tan();
    let point = |t: f32| {
        let (st, ct) = t.sin_cos();
        p(cx + rx * ct * cos - ry * st * sin, cy + rx * ct * sin + ry * st * cos)
    };
    let deriv = |t: f32| {
        let (st, ct) = t.sin_cos();
        p(-rx * st * cos - ry * ct * sin, -rx * st * sin + ry * ct * cos)
    };
    for i in 0..count {
        let t1 = theta1 + d * i as f32;
        let t2 = t1 + d;
        let (p1, p2) = (point(t1), point(t2));
        let (d1, d2) = (deriv(t1), deriv(t2));
        let end = if i + 1 == count { b } else { p2 };
        segs.push(Seg::C(p(p1.x + alpha * d1.x, p1.y + alpha * d1.y), p(p2.x - alpha * d2.x, p2.y - alpha * d2.y), end));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"##;

    fn glyph(body: &str) -> String {
        format!("{ROOT}{body}</svg>")
    }

    /// The numbers of path data, commands dropped.
    fn path_numbers(d: &str) -> Vec<f32> {
        numbers(&d.replace(|c: char| c.is_ascii_alphabetic(), " "))
    }

    fn parse_out(svg: &str) -> Vec<(String, Attrs)> {
        tags(svg).unwrap().1
    }

    #[test]
    fn every_asset_hints_at_every_size() {
        for path in crate::Assets::iter().filter(|p| p.starts_with("icons/")) {
            let data = crate::Assets::get(&path).unwrap().data;
            let src = std::str::from_utf8(&data).unwrap();
            for n in [10, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 26, 28, 32, 38, 44] {
                let out = hint(src, n).unwrap_or_else(|| panic!("{path} does not hint"));
                let (root, kids) = tags(&out).unwrap();
                assert_eq!(attr(&root, "viewBox"), Some(format!("0 0 {n} {n}").as_str()));
                let (_, src_kids) = tags(src).unwrap();
                assert_eq!(kids.len(), src_kids.len(), "{path} @ {n}: element count");
                assert!(!out.contains("NaN") && !out.contains("inf"), "{path} @ {n}: {out}");
            }
        }
    }

    #[test]
    fn vertical_stroke_lands_on_a_pixel_centre() {
        // x = 9 on the 24 grid is 7.125 px at 19 px; a 1.27 px stroke is centred on 7.5
        let out = hint(&glyph(r#"<line x1="9" y1="4" x2="9" y2="20"/>"#), 19).unwrap();
        let d = parse_out(&out);
        let dd = attr(&d[0].1, "d").unwrap();
        let v = path_numbers(dd);
        assert_eq!(v[0], 7.5, "{dd}");
        assert_eq!(v[2], 7.5, "{dd}");
    }

    #[test]
    fn filled_edges_land_on_pixel_edges() {
        let out = hint(&glyph(r##"<rect x="4.5" y="9.5" width="10" height="5" fill="#000" stroke="none"/>"##), 19).unwrap();
        let d = parse_out(&out);
        for k in ["x", "y", "width", "height"] {
            let v: f32 = attr(&d[0].1, k).unwrap().parse().unwrap();
            assert_eq!(v.fract(), 0.0, "{k} = {v}");
        }
    }

    #[test]
    fn symmetric_glyph_stays_symmetric() {
        for n in 10..40 {
            let out = hint(&glyph(r#"<circle cx="12" cy="12" r="9"/><rect x="6" y="6" width="12" height="12"/>"#), n).unwrap();
            let d = parse_out(&out);
            let num = |i: usize, k: &str| attr(&d[i].1, k).unwrap().parse::<f32>().unwrap();
            let nf = n as f32;
            assert!((num(0, "cx") - nf / 2.0).abs() < 1e-3, "n {n}: {out}");
            let (x, w) = (num(1, "x"), num(1, "width"));
            assert!((x + w / 2.0 - nf / 2.0).abs() < 1e-3, "n {n}: {out}");
        }
    }

    #[test]
    fn thin_strokes_are_one_device_pixel() {
        let out = hint(&glyph(r#"<line x1="4" y1="12" x2="20" y2="12"/>"#), 12).unwrap();
        let d = parse_out(&out);
        assert_eq!(attr(&d[0].1, "stroke-width"), Some("1"));
        let out = hint(&glyph(r#"<line x1="4" y1="12" x2="20" y2="12"/>"#), 38).unwrap();
        assert_eq!(attr(&parse_out(&out)[0].1, "stroke-width"), Some("2.533"));
    }

    #[test]
    fn close_strokes_do_not_merge() {
        // two parallel lines 1 unit apart (7.05 and 7.84 px at 19 px): nearest-pixel snapping
        // would put both on the centre 7.5
        let out = hint(&glyph(r#"<path d="M4 8.9H20M4 9.9H20"/>"#), 19).unwrap();
        let v = path_numbers(attr(&parse_out(&out)[0].1, "d").unwrap());
        assert!((v[5] - v[1] - 1.0).abs() < 1e-3, "{v:?}");
    }

    #[test]
    fn arcs_become_cubics_through_their_extremes() {
        let out = hint(&glyph(r#"<path d="M12 3a9 9 0 1 1-9 9"/>"#), 24).unwrap();
        let dd = attr(&parse_out(&out)[0].1, "d").unwrap().to_string();
        assert!(dd.starts_with("M12 3.5"), "{dd}");
        assert_eq!(dd.matches('C').count(), 3, "{dd}");
        assert!(dd.ends_with("3.5 12"), "{dd}");
    }

    #[test]
    fn path_lexer() {
        assert_eq!(numbers("1.5.5-2e1,3"), vec![1.5, 0.5, -20.0, 3.0]);
        let segs = parse_path("m1 1 2 0h1v1z").unwrap();
        assert!(matches!(segs[1], Seg::L(P { x: 3.0, y: 1.0 })));
        assert!(matches!(segs[3], Seg::L(P { x: 4.0, y: 2.0 })));
        // compact arc flags
        assert!(parse_path("M0 0a1 1 0 011 1").is_some());
        assert!(parse_path("x").is_none());
    }
}
