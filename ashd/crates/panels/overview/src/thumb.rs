//! Schematic window thumbnails ("each window is drawn as a schematic of its app, no text
//! needed"): a few flat shapes per app kind — a terminal's prompt lines, a browser's tab bar
//! and hero block, a chat's bubbles — seeded by the window id so a window keeps its picture.
//! No screenshots: the overview shows every window at once and must open instantly.
//!
//! [`shapes`] is plain data (tested); [`thumbnail`] paints it in theme colours: layer `a`
//! panels (between `surface-2` and `line`), `b` text lines (`line` toward `fg-muted`), `c`
//! headings (`fg` at 70 %), `d` accents (`accent` at 85 %) and an accent stroke (graphs).

use gpui::{
    App, Bounds, Hsla, IntoElement, PathBuilder, Pixels, Styled as _, Window, canvas, fill, point, px, size,
};
use ashd_ui::{Theme, alpha, mix};

/// What a window is drawn as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Term,
    Code,
    Btop,
    Web,
    Dash,
    Doc,
    Fm,
    Chat,
    Mail,
    Video,
    Music,
    Assistant,
    Image,
}

/// The kind for a window's app id and title (case-insensitive substrings; the title refines
/// terminals and browsers: `nvim` in a terminal is code, `btop` a monitor, `grafana` a
/// dashboard).
pub fn kind_for(app_id: &str, title: &str) -> Kind {
    let id = app_id.to_ascii_lowercase();
    let title = title.to_ascii_lowercase();
    let any = |hay: &str, keys: &[&str]| keys.iter().any(|k| hay.contains(k));
    let word = |keys: &[&str]| {
        title
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| keys.contains(&w))
    };
    if any(&id, &["btop", "htop", "monitor", "missioncenter", "resources"]) {
        return Kind::Btop;
    }
    if any(&id, &["kitty", "foot", "alacritty", "wezterm", "ghostty", "terminal", "konsole", "xterm"]) {
        return if word(&["btop", "htop", "top", "glances", "nvtop"]) {
            Kind::Btop
        } else if word(&["nvim", "vim", "vi", "hx", "helix", "emacs", "nano", "micro"]) {
            Kind::Code
        } else {
            Kind::Term
        };
    }
    if any(&id, &["code", "codium", "zed", "jetbrains", "idea", "neovide", "emacs"]) {
        return Kind::Code;
    }
    if any(&id, &["zen", "firefox", "chrom", "brave", "browser", "librewolf", "vivaldi", "qutebrowser", "epiphany"]) {
        return if any(&title, &["grafana", "dashboard", "prometheus", "kibana"]) { Kind::Dash } else { Kind::Web };
    }
    if any(&id, &["claude", "chatgpt", "assistant", "jcode"]) {
        return Kind::Assistant;
    }
    if any(&id, &["discord", "vesktop", "telegram", "ayugram", "slack", "element", "signal", "matrix", "chat"]) {
        return Kind::Chat;
    }
    if any(&id, &["thunderbird", "mail", "geary", "evolution", "betterbird"]) {
        return Kind::Mail;
    }
    if any(&id, &["mpv", "vlc", "celluloid", "totem", "video", "haruna", "obsproject"]) {
        return Kind::Video;
    }
    if any(&id, &["spotify", "music", "rhythmbox", "amberol", "lollypop", "strawberry"]) {
        return Kind::Music;
    }
    if any(&id, &["fm", "nautilus", "thunar", "dolphin", "yazi", "nemo", "pcmanfm", "files"]) {
        return Kind::Fm;
    }
    if any(&id, &["imv", "feh", "loupe", "eog", "gimp", "krita", "inkscape", "image", "gthumb", "swayimg"]) {
        return Kind::Image;
    }
    Kind::Doc
}

/// One flat shape, in thumbnail px.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Rect { x: f32, y: f32, w: f32, h: f32 },
    Poly(Vec<(f32, f32)>),
    Circle { cx: f32, cy: f32, r: f32 },
}

/// The four fill layers and the accent stroke of one thumbnail.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thumb {
    pub a: Vec<Shape>,
    pub b: Vec<Shape>,
    pub c: Vec<Shape>,
    pub d: Vec<Shape>,
    pub stroke: Vec<(f32, f32)>,
}

#[derive(Clone, Copy)]
enum Layer {
    A,
    B,
    C,
    D,
}

impl Thumb {
    fn layer(&mut self, l: Layer) -> &mut Vec<Shape> {
        match l {
            Layer::A => &mut self.a,
            Layer::B => &mut self.b,
            Layer::C => &mut self.c,
            Layer::D => &mut self.d,
        }
    }

    fn rect(&mut self, l: Layer, x: f32, y: f32, w: f32, h: f32) {
        if w > 0.5 && h > 0.5 {
            self.layer(l).push(Shape::Rect { x, y, w, h });
        }
    }

    pub fn len(&self) -> usize {
        self.a.len() + self.b.len() + self.c.len() + self.d.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// FNV-1a of the seed, then a xorshift-multiply stream in `0..1` (three decimals), so a window
/// keeps its picture across frames and opens.
struct Rng(u32);

impl Rng {
    fn new(seed: u64) -> Self {
        let mut h: u32 = 2166136261;
        for b in seed.to_string().bytes() {
            h = (h ^ b as u32).wrapping_mul(16777619);
        }
        Self(h)
    }

    fn next(&mut self) -> f32 {
        self.0 = (self.0 ^ (self.0 >> 13)).wrapping_mul(1274126177);
        (self.0 % 1000) as f32 / 1000.0
    }
}

/// The shapes of a `w × h` thumbnail of a `kind` window with id `seed`.
pub fn shapes(kind: Kind, seed: u64, w: f32, h: f32) -> Thumb {
    let mut t = Thumb::default();
    if w < 4.0 || h < 4.0 {
        return t;
    }
    let mut r = Rng::new(seed);
    let p = (w * 0.04).clamp(3.0, 8.0);
    let lh = (h * 0.035).clamp(2.0, 4.0);
    let gap = (h * 0.085).clamp(4.0, 9.0);
    // text lines: n lines of random width from `x, y`; the indices in `acc` are accents
    let lines = |t: &mut Thumb, r: &mut Rng, x: f32, y: f32, lw: f32, n: usize, layer: Layer, acc: &[usize]| {
        for i in 0..n {
            let yy = y + i as f32 * gap;
            if yy + lh >= h - p {
                break;
            }
            let ww = lw * (0.35 + 0.6 * r.next());
            t.rect(if acc.contains(&i) { Layer::D } else { layer }, x, yy, ww, lh);
        }
    };
    use Layer::{A, B, C, D};
    match kind {
        Kind::Term => {
            let mut i = 0;
            while i as f32 * gap + p + lh < h - p {
                let y = p + i as f32 * gap;
                if i % 4 == 0 {
                    t.rect(D, p, y, w * 0.08, lh);
                    let rw = w * (0.2 + 0.3 * r.next());
                    t.rect(B, p + w * 0.1, y, rw, lh);
                } else {
                    let rw = w * (0.3 + 0.55 * r.next());
                    t.rect(B, p, y, rw, lh);
                }
                i += 1;
            }
            let yl = p + ((h - 2.0 * p) / gap - 1.0).floor().max(0.0) * gap;
            t.rect(C, p + w * 0.1, yl, lh * 1.6, lh * 1.8);
        }
        Kind::Code => {
            let g = (w * 0.07).max(6.0);
            t.rect(A, 0.0, 0.0, g, h);
            t.rect(A, 0.0, h - lh * 2.4, w, lh * 2.4);
            t.rect(D, 0.0, h - lh * 2.4, w * 0.12, lh * 2.4);
            let mut i = 0;
            while p + i as f32 * gap + lh < h - lh * 3.0 {
                let y = p + i as f32 * gap;
                let ind = (if r.next() < 0.5 {
                    0.0
                } else if r.next() < 0.6 {
                    1.0
                } else {
                    2.0
                }) * w
                    * 0.05;
                t.rect(A, g * 0.25, y, g * 0.5, lh);
                let w1 = w * (0.08 + 0.1 * r.next());
                t.rect(D, g + p + ind, y, w1, lh);
                let w2 = w * (0.15 + 0.4 * r.next());
                t.rect(B, g + p + ind + w1 + 3.0, y, w2, lh);
                i += 1;
            }
        }
        Kind::Btop => {
            let mid = h * 0.52;
            t.rect(A, p, p, w - 2.0 * p, 1.0);
            t.rect(A, p, mid, w - 2.0 * p, 1.0);
            let n = 22;
            for i in 0..=n {
                let x = p + i as f32 / n as f32 * (w - 2.0 * p);
                let y = mid - 3.0 - (mid - p - 6.0) * (0.2 + 0.7 * (i as f32 * 0.7 + r.next() * 0.6).sin().abs());
                t.stroke.push((x, y));
            }
            lines(&mut t, &mut r, p, mid + gap, w - 2.0 * p, 6, B, &[]);
        }
        Kind::Web | Kind::Dash => {
            let tb = (h * 0.1).max(5.0);
            t.rect(A, 0.0, 0.0, w, tb);
            t.rect(C, p, tb * 0.3, w * 0.18, tb * 0.5);
            t.rect(A, p, tb + 3.0, w - 2.0 * p, (tb * 0.6).max(3.0));
            if kind == Kind::Dash {
                let y0 = tb * 2.0 + 6.0;
                let cw = (w - 3.0 * p) / 2.0;
                let ch = (h - y0 - 2.0 * p) / 2.0;
                for (i, j) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                    t.rect(A, p + i * (cw + p), y0 + j * (ch + p), cw, ch);
                }
                for i in 0..=12 {
                    let x = p + 3.0 + i as f32 / 12.0 * (cw - 6.0);
                    let y = y0 + ch - 4.0 - (ch - 8.0) * (i as f32 * 0.9 + r.next()).sin().abs();
                    t.stroke.push((x, y));
                }
            } else {
                let y0 = tb * 2.0 + 8.0;
                t.rect(C, p, y0, w * 0.45, lh * 1.8);
                lines(&mut t, &mut r, p, y0 + gap * 1.3, w * 0.55, 5, B, &[]);
                t.rect(A, w * 0.64, y0, w * 0.36 - p, (h - y0 - p).min(h * 0.42));
            }
        }
        Kind::Doc => {
            let sw = w * 0.24;
            t.rect(A, 0.0, 0.0, sw, h);
            lines(&mut t, &mut r, p * 0.7, p, sw - p * 1.4, 9, B, &[]);
            t.rect(C, sw + p * 1.5, p, w * 0.3, lh * 1.8);
            lines(&mut t, &mut r, sw + p * 1.5, p + gap * 1.4, w - sw - 3.0 * p, 9, B, &[3]);
        }
        Kind::Fm => {
            let sw = w * 0.24;
            t.rect(A, 0.0, 0.0, sw, h);
            lines(&mut t, &mut r, p * 0.7, p, sw - p * 1.4, 8, B, &[1]);
            let cell = (w * 0.11).clamp(10.0, 26.0);
            let mut k = 0;
            let mut y = p;
            while y + cell < h - p {
                let mut x = sw + p;
                while x + cell < w - p {
                    t.rect(if k == 2 { D } else { A }, x, y, cell, cell * 0.72);
                    k += 1;
                    x += cell + p;
                }
                y += cell + p;
            }
        }
        Kind::Chat => {
            let sw = w * 0.28;
            t.rect(A, 0.0, 0.0, sw, h);
            let mut i = 0;
            while p + i as f32 * gap * 1.6 + 6.0 < h - p {
                let y = p + i as f32 * gap * 1.6;
                t.rect(B, p * 0.7, y, gap * 0.9, gap * 0.9);
                t.rect(B, p * 0.7 + gap * 1.2, y + 1.0, sw * 0.45, lh);
                i += 1;
            }
            let bx = sw + p;
            let mut y = p;
            let mut k = 0;
            while y + gap * 1.4 < h - gap * 2.0 {
                let mine = k % 3 == 1;
                let bw = (w - sw - 3.0 * p) * (0.35 + 0.35 * r.next());
                let bh = gap * (1.1 + if r.next() < 0.4 { 1.0 } else { 0.0 });
                t.rect(if mine { D } else { A }, if mine { w - p - bw } else { bx }, y, bw, bh);
                y += bh + gap * 0.6;
                k += 1;
            }
            t.rect(A, bx, h - gap * 1.4, w - sw - 2.0 * p, gap);
        }
        Kind::Mail => {
            let lw = w * 0.4;
            let mut i = 0;
            while p + i as f32 * gap * 1.7 + lh * 2.0 + 2.0 + (lh * 0.7).max(1.5) < h - p {
                let y = p + i as f32 * gap * 1.7;
                if i < 3 {
                    t.rect(D, p, y + 1.0, lh, lh);
                }
                let rw = lw * (0.4 + 0.4 * r.next());
                t.rect(if i < 3 { C } else { B }, p + lh * 2.0, y, rw, lh);
                t.rect(A, p + lh * 2.0, y + lh + 2.0, lw * 0.6, (lh * 0.7).max(1.5));
                i += 1;
            }
            t.rect(A, lw + p, 0.0, 1.0, h);
            t.rect(C, lw + 2.0 * p, p, w * 0.3, lh * 1.6);
            lines(&mut t, &mut r, lw + 2.0 * p, p + gap * 1.5, w - lw - 3.0 * p, 8, B, &[]);
        }
        Kind::Video => {
            t.rect(A, 0.0, 0.0, w, h);
            let s2 = w.min(h) * 0.22;
            let (cx, cy) = (w / 2.0, h / 2.0 - lh);
            t.c.push(Shape::Poly(vec![(cx - s2 * 0.4, cy - s2 * 0.5), (cx + s2 * 0.55, cy), (cx - s2 * 0.4, cy + s2 * 0.5)]));
            t.rect(B, p, h - p - lh, w - 2.0 * p, lh);
            t.rect(D, p, h - p - lh, (w - 2.0 * p) * 0.38, lh);
        }
        Kind::Music => {
            let al = (h - 2.0 * p - gap).min(w * 0.32);
            t.rect(A, p, p, al, al);
            t.rect(D, p + al * 0.3, p + al * 0.3, al * 0.4, al * 0.4);
            t.rect(C, p * 2.0 + al, p, w * 0.3, lh * 1.8);
            lines(&mut t, &mut r, p * 2.0 + al, p + gap * 1.5, w - al - 3.0 * p, 8, B, &[2]);
            t.rect(B, p, h - p - lh, w - 2.0 * p, lh);
            t.rect(D, p, h - p - lh, (w - 2.0 * p) * 0.55, lh);
        }
        Kind::Assistant => {
            let mut y = p;
            let mut k = 0;
            while y + gap * 3.0 < h - gap * 2.4 {
                if k % 2 == 0 {
                    let bw = w * 0.4;
                    t.rect(A, w - p - bw, y, bw, gap * 1.2);
                    y += gap * 1.8;
                } else {
                    t.rect(D, p, y, lh * 1.6, lh * 1.6);
                    for i in 0..3 {
                        let rw = (w - 3.0 * p) * (0.5 + 0.4 * r.next());
                        t.rect(B, p + lh * 3.0, y + i as f32 * gap, rw, lh);
                    }
                    y += gap * 3.6;
                }
                k += 1;
            }
            t.rect(A, p, h - gap * 2.0, w - 2.0 * p, gap * 1.4);
            t.rect(D, w - p - gap * 1.4, h - gap * 2.0, gap * 1.4, gap * 1.4);
        }
        Kind::Image => {
            t.rect(A, 0.0, 0.0, w, h);
            let by = h * (0.55 + 0.15 * r.next());
            t.b.push(Shape::Poly(vec![
                (0.0, h),
                (0.0, by + h * 0.15),
                (w * 0.3, by - h * 0.1),
                (w * 0.55, by + h * 0.1),
                (w * 0.75, by - h * 0.22),
                (w, by + h * 0.05),
                (w, h),
            ]));
            let rs = w.min(h) * 0.09;
            let sx = w * (0.15 + 0.6 * r.next());
            t.d.push(Shape::Circle { cx: sx, cy: h * 0.25, r: rs });
        }
    }
    t
}

/// The colours of the layers in theme `t`: `(a, b, c, d, stroke)`.
pub fn colors(t: &Theme) -> [Hsla; 5] {
    [
        mix(t.surface_2, t.line, 0.7),
        mix(t.line, t.fg_muted, 0.2),
        alpha(t.fg, 0.7),
        alpha(t.accent, 0.85),
        t.accent,
    ]
}

/// A `w × h` element painting the schematic of a `kind` window `seed` (absolute, top-left of its
/// parent; clip it with the parent's `overflow_hidden`).
pub fn thumbnail(kind: Kind, seed: u64, w: f32, h: f32, cx: &App) -> impl IntoElement {
    let pal = colors(ashd_ui::theme(cx));
    let th = shapes(kind, seed, w, h);
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window: &mut Window, _| paint(&th, &pal, bounds, window),
    )
    .absolute()
    .left_0()
    .top_0()
    .w(px(w))
    .h(px(h))
}

fn paint(th: &Thumb, pal: &[Hsla; 5], bounds: Bounds<Pixels>, window: &mut Window) {
    let o = bounds.origin;
    let at = |x: f32, y: f32| point(o.x + px(x), o.y + px(y));
    for (layer, color) in [(&th.a, pal[0]), (&th.b, pal[1]), (&th.c, pal[2]), (&th.d, pal[3])] {
        for s in layer {
            match s {
                Shape::Rect { x, y, w, h } => {
                    window.paint_quad(fill(Bounds { origin: at(*x, *y), size: size(px(*w), px(*h)) }, color));
                }
                Shape::Circle { cx, cy, r } => {
                    let b = Bounds { origin: at(cx - r, cy - r), size: size(px(r * 2.0), px(r * 2.0)) };
                    window.paint_quad(fill(b, color).corner_radii(px(*r)));
                }
                Shape::Poly(pts) => {
                    let mut pb = PathBuilder::fill();
                    for (i, (x, y)) in pts.iter().enumerate() {
                        if i == 0 { pb.move_to(at(*x, *y)) } else { pb.line_to(at(*x, *y)) }
                    }
                    pb.close();
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, color);
                    }
                }
            }
        }
    }
    if th.stroke.len() > 1 {
        let mut pb = PathBuilder::stroke(px(1.3));
        for (i, (x, y)) in th.stroke.iter().enumerate() {
            if i == 0 { pb.move_to(at(*x, *y)) } else { pb.line_to(at(*x, *y)) }
        }
        if let Ok(path) = pb.build() {
            window.paint_path(path, pal[4]);
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn kinds_from_app_and_title() {
        assert_eq!(kind_for("kitty", "~/dots — zsh"), Kind::Term);
        assert_eq!(kind_for("kitty", "nvim config.kdl"), Kind::Code);
        assert_eq!(kind_for("kitty", "btop"), Kind::Btop);
        assert_eq!(kind_for("kitty", "ssh nas — htop"), Kind::Btop);
        assert_eq!(kind_for("zen-twilight", "grafana · home"), Kind::Dash);
        assert_eq!(kind_for("zen-twilight", "docs.rs — smithay"), Kind::Web);
        assert_eq!(kind_for("obsidian", "vault"), Kind::Doc);
        assert_eq!(kind_for("ashd-fm", "~/dots"), Kind::Fm);
        assert_eq!(kind_for("vesktop", "#general"), Kind::Chat);
        assert_eq!(kind_for("com.ayugram.desktop", "#rice"), Kind::Chat);
        assert_eq!(kind_for("org.mozilla.Thunderbird", "Inbox"), Kind::Mail);
        assert_eq!(kind_for("mpv", "lecture.webm"), Kind::Video);
        assert_eq!(kind_for("spotify", "Discover Weekly"), Kind::Music);
        assert_eq!(kind_for("Claude", "minimap math"), Kind::Assistant);
        assert_eq!(kind_for("imv", "ref-01.png"), Kind::Image);
        assert_eq!(kind_for("", ""), Kind::Doc);
    }

    #[test]
    fn shapes_are_deterministic_and_inside() {
        for kind in [
            Kind::Term,
            Kind::Code,
            Kind::Btop,
            Kind::Web,
            Kind::Dash,
            Kind::Doc,
            Kind::Fm,
            Kind::Chat,
            Kind::Mail,
            Kind::Video,
            Kind::Music,
            Kind::Assistant,
            Kind::Image,
        ] {
            for (w, h) in [(180.0, 84.0), (90.0, 40.0), (300.0, 200.0)] {
                let a = shapes(kind, 42, w, h);
                assert_eq!(a, shapes(kind, 42, w, h), "{kind:?} is stable");
                assert!(!a.is_empty(), "{kind:?} {w}x{h} draws something");
                for s in a.a.iter().chain(&a.b).chain(&a.c).chain(&a.d) {
                    if let Shape::Rect { x, y, w: rw, h: rh } = s {
                        assert!(*x >= -0.01 && *y >= -0.01 && x + rw <= w + 0.01 && y + rh <= h + 0.01, "{kind:?} {s:?} in {w}x{h}");
                    }
                }
            }
        }
        assert_ne!(shapes(Kind::Term, 1, 180.0, 84.0), shapes(Kind::Term, 2, 180.0, 84.0), "the id seeds the picture");
        assert!(shapes(Kind::Web, 1, 3.0, 80.0).is_empty(), "too small to draw");
        assert_eq!(shapes(Kind::Btop, 7, 200.0, 100.0).stroke.len(), 23);
    }
}
