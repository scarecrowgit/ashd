//! Offscreen renders of the classic face (Ash) for a comparison with the shell before Lumen
//! (`08ac11d`), no Wayland:
//!
//!     cargo run -p ashd-lockui --example render_classic -- <dir>
//!
//! The scenes and their file names are those of that commit's own examples `render` and
//! `render_greeter`: run them there, then compare the two folders. `classic-*.png` are states
//! the old screens did not have.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use ashd_gfx::{Draw, Gfx, Text};
use ashd_lockui::{Art, Card, Face, FaceReason, GreeterAction, GreeterInput, GreeterUi, GreetdEvent, LockInput, LockPointer, LockUi, Media, PromptKind};
use ashd_tokens::ThemeName;

fn ui(theme: ThemeName) -> LockUi {
    let mut ui = LockUi::new(theme, "user".into());
    ui.host = "forge".into();
    ui.compositor = "niri".into();
    ui.layout = Some("EN".into());
    ui.set_clock(Some(chrono::NaiveDate::from_ymd_opt(2026, 11, 13).unwrap().and_hms_opt(14, 51, 0).unwrap()));
    ui
}

fn typed_lock(ui: &mut LockUi, n: usize, at: Instant) {
    for _ in 0..n {
        ui.input_at(LockInput::Char('x'), at);
    }
}

fn greeter(theme: ThemeName, sessions: &[&str], user: Option<&str>) -> GreeterUi {
    let mut ui = GreeterUi::new(theme, sessions.iter().map(|s| s.to_string()).collect(), user.map(String::from));
    ui.lock.host = "forge".into();
    ui.lock.layout = Some("EN".into());
    ui.set_clock(Some(chrono::NaiveDate::from_ymd_opt(2026, 11, 13).unwrap().and_hms_opt(14, 51, 0).unwrap()));
    ui
}

fn typed(ui: &mut GreeterUi, s: &str, at: Instant) {
    for c in s.chars() {
        ui.input_at(GreeterInput::Char(c), at);
    }
}

fn lock_shots(t0: Instant) -> Vec<(&'static str, LockUi, (f64, f64), f64, Instant)> {
    let ms = |v| t0 + Duration::from_millis(v);
    let mut shots: Vec<(&str, LockUi, (f64, f64), f64, Instant)> = Vec::new();

    // det-07 as drawn: 14 dots, caps lock + layout badges, wrong password (attempt 2), err border.
    let mut mock = ui(ThemeName::Ash);
    for _ in 0..2 {
        typed_lock(&mut mock, 3, t0);
        mock.input_at(LockInput::Submit, t0);
        mock.auth_result_at(false, None, t0);
    }
    // typing again clears the error text; the mock shows dots and the error together
    typed_lock(&mut mock, 14, ms(600));
    mock.message = Some("Wrong password · attempt 2 of 5".into());
    mock.caps_lock = true;
    shots.push(("lock-offscreen-mock", mock, (1920.0, 1080.0), 1.0, ms(650)));

    let mut idle = ui(ThemeName::Ash);
    typed_lock(&mut idle, 6, t0);
    idle.battery = Some(86);
    idle.can_suspend = true;
    shots.push(("lock-offscreen-idle", idle, (1920.0, 1080.0), 1.0, ms(100)));

    let mut shake = ui(ThemeName::Ash);
    typed_lock(&mut shake, 8, t0);
    shake.input_at(LockInput::Submit, t0);
    shake.auth_result_at(false, None, t0);
    shots.push(("lock-offscreen-shake", shake, (1920.0, 1080.0), 1.0, ms(42)));

    let mut checking = ui(ThemeName::Ash);
    typed_lock(&mut checking, 9, t0);
    checking.input_at(LockInput::Submit, t0);
    shots.push(("lock-offscreen-checking", checking, (1920.0, 1080.0), 1.0, ms(300)));

    // Face unlock (LT-States "Lock — face unlock"): waiting for input (idle / manual lock),
    // scanning after a key or a resume, typing during the scan (held password, spinner),
    // not recognised, and unavailable (no model).
    let mut waiting = ui(ThemeName::Ash);
    waiting.awaiting_input = true;
    waiting.battery = Some(64);
    shots.push(("lock-offscreen-awaiting-input", waiting, (1920.0, 1080.0), 1.0, ms(10)));
    let mut waiting_surface = ui(ThemeName::Ash);
    waiting_surface.awaiting_input = true;
    shots.push(("lock-offscreen-awaiting-input-surface-1.5", waiting_surface, (1504.0, 1003.0), 1.5, ms(10)));
    let mut face = ui(ThemeName::Ash);
    face.face = Face::Scanning;
    face.battery = Some(64);
    shots.push(("lock-offscreen-face-scanning", face, (1920.0, 1080.0), 1.0, ms(10)));
    let mut held = ui(ThemeName::Ash);
    held.face = Face::Scanning;
    typed_lock(&mut held, 9, t0);
    held.input_at(LockInput::Submit, t0);
    shots.push(("lock-offscreen-face-typed-during-scan", held, (1920.0, 1080.0), 1.0, ms(300)));
    let mut nope = ui(ThemeName::Ash);
    nope.face = Face::NotRecognized;
    shots.push(("lock-offscreen-face-not-recognized", nope, (1920.0, 1080.0), 1.0, ms(10)));
    let mut unavailable = ui(ThemeName::Ash);
    unavailable.face = Face::Unavailable;
    unavailable.set_info(Some("There is no face model known".into()));
    shots.push(("lock-offscreen-face-unavailable", unavailable, (1920.0, 1080.0), 1.0, ms(10)));
    // Surface Laptop 4: 2256×1504 at scale 1.5 → 1504×1003 logical.
    let mut surface = ui(ThemeName::Ash);
    surface.face = Face::Scanning;
    shots.push(("lock-offscreen-face-surface-1.5", surface, (1504.0, 1003.0), 1.5, ms(10)));

    // det-07 right column: the media card, with a cover and with the music glyph.
    let cover = image::RgbaImage::from_fn(300, 300, |x, y| image::Rgba([(x * 255 / 300) as u8, 60, (y * 255 / 300) as u8, 255]));
    let track = |art: Option<Art>, title: &str, sub: &str| Media {
        title: title.into(),
        artist: sub.into(),
        playing: true,
        card: Some(Card {
            position: Some(Duration::from_secs(134)),
            length: Some(Duration::from_secs(400)),
            read_at: Some(t0),
            art,
            ..Card::default()
        }),
    };
    let mut media = ui(ThemeName::Ash);
    media.battery = Some(86);
    media.media = Some(track(Art::from_rgba(300, 300, cover.into_raw()), "Flex", "Playboi Carti · Die Lit"));
    shots.push(("lock-offscreen-media", media, (1920.0, 1080.0), 1.0, ms(10)));
    let mut glyph = ui(ThemeName::Ash);
    glyph.media = Some(track(None, "field-recording-03.flac — a rather long title that has to be cut", "~/music/archive · 96 kHz"));
    shots.push(("lock-offscreen-media-noart", glyph, (1920.0, 1080.0), 1.0, ms(10)));

    let mut armed = ui(ThemeName::Ash);
    armed.can_suspend = true;
    shots.push(("lock-offscreen-armed", armed, (1920.0, 1080.0), 1.0, ms(10)));

    shots.push(("lock-offscreen-1366x768", ui(ThemeName::Ash), (1366.0, 768.0), 1.0, ms(10)));
    shots.push(("lock-offscreen-hidpi-1.5", ui(ThemeName::Ash), (1280.0, 720.0), 1.5, ms(10)));
    shots
}

fn greeter_shots(t0: Instant) -> Vec<(&'static str, GreeterUi, (f64, f64), f64, Instant)> {
    let ms = |v| t0 + Duration::from_millis(v);
    let full = (1920.0, 1080.0);
    let mut shots: Vec<(&str, GreeterUi, (f64, f64), f64, Instant)> = Vec::new();

    // First boot: empty, focused name field.
    shots.push(("greeter-empty", greeter(ThemeName::Ash, &["niri"], None), full, 1.0, ms(10)));

    // Name typed, password field focused (remembered user), 9 dots, caps lock.
    let mut idle = greeter(ThemeName::Ash, &["niri"], Some("alice"));
    typed(&mut idle, "hunter2xy", t0);
    idle.lock.caps_lock = true;
    idle.lock.battery = Some(86);
    idle.lock.can_suspend = true;
    shots.push(("greeter-user", idle, full, 1.0, ms(100)));

    // Name being typed.
    let mut name = greeter(ThemeName::Ash, &["niri"], None);
    typed(&mut name, "ali", t0);
    shots.push(("greeter-typing-name", name, full, 1.0, ms(100)));

    // Waiting for greetd.
    let mut checking = greeter(ThemeName::Ash, &["niri"], Some("alice"));
    typed(&mut checking, "hunter2", t0);
    assert!(matches!(checking.input_at(GreeterInput::Submit, t0), GreeterAction::CreateSession(_)));
    shots.push(("greeter-checking", checking, full, 1.0, ms(300)));

    // Wrong password: shake + error line.
    let mut wrong = greeter(ThemeName::Ash, &["niri"], Some("alice"));
    typed(&mut wrong, "nope", t0);
    wrong.input_at(GreeterInput::Submit, t0);
    wrong.greetd_event_at(GreetdEvent::Prompt { kind: PromptKind::Secret, text: "Password:".into() }, t0);
    wrong.greetd_event_at(GreetdEvent::Failed { auth: true, text: String::new() }, t0);
    shots.push(("greeter-wrong", wrong, full, 1.0, ms(42)));

    // Two sessions, selectable.
    let mut sessions = greeter(ThemeName::Ash, &["niri", "sway"], Some("alice"));
    sessions.input_at(GreeterInput::Submit, t0);
    sessions.greetd_event_at(GreetdEvent::Prompt { kind: PromptKind::Secret, text: "Password:".into() }, t0);
    typed(&mut sessions, "abc", t0);
    shots.push(("greeter-sessions", sessions, full, 1.0, ms(100)));

    // Visible prompt (second factor) + info message.
    let mut otp = greeter(ThemeName::Ash, &["niri"], Some("alice"));
    otp.input_at(GreeterInput::Submit, t0);
    otp.greetd_event_at(GreetdEvent::Message { error: false, text: "Your password expires in 3 days".into() }, t0);
    otp.greetd_event_at(GreetdEvent::Prompt { kind: PromptKind::Visible, text: "Verification code:".into() }, t0);
    typed(&mut otp, "482913", t0);
    shots.push(("greeter-visible-prompt", otp, full, 1.0, ms(100)));

    // Fatal: no greetd.
    let mut fatal = greeter(ThemeName::Ash, &["niri"], None);
    fatal.set_fatal("greetd is not running (GREETD_SOCK is not set) · restarting in 20 s");
    shots.push(("greeter-fatal", fatal, full, 1.0, ms(100)));

    // Other sizes and a theme.
    let mut small = greeter(ThemeName::Ash, &["niri"], Some("alice"));
    typed(&mut small, "hunter2", t0);
    shots.push(("greeter-1366x768", small, (1366.0, 768.0), 1.0, ms(100)));
    shots.push(("greeter-hidpi-1.5", greeter(ThemeName::Ash, &["niri"], Some("alice")), (1280.0, 720.0), 1.5, ms(10)));

    // Not in the old login: the face row, and the shut field after too many tries.
    let scanning = || {
        let mut ui = greeter(ThemeName::Ash, &["niri"], Some("alice"));
        assert!(matches!(ui.enable_face(false, t0), GreeterAction::Scan(_)));
        ui.greetd_event_at(GreetdEvent::Message { error: false, text: "Attempting facial authentication".into() }, t0);
        ui
    };
    shots.push(("classic-greeter-face-scanning", scanning(), full, 1.0, ms(100)));
    let mut miss = scanning();
    miss.greetd_event_at(GreetdEvent::Prompt { kind: PromptKind::Secret, text: "Password:".into() }, t0);
    shots.push(("classic-greeter-face-miss", miss, full, 1.0, ms(100)));
    let mut none = scanning();
    none.face_unavailable(FaceReason::NoModel);
    shots.push(("classic-greeter-face-none", none, full, 1.0, ms(100)));
    let mut wait = greeter(ThemeName::Ash, &["niri"], Some("alice"));
    wait.lock.failures = 7;
    typed(&mut wait, "nope", t0);
    wait.input_at(GreeterInput::Submit, t0);
    wait.greetd_event_at(GreetdEvent::Failed { auth: true, text: String::new() }, t0);
    shots.push(("classic-greeter-wait", wait, full, 1.0, ms(16_100)));
    shots
}

fn main() -> anyhow::Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target-notes".into()));
    std::fs::create_dir_all(&out)?;
    let mut gfx = Gfx::new()?;
    let mut text = Text::new();
    let t0 = Instant::now();
    let mut shoot = |name: &str, ui: &mut dyn Draw, size, scale, at| -> anyhow::Result<()> {
        // the spinner starts with the first frame
        gfx.render_offscreen(&mut text, ui, size, scale, t0)?;
        let img = gfx.render_offscreen(&mut text, ui, size, scale, at)?;
        let path = out.join(format!("{name}.png"));
        image::RgbaImage::from_raw(img.width, img.height, img.data).ok_or_else(|| anyhow::anyhow!("bad image buffer"))?.save(&path)?;
        println!("{}", path.display());
        Ok(())
    };
    for (name, mut ui, size, scale, at) in lock_shots(t0) {
        if name == "lock-offscreen-armed" {
            // draw once to learn the button rects, then press "Reboot"
            shoot(name, &mut ui, size, scale, t0)?;
            ui.pointer_at(LockPointer::Press { x: size.0 - 200.0, y: size.1 - 63.0 }, size, at);
        }
        shoot(name, &mut ui, size, scale, at)?;
    }
    for (name, mut ui, size, scale, at) in greeter_shots(t0) {
        shoot(name, &mut ui, size, scale, at)?;
    }
    Ok(())
}
