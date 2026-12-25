//! Greeter drawing: the boards "Login screen (greetd) · Lumen" and "Face unlock in greetd ·
//! Lumen" (`docs/design/pages/lumen-login.html`, `lumen-login-face.html`). One centred
//! column (clock, avatar, name, field, message, session) that keeps its place in every
//! state, the keyboard layout and the IR lamp top right, the host bottom left, the power
//! buttons bottom right. The lock screen has its own look (`draw.rs`).
//!
//! Coordinates are the boards' CSS px, vertically measured from the middle of the screen.

use std::time::Instant;

use ashd_gfx::{
    Painter, Text,
    icon::Icon,
    text::{Generic, font_stack},
    vello,
};
use ashd_tokens::{Rgba, Tokens, tokens};

use crate::{
    Button, GreeterUi, Phase, PromptKind,
    draw::Ctx,
    greeter::{Focus, UiHits},
    greeter_face::{FaceState, Glyph},
    layout::fit_height,
};

/// Column: width of the field, tops relative to the middle of the screen.
const COL_W: f64 = 380.0;
const CLOCK_Y: f64 = -230.0;
const DATE_Y: f64 = -144.0;
const AVATAR_Y: f64 = -60.0;
const NAME_Y: f64 = 26.0;
const FIELD_Y: f64 = 71.0;
const PRISM_Y: f64 = FIELD_Y + FIELD_H;
const STATUS_Y: f64 = 136.0;
const SESSION_Y: f64 = 180.0;

const AVATAR: f64 = 72.0;
/// Arms of the open frame at each corner (dash 28.4, gap 42.6 on a side of 71).
const ARM: f64 = 14.2;
const GLYPH: f64 = 60.0;
const GLYPH_IN: f64 = 6.0;
const SCAN_TRAVEL: f64 = 27.0;
const FIELD_H: f64 = 48.0;
const FIELD_PAD: f64 = 16.0;
/// Arrow button, its left border included.
const SUBMIT_W: f64 = 46.0;
const ARROW: f64 = 18.0;
const CARET_H: f64 = 18.0;
const SESSION_H: f64 = 34.0;
const SESSION_PAD: f64 = 12.0;
const EDGE: f64 = 36.0;
const TOP: f64 = 28.0;
const HOST_BOTTOM: f64 = 32.0;
const BUTTON: f64 = 46.0;
const BUTTON_GAP: f64 = 6.0;
const BUTTON_BOTTOM: f64 = 26.0;
const BUTTON_ICON: f64 = 18.0;
/// The field once the face was recognised.
const FIELD_DONE_ALPHA: f32 = 0.35;

pub(crate) struct GreeterIcons {
    arrow: Icon,
    suspend: Icon,
    reboot: Icon,
    power_off: Icon,
    face: Icon,
    check: Icon,
}

impl GreeterIcons {
    pub fn load() -> Self {
        let icon = |name: &str, view: u32, width: &str, d: &str| {
            let svg = format!(r##"<svg viewBox="0 0 {view} {view}" fill="none" stroke="#000" stroke-width="{width}"><path d="{d}"/></svg>"##);
            Icon::embedded(name, &svg)
        };
        Self {
            arrow: icon("arrow", 24, "1.8", "M5 12h13M13 6l6 6-6 6"),
            suspend: icon("suspend", 24, "1.6", "M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5z"),
            reboot: icon("reboot", 24, "1.6", "M20 12a8 8 0 1 1-2.4-5.7M20 4v5h-5"),
            power_off: icon("power", 24, "1.6", "M12 3v9M6.3 6.3a8 8 0 1 0 11.4 0"),
            face: icon("face", 48, "1.5", "M18 19v3M30 19v3M24 21v7h-2M18 33c3.5 3 8.5 3 12 0"),
            check: icon("check", 48, "1.5", "M15 24.5l6.5 6.5L34 18"),
        }
    }
}

/// The board's colours by role.
struct Palette {
    bg: Rgba,
    box_bg: Rgba,
    button_bg: Rgba,
    /// Quiet borders (session, power buttons).
    line: Rgba,
    /// Borders of the avatar and the resting field.
    line_strong: Rgba,
    /// Border of the field in use.
    focus: Rgba,
    fg: Rgba,
    muted: Rgba,
    dim: Rgba,
    accent: Rgba,
    on_accent: Rgba,
    prism: Vec<Rgba>,
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let ch = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Rgba { r: ch(a.r, b.r), g: ch(a.g, b.g), b: ch(a.b, b.b), a: 0xFF }
}

impl Palette {
    fn of(t: &Tokens) -> Self {
        let c = &t.colors;
        Self {
            bg: c.bg,
            box_bg: c.surface,
            button_bg: c.surface_2,
            line: c.line,
            line_strong: c.frame,
            focus: mix(c.bg, c.syn_comment, 0.678),
            fg: c.fg,
            muted: c.fg_muted,
            dim: c.syn_comment,
            accent: c.accent,
            on_accent: c.on_accent,
            prism: t.prism.map_or_else(|| vec![c.accent], |p| p.to_vec()),
        }
    }
}

fn faded(c: Rgba, a: f32) -> Rgba {
    c.with_alpha(c.alpha() * a)
}

/// The one message line under the field; `true` = bright.
fn status(g: &GreeterUi, now: Instant) -> Option<(String, bool)> {
    let ui = &g.lock;
    if let Some(b) = ui.armed(now) {
        return Some((b.confirm_label().into(), true));
    }
    if let Some(e) = ui.error_text(now) {
        return Some((e, true));
    }
    if matches!(ui.phase, Phase::Checking | Phase::Unlocked) {
        return Some(("Signing in…".into(), false));
    }
    if let Some(i) = &ui.info {
        return Some((i.clone(), false));
    }
    let caps = || ("Caps Lock is on".to_string(), false);
    if ui.caps_lock && !g.held() && g.shown_len() > 0 {
        return Some(caps());
    }
    match g.face() {
        FaceState::Scanning if g.held() => Some(("Password goes in after the scan".into(), true)),
        FaceState::Scanning => Some(("Looking for you…".into(), true)),
        FaceState::Missed => Some(("Didn’t recognize you".into(), true)),
        FaceState::Waiting => Some(("Press any key to sign in".into(), true)),
        FaceState::Unavailable(r) => Some((r.text().into(), true)),
        FaceState::Off | FaceState::Recognized => ui.caps_lock.then(caps),
    }
}

pub(crate) fn draw(g: &mut GreeterUi, scene: &mut vello::Scene, text: &mut Text, size: (f64, f64), scale: f64, now: Instant) {
    let t = tokens(g.lock.theme);
    let c = Palette::of(t);
    let k = fit_height(size);
    let (dw, dh) = (size.0 / k, size.1 / k);
    let s = scale * k;
    let mut p = Painter::new(scene, s);
    let mut cx = Ctx {
        text,
        scale: s,
        sans: font_stack(&t.fonts.sans, Generic::Sans),
        mono: font_stack(&t.fonts.mono, Generic::Mono),
    };

    p.fill_rect(0.0, 0.0, dw, dh, c.bg);
    let mut hits = None;
    let mut buttons = Vec::new();
    p.with_alpha(g.lock.content_alpha(now), dw, dh, |p| {
        corners(g, p, &mut cx, &c, dw, dh, now);
        hits = Some(column(g, p, &mut cx, &c, dw, dh, now));
        buttons = power(g, p, &c, dw, dh, now);
    });
    let scaled = |r: [f64; 4]| r.map(|v| v * k);
    g.lock.set_hits(size, buttons.into_iter().map(|(b, r)| (b, scaled(r))).collect());
    if let Some(h) = hits {
        let h = UiHits {
            name: scaled(h.name),
            field: scaled(h.field),
            submit: scaled(h.submit),
            avatar: scaled(h.avatar),
            session: h.session.map(scaled),
        };
        g.set_ui_hits(size, h);
    }
}

/// Keyboard layout and IR lamp (top right), host (bottom left).
fn corners(g: &GreeterUi, p: &mut Painter<'_>, cx: &mut Ctx<'_>, c: &Palette, dw: f64, dh: f64, now: Instant) {
    let mut keys: Vec<&str> = g.lock.layout.as_deref().into_iter().collect();
    if g.lock.caps_lock {
        keys.push("CAPS");
    }
    let l = cx.layout(&keys.join(" · "), &cx.mono(13.0, c.muted));
    let mut right = dw - EDGE;
    p.text(&l, right - l.width(), TOP);
    if !keys.is_empty() {
        right -= l.width() + 20.0;
    }
    let lamp = g.face.lamp_alpha(now);
    if lamp > 0.0 {
        let l = cx.layout("IR", &cx.mono(13.0, faded(c.fg, lamp)));
        p.text(&l, right - l.width(), TOP);
        p.circle(right - l.width() - 8.0 - 3.0, TOP + l.height() / 2.0, 3.0, faded(c.accent, lamp));
    }
    let l = cx.layout(&g.lock.host, &cx.mono(13.0, c.dim));
    p.text(&l, EDGE, dh - HOST_BOTTOM - l.height());
}

fn column(g: &GreeterUi, p: &mut Painter<'_>, cx: &mut Ctx<'_>, c: &Palette, dw: f64, dh: f64, now: Instant) -> UiHits {
    let ui = &g.lock;
    let (mx, my) = (dw / 2.0, dh / 2.0);
    let x0 = mx - COL_W / 2.0;
    let caret_on = ui.phase != Phase::Checking && ui.phase != Phase::Unlocked && !g.is_fatal() && ui.caret_visible(now);

    // ── clock ────────────────────────────────────────────────────────────────
    let at = ui.wall_clock();
    let style = cx.sans(76.0, c.fg).weight(300.0).line_height(1.0).tracking_em(-0.03);
    let l = cx.layout(&at.format("%H:%M").to_string(), &style);
    p.text(&l, mx - l.width() / 2.0, my + CLOCK_Y);
    let l = cx.layout(&at.format("%A, %-d %B").to_string(), &cx.sans(15.0, c.muted));
    p.text(&l, mx - l.width() / 2.0, my + DATE_Y);

    // ── avatar + name ────────────────────────────────────────────────────────
    let (ax, ay) = (mx - AVATAR / 2.0, my + AVATAR_Y);
    avatar(g, p, cx, c, ax + g.face.shake_offset(now), ay, now);

    let typed = g.user();
    let shown = if typed.is_empty() { "Username" } else { typed };
    let l = cx.layout(shown, &cx.sans(17.0, if typed.is_empty() { c.dim } else { c.fg }).weight(500.0));
    let (name_w, name_h) = (l.width().min(COL_W), l.height());
    let (nx, ny) = (mx - name_w / 2.0, my + NAME_Y);
    if g.name_selected() {
        p.fill_rect(nx - 2.0, ny, name_w + 4.0, name_h, c.line_strong);
    }
    p.clipped(nx - 1.0, ny, name_w + 2.0, name_h, |p| p.text(&l, nx, ny));
    if g.focus() == Focus::Name && caret_on {
        let cx = if typed.is_empty() { nx - 4.0 } else { nx + name_w + 2.0 };
        p.vline(cx, ny + (name_h - CARET_H) / 2.0, CARET_H, 1.0, c.fg);
    }
    let name = [x0, ny - 4.0, COL_W, name_h + 8.0];

    // ── field ────────────────────────────────────────────────────────────────
    let fy = my + FIELD_Y;
    let mut submit = [0.0; 4];
    let dim = if g.face() == FaceState::Recognized { FIELD_DONE_ALPHA } else { 1.0 };
    p.with_alpha(dim, dw, dh, |p| submit = field(g, p, cx, c, x0 + ui.shake_offset(now), fy, caret_on));
    if ui.phase == Phase::Checking {
        p.fill_rect_gradient(x0, my + PRISM_Y, COL_W, 1.0, x0, x0 + COL_W, &c.prism);
    }

    // ── message ──────────────────────────────────────────────────────────────
    if let Some((msg, bright)) = status(g, now) {
        let l = cx.layout(&msg, &cx.sans(13.0, if bright { c.fg } else { c.muted }));
        p.text(&l, mx - l.width() / 2.0, my + STATUS_Y);
    }

    // ── session ──────────────────────────────────────────────────────────────
    let l = cx.layout(g.session_name(), &cx.sans(13.0, c.muted));
    let (mark_w, mark_h) = (6.5, 5.0);
    let w = 1.0 + SESSION_PAD + l.width() + 8.0 + mark_w + SESSION_PAD + 1.0;
    let (sx, sy) = (mx - w / 2.0, my + SESSION_Y);
    p.border(sx, sy, w, SESSION_H, 1.0, 0.0, c.line);
    p.text(&l, sx + 1.0 + SESSION_PAD, sy + (SESSION_H - l.height()) / 2.0);
    let (tx, ty) = (sx + w - 1.0 - SESSION_PAD - mark_w, sy + (SESSION_H - mark_h) / 2.0);
    p.fill_polygon(&[(tx, ty), (tx + mark_w, ty), (tx + mark_w / 2.0, ty + mark_h)], c.dim);

    UiHits {
        name,
        field: [x0, fy, COL_W, FIELD_H],
        submit,
        avatar: [ax, ay, AVATAR, AVATAR],
        session: g.multiple_sessions().then_some([sx, sy, w, SESSION_H]),
    }
}

fn avatar(g: &GreeterUi, p: &mut Painter<'_>, cx: &mut Ctx<'_>, c: &Palette, x: f64, y: f64, now: Instant) {
    let f = &g.face;
    p.fill_rect(x, y, AVATAR, AVATAR, c.box_bg);

    // frame: from every corner `before` px back and `after` px on, clockwise; closed = whole
    let closed = f.frame_closed(now);
    let side = AVATAR - 1.0;
    let (before, after) = (ARM * (1.0 - closed), ARM + (side - ARM) * closed);
    let solid;
    let stops: &[Rgba] = match f.state() {
        FaceState::Recognized => &c.prism,
        s => {
            solid = [match s {
                FaceState::Scanning => c.fg,
                FaceState::Missed => c.dim,
                _ => c.line_strong,
            }];
            &solid
        }
    };
    let mut bar = |x0: f64, y0: f64, w: f64, h: f64| p.fill_rect_gradient(x0, y0, w, h, x, x + AVATAR, stops);
    let far = side; // the last px of the box
    for (start, len) in [(0.0, after), (side - before, before + 1.0)] {
        if len <= 0.0 {
            continue;
        }
        let len = len.min(AVATAR - start);
        bar(x + start, y, len, 1.0); // top, left to right
        bar(x + far, y + start, 1.0, len); // right, down
        bar(x + AVATAR - start - len, y + far, len, 1.0); // bottom, right to left
        bar(x, y + AVATAR - start - len, 1.0, len); // left, up
    }

    let letter = f.glyph_alpha(Glyph::Letter, now);
    if letter > 0.0 {
        let initial = g.user().trim().chars().next().map(|ch| ch.to_uppercase().to_string());
        let color = if initial.is_some() { c.fg } else { c.dim };
        let l = cx.layout(initial.as_deref().unwrap_or("?"), &cx.sans(28.0, faded(color, letter)));
        p.text(&l, x + (AVATAR - l.width()) / 2.0, y + (AVATAR - l.height()) / 2.0);
    }
    let face = f.glyph_alpha(Glyph::Face, now);
    if face > 0.0 {
        let color = if f.state() == FaceState::Missed { c.dim } else { c.fg };
        p.icon(&g.icons.face, x + GLYPH_IN, y + GLYPH_IN, GLYPH, faded(color, face));
    }
    let check = f.glyph_alpha(Glyph::Check, now);
    if check > 0.0 {
        p.icon(&g.icons.check, x + GLYPH_IN, y + GLYPH_IN, GLYPH, faded(c.accent, check));
    }
    if let Some(at) = f.scan_line(now) {
        let ly = y + AVATAR / 2.0 - 1.0 + at * SCAN_TRAVEL;
        p.fill_rect_gradient(x + GLYPH_IN, ly, GLYPH, 2.0, x + GLYPH_IN, x + GLYPH_IN + GLYPH, &c.prism);
    }
}

/// The prompt field; returns the rect of its arrow button.
fn field(g: &GreeterUi, p: &mut Painter<'_>, cx: &mut Ctx<'_>, c: &Palette, x: f64, y: f64, caret_on: bool) -> [f64; 4] {
    let active = g.focus() == Focus::Prompt && !g.is_fatal() && g.engaged();
    let border = if active { c.focus } else { c.line_strong };
    let n = g.shown_len();
    let cy = y + FIELD_H / 2.0;
    p.fill_rect(x, y, COL_W, FIELD_H, c.box_bg);

    let bx = x + COL_W - 1.0 - SUBMIT_W;
    let (fill, ink) = if n > 0 { (c.accent, c.on_accent) } else { (c.button_bg, c.dim) };
    p.fill_rect(bx, y, SUBMIT_W + 1.0, FIELD_H, fill);
    p.vline(bx, y, FIELD_H, 1.0, border);
    p.border(x, y, COL_W, FIELD_H, 1.0, 0.0, border);
    p.icon(&g.icons.arrow, bx + 1.0 + (SUBMIT_W - 1.0 - ARROW) / 2.0, cy - ARROW / 2.0, ARROW, ink);

    let ix = x + 1.0 + FIELD_PAD;
    let avail = bx - FIELD_PAD - ix;
    let mut caret_x = ix;
    if n == 0 {
        let l = cx.layout(&g.prompt_label(), &cx.sans(15.0, c.dim));
        // the caret stands before the placeholder
        let tx = if active { ix + 4.0 } else { ix };
        p.clipped(tx, y, avail, FIELD_H, |p| p.text(&l, tx, cy - l.height() / 2.0));
    } else {
        let checking = g.lock.phase == Phase::Checking;
        let l = if g.prompt_kind() == PromptKind::Visible && !checking {
            cx.layout(g.answer_text(), &cx.sans(15.0, c.fg))
        } else {
            cx.layout(&"•".repeat(n), &cx.sans(15.0, c.fg).tracking_em(0.2))
        };
        // long answers show their end, where the caret is
        let w = l.width();
        let tx = ix - (w + 3.0 - avail).max(0.0);
        if g.answer_selected() {
            p.fill_rect(ix, cy - l.height() / 2.0, w.min(avail), l.height(), c.line_strong);
        }
        p.clipped(ix, y, avail, FIELD_H, |p| p.text(&l, tx, cy - l.height() / 2.0));
        caret_x = tx + w + 2.0;
    }
    if active && caret_on {
        p.vline(caret_x, cy - CARET_H / 2.0, CARET_H, 1.0, c.fg);
    }
    [bx, y, SUBMIT_W + 1.0, FIELD_H]
}

fn power(g: &GreeterUi, p: &mut Painter<'_>, c: &Palette, dw: f64, dh: f64, now: Instant) -> Vec<(Button, [f64; 4])> {
    let ui = &g.lock;
    let buttons = ui.buttons();
    let armed = ui.armed(now);
    let y = dh - BUTTON_BOTTOM - BUTTON;
    let mut x = dw - EDGE - (buttons.len() as f64 * (BUTTON + BUTTON_GAP) - BUTTON_GAP);
    let mut hits = Vec::with_capacity(buttons.len());
    for b in buttons {
        let (hot, waiting) = (ui.hovered() == Some(b), armed == Some(b));
        if hot || waiting {
            p.fill_rect(x, y, BUTTON, BUTTON, c.button_bg);
        }
        p.border(x, y, BUTTON, BUTTON, 1.0, 0.0, if waiting { c.focus } else { c.line });
        let icon = match b {
            Button::Suspend => &g.icons.suspend,
            Button::Reboot => &g.icons.reboot,
            Button::PowerOff => &g.icons.power_off,
        };
        let pad = (BUTTON - BUTTON_ICON) / 2.0;
        p.icon(icon, x + pad, y + pad, BUTTON_ICON, if hot || waiting { c.fg } else { c.muted });
        hits.push((b, [x, y, BUTTON, BUTTON]));
        x += BUTTON + BUTTON_GAP;
    }
    hits
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ashd_tokens::ThemeName;

    use super::*;
    use crate::{GreeterAction, GreeterInput, GreetdEvent, LockPointer};

    fn ui() -> GreeterUi {
        GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], Some("user".into()))
    }

    fn line(g: &GreeterUi, now: Instant) -> Option<String> {
        status(g, now).map(|(s, _)| s)
    }

    #[test]
    fn lumen_gives_the_boards_colours() {
        let c = Palette::of(tokens(ThemeName::Lumen));
        let hex = [c.bg, c.box_bg, c.button_bg, c.line, c.line_strong, c.focus, c.fg, c.muted, c.dim, c.accent].map(Rgba::hex);
        assert_eq!(hex, ["#0A0A0A", "#111111", "#161616", "#222222", "#2E2E2E", "#5A5A5A", "#EDEDED", "#A1A1A1", "#808080", "#FFFFFF"]);
        assert_eq!(c.prism.len(), 5);
        assert_eq!(Palette::of(tokens(ThemeName::Ash)).prism.len(), 1);
    }

    #[test]
    fn one_line_says_the_most_important_thing() {
        let t0 = Instant::now();
        let mut g = ui();
        assert_eq!(line(&g, t0), None);
        g.lock.caps_lock = true;
        assert_eq!(line(&g, t0).as_deref(), Some("Caps Lock is on"));
        g.input_at(GreeterInput::Char('x'), t0);
        g.input_at(GreeterInput::Submit, t0);
        assert_eq!(line(&g, t0).as_deref(), Some("Signing in…"));
        g.greetd_event_at(GreetdEvent::Failed { auth: true, text: String::new() }, t0);
        assert_eq!(line(&g, t0).as_deref(), Some("Incorrect password"));

        let mut g = ui();
        assert!(matches!(g.enable_face(false, t0), GreeterAction::Scan(_)));
        assert_eq!(line(&g, t0).as_deref(), Some("Looking for you…"));
        g.input_at(GreeterInput::Char('x'), t0);
        g.input_at(GreeterInput::Submit, t0);
        assert_eq!(line(&g, t0).as_deref(), Some("Password goes in after the scan"));
    }

    #[test]
    fn a_power_button_asks_for_a_second_press_in_the_message_line() {
        let t0 = Instant::now();
        let size = (1920.0, 1080.0);
        let mut g = ui();
        g.lock.can_suspend = true;
        ashd_gfx::Draw::draw(&mut g, &mut vello::Scene::new(), &mut Text::new(), size, 1.0, t0);
        // the board: 46 px boxes, right edge 36 px, bottom edge 26 px from the corner
        let (x, y) = (1920.0 - 36.0 - 1.0, 1080.0 - 26.0 - 1.0);
        assert_eq!(g.lock.button_at(size, x, y), Some(Button::PowerOff));
        assert_eq!(g.lock.button_at(size, 1737.0, y), Some(Button::Suspend));
        g.pointer_at(LockPointer::Press { x, y }, size, t0);
        assert_eq!(line(&g, t0).as_deref(), Some("Press again to shut down"));
        assert_eq!(line(&g, t0 + Duration::from_secs(4)), None);
    }

    #[test]
    fn the_field_keeps_its_place_on_other_screens() {
        let t0 = Instant::now();
        for size in [(1920.0, 1080.0), (1504.0, 1003.0), (1366.0, 768.0), (3440.0, 1440.0), (1080.0, 1920.0)] {
            let mut g = ui();
            ashd_gfx::Draw::draw(&mut g, &mut vello::Scene::new(), &mut Text::new(), size, 1.0, t0);
            let k = fit_height(size);
            let p = LockPointer::Press { x: size.0 / 2.0, y: size.1 / 2.0 + (FIELD_Y + 10.0) * k };
            g.input_at(GreeterInput::Tab, t0);
            assert_eq!(g.focus(), Focus::Name);
            g.pointer_at(p, size, t0);
            assert_eq!(g.focus(), Focus::Prompt, "{size:?}");
        }
    }
}
