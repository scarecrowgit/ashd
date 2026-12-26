//! The login screen: the host and the time on top, the user name as a title, the gate
//! (`gate.rs`) under it, the foot row (`foot.rs`). The boards: `Login`, `LoginFace`,
//! `LoginUnknown`; wrong password, wait and open as on the lock (`draw.rs`).
//!
//! Not on the boards, drawn like their nearest neighbour: the session's name next to the host
//! when there are several to choose from, the lamp that says the camera is on, and the white
//! card when nobody can sign in at all.

use std::time::Instant;

use ashd_gfx::{Painter, Text, TextStyle, vello};
use zeroize::Zeroizing;

use crate::{
    GreeterUi, Phase, PromptKind, Spot,
    draw::{Ctx, Palette},
    foot,
    gate::{Gate, Say, Typed},
    greeter::Focus,
    greeter_face::FaceState,
    layout as L,
    motion::mix,
};

/// The one line under the field.
fn say(g: &GreeterUi, now: Instant) -> Option<Say> {
    let ui = &g.lock;
    if let Some(e) = ui.error_text(now) {
        return Some(Say::plain(e));
    }
    match ui.phase {
        Phase::Checking => return Some(Say::working("Checking…")),
        Phase::Unlocked => return Some(Say::working(format!("Starting {}…", g.session_name()))),
        Phase::Idle | Phase::Failed => {}
    }
    if let Some(i) = &ui.info {
        return Some(Say::plain(i));
    }
    match g.face() {
        FaceState::Scanning if g.held() => Some(Say::plain("Password goes in after the scan")),
        FaceState::Scanning => Some(Say::working("Looking for you…")),
        FaceState::Missed => Some(Say::plain("Not recognized. Type your password.")),
        FaceState::Waiting => Some(Say::plain("Press any key to sign in")),
        FaceState::Unavailable(r) => Some(Say::plain(r.text())),
        FaceState::Off | FaceState::Recognized => None,
    }
}

fn gate(g: &GreeterUi, now: Instant) -> Gate {
    let ui = &g.lock;
    let takes_text = ui.takes_text(now);
    let wait = ui.wait_secs(now);
    let n = g.shown_len();
    let readable = g.prompt_kind() == PromptKind::Visible && takes_text;
    Gate {
        placeholder: match (wait, g.face()) {
            (Some(s), _) => format!("Try again in {s} s"),
            (None, FaceState::Scanning | FaceState::Waiting) => "Or type your password".into(),
            _ => g.prompt_label(),
        },
        typed: if readable { Typed::Clear(Zeroizing::new(g.answer_text().to_string())) } else { Typed::Dots(n) },
        selected: g.answer_selected(),
        caret: g.focus() == Focus::Prompt && g.engaged() && takes_text && ui.caret_visible(now),
        caps: ui.caps_lock,
        layout: ui.layout.clone(),
        submit: takes_text && n > 0,
        shut: wait.is_some(),
        busy: ui.phase == Phase::Checking || g.face() == FaceState::Scanning,
        open: ui.opened_at(),
        say: say(g, now),
    }
}

pub(crate) fn draw(g: &mut GreeterUi, scene: &mut vello::Scene, text: &mut Text, size: (f64, f64), scale: f64, now: Instant) {
    let c = Palette::of(g.lock.theme);
    let k = L::fit_height(size);
    let (dw, dh) = (size.0 / k, size.1 / k);
    let mut p = Painter::new(scene, scale * k);
    let mut cx = Ctx::new(g.lock.theme, text, scale * k);

    let gate = (!g.is_fatal()).then(|| gate(g, now));
    g.lock.motion.sync(gate.as_ref().map(|g| (g.line_color(&c), g.working())), now);

    p.fill_rect(0.0, 0.0, dw, dh, c.bg);
    let mut hits: Vec<(Spot, [f64; 4])> = Vec::new();
    p.with_alpha(g.lock.content_alpha(now), dw, dh, |p| {
        hits.extend(top(g, p, &mut cx, &c, dw, now));
        let at = (dw / 2.0 + L::COL_LEFT, L::from_middle(L::LOGIN_GATE_Y, dh));
        match &gate {
            Some(gate) => {
                hits.push((Spot::Name, name(g, p, &mut cx, &c, (at.0 + L::NAME_DX, L::from_middle(L::NAME_Y, dh)), now)));
                hits.extend(gate.draw(&g.lock.motion, g.lock.shake_offset(now), p, &mut cx, &c, at, (dw, dh), now));
            }
            None => card(p, &mut cx, &c, at, g.lock.message.as_deref().unwrap_or_default()),
        }
        hits.extend(foot::draw(&g.lock, p, &mut cx, &c, (dw, dh), now));
    });
    g.lock.set_hits(size, k, hits);
}

/// Host and session on the left; the lamp, date and time on the right.
fn top(g: &GreeterUi, p: &mut Painter<'_>, cx: &mut Ctx<'_>, c: &Palette, dw: f64, now: Instant) -> Option<(Spot, [f64; 4])> {
    let ui = &g.lock;
    let quiet = cx.sans(L::TEXT, c.subtle);
    let cy = L::EDGE_Y + L::TEXT_H / 2.0;
    let mut x = L::EDGE_X;
    if !ui.host.is_empty() {
        let l = cx.layout(&ui.host, &quiet);
        p.text(&l, x, L::EDGE_Y + L::TEXT_DROP);
        x += l.width() + L::TOP_GAP;
    }
    let session = g.multiple_sessions().then(|| {
        let ink = mix(c.subtle, c.strong, ui.motion.hover(Spot::Session, now));
        let l = cx.layout(g.session_name(), &quiet.clone().color(ink));
        p.text(&l, x, L::EDGE_Y + L::TEXT_DROP);
        (Spot::Session, foot::hit(x, l.width(), cy))
    });

    let l = cx.layout(&ui.wall_clock().format("%a %-d %b, %H:%M").to_string(), &quiet);
    let mut right = dw - L::EDGE_X - l.width();
    p.text(&l, right, L::EDGE_Y + L::TEXT_DROP);
    let lamp = g.face.lamp_alpha(now);
    if lamp > 0.0 {
        right -= L::TOP_GAP;
        let l = cx.layout("IR", &cx.mono(c.subtle.with_alpha(lamp)));
        p.text(&l, right - l.width(), cy - l.height() / 2.0);
        p.circle(right - l.width() - 8.0 - 3.0, cy, 3.0, c.strong.with_alpha(lamp));
    }
    session
}

fn name_style(cx: &Ctx<'_>, color: ashd_tokens::Rgba) -> TextStyle {
    cx.sans(L::NAME_SIZE, color).weight(500.0).tracking_em(L::NAME_TRACKING_EM)
}

/// The user name, a title that can be edited; returns its box.
fn name(g: &GreeterUi, p: &mut Painter<'_>, cx: &mut Ctx<'_>, c: &Palette, (x, y): (f64, f64), now: Instant) -> [f64; 4] {
    let ui = &g.lock;
    let live = matches!(ui.phase, Phase::Idle | Phase::Failed);
    let focused = live && g.focus() == Focus::Name;
    let typed = g.user();
    let (shown, ink) = if typed.is_empty() { ("Username", c.subtle) } else { (typed, c.strong) };
    let l = cx.layout(shown, &name_style(cx, ink));

    let (tx, room) = (x + L::NAME_PAD, L::NAME_W - 2.0 * L::NAME_PAD);
    let cy = y + (L::NAME_H - 1.0) / 2.0;
    let caret_h = f64::from(L::NAME_SIZE);
    // a long name shows its beginning, while it is edited its end
    let over = if focused { (l.width() + 2.0 - room).max(0.0) } else { 0.0 };
    if g.name_selected() {
        p.fill_rect(tx, cy - caret_h / 2.0, l.width().min(room), caret_h, c.line_2);
    }
    p.clipped(tx, y, room, L::NAME_H - 1.0, |p| p.text(&l, tx - over, cy - l.height() / 2.0));
    if focused && ui.caret_visible(now) {
        let at = if typed.is_empty() { tx } else { tx - over + l.width() + 1.0 };
        p.vline(at, cy - caret_h / 2.0, caret_h, 1.0, c.strong);
    }

    let hover = ui.motion.hover(Spot::Name, now);
    if focused {
        p.hline(x, y + L::NAME_H - 1.0, L::NAME_W, 1.0, c.line_3);
    } else if live && hover > 0.0 {
        p.hline(x, y + L::NAME_H - 1.0, L::NAME_W, 1.0, c.line.with_alpha(hover));
    }
    [x, y, L::NAME_W, L::NAME_H]
}

/// "White card: it needs you now … a login that stopped working" (Rules board), where the
/// gate would be.
fn card(p: &mut Painter<'_>, cx: &mut Ctx<'_>, c: &Palette, (x, y): (f64, f64), message: &str) {
    let title = cx.layout("Cannot sign in", &cx.sans(L::TEXT, c.on_accent).weight(500.0));
    let style = cx.sans(13.0, c.on_accent_muted).line_height(1.45);
    let text = cx.text.layout_wrapped(message, &style, cx.scale, Some(L::COL_W - 2.0 * L::CARD_PAD_X));
    let h = 2.0 * L::CARD_PAD_Y + title.height() + text.height();
    p.fill_round_rect(x, y, L::COL_W, h, L::card_radius(), c.accent);
    p.text(&title, x + L::CARD_PAD_X, y + L::CARD_PAD_Y);
    p.text(&text, x + L::CARD_PAD_X, y + L::CARD_PAD_Y + title.height());
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ashd_gfx::Draw as _;
    use ashd_tokens::ThemeName;

    use super::*;
    use crate::{Button, GreeterAction, GreeterInput, GreetdEvent, LockPointer};

    const FULL: (f64, f64) = (1920.0, 1080.0);

    fn ui() -> GreeterUi {
        GreeterUi::new(ThemeName::Lumen, vec!["niri".into()], Some("user".into()))
    }

    fn drawn(g: &mut GreeterUi, size: (f64, f64), now: Instant) {
        g.draw(&mut vello::Scene::new(), &mut Text::new(), size, 1.0, now);
    }

    fn line(g: &GreeterUi, now: Instant) -> Option<String> {
        say(g, now).map(|s| s.text)
    }

    #[test]
    fn one_line_says_the_most_important_thing() {
        let t0 = Instant::now();
        let mut g = ui();
        assert_eq!(line(&g, t0), None);
        g.lock.caps_lock = true;
        assert_eq!(line(&g, t0), None, "Caps Lock is said in the field's row");
        g.input_at(GreeterInput::Char('x'), t0);
        g.input_at(GreeterInput::Submit, t0);
        assert_eq!(line(&g, t0).as_deref(), Some("Checking…"));
        g.greetd_event_at(GreetdEvent::Failed { auth: true, text: String::new() }, t0);
        assert_eq!(line(&g, t0).as_deref(), Some("Wrong password, 4 tries left."));
        g.greetd_event_at(GreetdEvent::Authenticated, t0);
        assert_eq!(say(&g, t0), Some(Say::working("Starting niri…")));

        let mut g = ui();
        assert!(matches!(g.enable_face(false, t0), GreeterAction::Scan(_)));
        assert_eq!(say(&g, t0), Some(Say::working("Looking for you…")));
        assert_eq!(gate(&g, t0).placeholder, "Or type your password");
        g.input_at(GreeterInput::Char('x'), t0);
        g.input_at(GreeterInput::Submit, t0);
        assert_eq!(line(&g, t0).as_deref(), Some("Password goes in after the scan"));
        g.greetd_event_at(GreetdEvent::Failed { auth: true, text: String::new() }, t0);
        assert_eq!(line(&g, t0).as_deref(), Some("Not recognized. Type your password."), "LoginUnknown");
        assert_eq!(gate(&g, t0).placeholder, "Password");
    }

    #[test]
    fn a_readable_answer_turns_into_dots_once_it_is_sent() {
        let t0 = Instant::now();
        let mut g = ui();
        g.input_at(GreeterInput::Submit, t0);
        g.greetd_event_at(GreetdEvent::Prompt { kind: PromptKind::Visible, text: "Code:".into() }, t0);
        assert_eq!(gate(&g, t0).placeholder, "Code");
        g.input_at(GreeterInput::Char('4'), t0);
        assert!(matches!(gate(&g, t0).typed, Typed::Clear(s) if s.as_str() == "4"));
        assert!(matches!(g.input_at(GreeterInput::Submit, t0), GreeterAction::Answer(_)));
        assert!(matches!(gate(&g, t0).typed, Typed::Dots(1)));
    }

    #[test]
    fn a_power_button_asks_for_a_second_press_in_its_own_place() {
        let t0 = Instant::now();
        let mut g = ui();
        g.lock.can_suspend = true;
        drawn(&mut g, FULL, t0);
        // Login: the row ends 40 px from the right, 32 px from the bottom
        let (x, y) = (1920.0 - 40.0 - 1.0, 1080.0 - 32.0 - 10.0);
        assert_eq!(g.lock.spot_at(FULL, x, y), Some(Spot::Button(Button::PowerOff)));
        let (reboot, _) = g.lock.middle(FULL, Spot::Button(Button::Reboot)).unwrap();
        g.pointer_at(LockPointer::Press { x, y }, FULL, t0);
        assert_eq!(g.lock.armed(t0), Some(Button::PowerOff));
        drawn(&mut g, FULL, t0);
        assert_eq!(g.lock.spot_at(FULL, x, y), Some(Spot::Button(Button::PowerOff)), "it grows to the left");
        assert!(g.lock.middle(FULL, Spot::Button(Button::Reboot)).unwrap().0 < reboot);
        assert_eq!(line(&g, t0), None);
        assert_eq!(g.lock.armed(t0 + Duration::from_secs(4)), None);
    }

    #[test]
    fn the_field_keeps_its_place_on_other_screens() {
        let t0 = Instant::now();
        for size in [FULL, (1504.0, 1003.0), (1664.0, 1109.0), (1366.0, 768.0), (3440.0, 1440.0), (1080.0, 1920.0)] {
            let mut g = ui();
            drawn(&mut g, size, t0);
            let k = L::fit_height(size);
            // Login: the row's middle is at y 556 of 1080
            let p = LockPointer::Press { x: size.0 / 2.0, y: size.1 / 2.0 + (556.0 - 540.0) * k };
            g.input_at(GreeterInput::Tab, t0);
            assert_eq!(g.focus(), Focus::Name);
            g.pointer_at(p, size, t0);
            assert_eq!(g.focus(), Focus::Prompt, "{size:?}");
        }
    }

    #[test]
    fn the_name_is_a_title_at_the_boards_place() {
        let t0 = Instant::now();
        let mut g = ui();
        drawn(&mut g, FULL, t0);
        assert_eq!(g.lock.middle(FULL, Spot::Name), Some((716.0 + 244.0, 440.0 + 32.0)));
        assert_eq!(g.lock.spot_at(FULL, 60.0, 42.0), None, "one session: nothing to choose");
    }
}
