//! Offscreen renders of the login screen for pixel checks against the boards, no Wayland:
//!
//!     cargo run -p ashd-lockui --example render_greeter -- <dir>
//!
//! Writes `<Board>.png` for `Login`, `LoginFace`, `LoginUnknown` (14:51, Fri 13 Nov,
//! 1920×1080, Lumen), `-ash` and `-surface` (1664×1109 at 1.5) variants of each, and
//! `login-*.png` for the states no board shows.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use ashd_gfx::{Gfx, Text};
use ashd_lockui::{FaceReason, GreeterAction, GreeterInput, GreeterUi, GreetdEvent, PromptKind};
use ashd_tokens::ThemeName;

/// What happens to a fresh login at `t0`; the picture is taken `ms` later.
type Shot = (&'static str, fn(&mut GreeterUi, Instant), u64);

const FULL: (f64, f64) = (1920.0, 1080.0);
const SURFACE: (f64, f64) = (1664.0, 1109.0);

fn typed(ui: &mut GreeterUi, s: &str, at: Instant) {
    for c in s.chars() {
        ui.input_at(GreeterInput::Char(c), at);
    }
}

fn ask(ui: &mut GreeterUi, kind: PromptKind, text: &str, at: Instant) {
    ui.greetd_event_at(GreetdEvent::Prompt { kind, text: text.into() }, at);
}

fn scanning(ui: &mut GreeterUi, at: Instant) {
    assert!(matches!(ui.enable_face(false, at), GreeterAction::Scan(_)));
    ui.greetd_event_at(GreetdEvent::Message { error: false, text: "Attempting facial authentication".into() }, at);
}

fn no_user(ui: &mut GreeterUi, at: Instant) {
    ui.input_at(GreeterInput::Tab, at);
    ui.input_at(GreeterInput::ClearLine, at);
}

const BOARDS: [Shot; 3] = [
    ("Login", |_, _| {}, 1000),
    // the still board shows both loops in the middle of their way
    ("LoginFace", scanning, 850),
    ("LoginUnknown", |ui, t| {
        scanning(ui, t);
        ask(ui, PromptKind::Secret, "Password:", t);
    }, 1000),
];

const STATES: [Shot; 14] = [
    ("login-typed", |ui, t| typed(ui, "corridor11", t), 400),
    ("login-checking", |ui, t| {
        typed(ui, "corridor11", t);
        ui.input_at(GreeterInput::Submit, t);
    }, 700),
    ("login-open", |ui, t| {
        typed(ui, "corridor11", t);
        ui.input_at(GreeterInput::Submit, t);
        ui.greetd_event_at(GreetdEvent::Authenticated, t);
    }, 260),
    ("login-wrong", |ui, t| {
        typed(ui, "nope", t);
        ui.input_at(GreeterInput::Submit, t);
        ui.greetd_event_at(GreetdEvent::Failed { auth: true, text: String::new() }, t);
    }, 1000),
    ("login-first-boot", no_user, 400),
    ("login-long-name", |ui, t| {
        no_user(ui, t);
        typed(ui, "a-user-name-of-sixty-four-characters-that-does-not-fit-the-title", t);
    }, 400),
    ("login-name-selected", |ui, t| {
        ui.input_at(GreeterInput::Tab, t);
        ui.input_at(GreeterInput::SelectAll, t);
    }, 400),
    ("login-visible-prompt", |ui, t| {
        ui.input_at(GreeterInput::Submit, t);
        ui.greetd_event_at(GreetdEvent::Message { error: false, text: "Your password expires in 3 days".into() }, t);
        ask(ui, PromptKind::Visible, "Verification code:", t);
        ui.input_at(GreeterInput::Backspace, t);
    }, 400),
    ("login-visible-answer", |ui, t| {
        ui.input_at(GreeterInput::Submit, t);
        ask(ui, PromptKind::Visible, "Verification code:", t);
        typed(ui, "482913", t);
    }, 400),
    ("login-face-held", |ui, t| {
        scanning(ui, t);
        typed(ui, "hunter2", t);
        ui.input_at(GreeterInput::Submit, t);
    }, 700),
    ("login-face-ok", |ui, t| {
        scanning(ui, t);
        ui.greetd_event_at(GreetdEvent::Authenticated, t);
    }, 400),
    ("login-face-none", |ui, t| {
        scanning(ui, t);
        ui.face_unavailable(FaceReason::NoModel);
    }, 400),
    ("login-face-waiting", |ui, t| _ = ui.enable_face(true, t), 400),
    ("login-fatal", |ui, _| ui.set_fatal("cannot connect to greetd at /run/greetd-1234.sock: No such file or directory (os error 2)"), 400),
];

fn login(theme: ThemeName, sessions: &[&str]) -> GreeterUi {
    let mut ui = GreeterUi::new(theme, sessions.iter().map(|s| s.to_string()).collect(), Some("vxwwx".into()));
    ui.lock.host = "forge".into();
    ui.lock.can_suspend = true;
    ui.lock.layout = Some("EN".into());
    ui.set_clock(Some(chrono::NaiveDate::from_ymd_opt(2026, 11, 13).unwrap().and_hms_opt(14, 51, 0).unwrap()));
    ui
}

fn main() -> anyhow::Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target-notes".into()));
    std::fs::create_dir_all(&out)?;
    let mut gfx = Gfx::new()?;
    let mut text = Text::new();
    let t0 = Instant::now();
    let mut shoot = |name: String, ui: &mut GreeterUi, size, scale, ms| -> anyhow::Result<()> {
        // the clocks of the transitions start with the first frame
        gfx.render_offscreen(&mut text, ui, size, scale, t0)?;
        let img = gfx.render_offscreen(&mut text, ui, size, scale, t0 + Duration::from_millis(ms))?;
        let path = out.join(format!("{name}.png"));
        image::RgbaImage::from_raw(img.width, img.height, img.data).ok_or_else(|| anyhow::anyhow!("bad image buffer"))?.save(&path)?;
        println!("{}", path.display());
        Ok(())
    };

    for (theme, theme_suffix) in [(ThemeName::Lumen, ""), (ThemeName::Ash, "-ash")] {
        for (size, scale, size_suffix) in [(FULL, 1.0, ""), (SURFACE, 1.5, "-surface")] {
            for (name, setup, ms) in BOARDS {
                let mut ui = login(theme, &["niri"]);
                setup(&mut ui, t0);
                shoot(format!("{name}{theme_suffix}{size_suffix}"), &mut ui, size, scale, ms)?;
            }
        }
        for (name, setup, ms) in STATES {
            let mut ui = login(theme, &["niri"]);
            setup(&mut ui, t0);
            shoot(format!("{name}{theme_suffix}"), &mut ui, FULL, 1.0, ms)?;
        }
    }

    let mut ui = login(ThemeName::Lumen, &["niri", "sway"]);
    ui.lock.battery = Some(86);
    ui.lock.caps_lock = true;
    scanning(&mut ui, t0);
    shoot("login-sessions-laptop-caps".into(), &mut ui, FULL, 1.0, 400)?;
    for (name, size) in [("login-1504x1003", (1504.0, 1003.0)), ("login-1366x768", (1366.0, 768.0)), ("login-portrait", (1080.0, 1920.0))] {
        let mut ui = login(ThemeName::Lumen, &["niri"]);
        typed(&mut ui, "corridor11", t0);
        shoot(name.into(), &mut ui, size, if size.0 == 1504.0 { 1.5 } else { 1.0 }, 400)?;
    }
    Ok(())
}
