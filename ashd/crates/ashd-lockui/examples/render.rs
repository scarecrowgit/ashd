//! Offscreen renders of the lock screen for pixel checks against det-07, no Wayland:
//!
//!     cargo run -p ashd-lockui --example render -- ashd/target-notes
//!
//! Writes `lock-offscreen-*.png` (fixed clock 14:51, Friday 13 November).

use std::{path::PathBuf, time::Duration};

use ashd_gfx::{Gfx, Text};
use ashd_lockui::{Art, Face, LockInput, LockPointer, LockUi, Media, StatusIcon, StatusItem};
use ashd_tokens::ThemeName;

fn ui(theme: ThemeName) -> LockUi {
    let mut ui = LockUi::new(theme, "user".into());
    ui.host = "forge".into();
    ui.layout = Some("EN".into());
    ui.set_clock(Some(chrono::NaiveDate::from_ymd_opt(2026, 11, 13).unwrap().and_hms_opt(14, 51, 0).unwrap()));
    ui
}

fn typed(ui: &mut LockUi, n: usize, at: std::time::Instant) {
    for _ in 0..n {
        ui.input_at(LockInput::Char('x'), at);
    }
}

fn main() -> anyhow::Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target-notes".into()));
    std::fs::create_dir_all(&out)?;
    let mut gfx = Gfx::new()?;
    let mut text = Text::new();
    let t0 = std::time::Instant::now();
    let ms = |v| t0 + Duration::from_millis(v);

    let mut shots: Vec<(&str, LockUi, (f64, f64), f64, std::time::Instant)> = Vec::new();

    // det-07 as drawn: 14 dots, caps lock + layout badges, wrong password (attempt 2), err border.
    let mut mock = ui(ThemeName::Ash);
    for _ in 0..2 {
        typed(&mut mock, 3, t0);
        mock.input_at(LockInput::Submit, t0);
        mock.auth_result_at(false, None, t0);
    }
    // typing again clears the error text; the mock shows dots and the error together
    typed(&mut mock, 14, ms(600));
    mock.message = Some("Wrong password · attempt 2 of 5".into());
    mock.failed_at = Some(ms(200));
    mock.caps_lock = true;
    shots.push(("lock-offscreen-mock", mock, (1920.0, 1080.0), 1.0, ms(650)));

    let mut idle = ui(ThemeName::Ash);
    typed(&mut idle, 6, t0);
    idle.status = vec![StatusItem { icon: StatusIcon::Battery, text: "86%".into() }];
    idle.can_suspend = true;
    shots.push(("lock-offscreen-idle", idle, (1920.0, 1080.0), 1.0, ms(100)));

    let mut shake = ui(ThemeName::Ash);
    typed(&mut shake, 8, t0);
    shake.input_at(LockInput::Submit, t0);
    shake.auth_result_at(false, None, t0);
    shots.push(("lock-offscreen-shake", shake, (1920.0, 1080.0), 1.0, ms(42)));

    let mut checking = ui(ThemeName::Ash);
    typed(&mut checking, 9, t0);
    checking.input_at(LockInput::Submit, t0);
    shots.push(("lock-offscreen-checking", checking, (1920.0, 1080.0), 1.0, ms(300)));

    // Face unlock (LT-States "Lock — face unlock"): waiting for input (idle / manual lock),
    // scanning after a key or a resume, typing during the scan (held password, spinner),
    // not recognised, and unavailable (no model).
    let mut waiting = ui(ThemeName::Ash);
    waiting.awaiting_input = true;
    waiting.status = vec![StatusItem { icon: StatusIcon::Battery, text: "64%".into() }];
    shots.push(("lock-offscreen-awaiting-input", waiting, (1920.0, 1080.0), 1.0, ms(10)));
    let mut waiting_surface = ui(ThemeName::Ash);
    waiting_surface.awaiting_input = true;
    shots.push(("lock-offscreen-awaiting-input-surface-1.5", waiting_surface, (1504.0, 1003.0), 1.5, ms(10)));
    let mut face = ui(ThemeName::Ash);
    face.face = Face::Scanning;
    face.status = vec![StatusItem { icon: StatusIcon::Battery, text: "64%".into() }];
    shots.push(("lock-offscreen-face-scanning", face, (1920.0, 1080.0), 1.0, ms(10)));
    let mut held = ui(ThemeName::Ash);
    held.face = Face::Scanning;
    typed(&mut held, 9, t0);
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
        subtitle: sub.into(),
        position: Some(Duration::from_secs(134)),
        length: Some(Duration::from_secs(400)),
        playing: true,
        read_at: Some(t0),
        art,
    };
    let mut media = ui(ThemeName::Ash);
    media.status = vec![StatusItem { icon: StatusIcon::Battery, text: "86%".into() }];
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
    let mut lumen = ui(ThemeName::Lumen);
    typed(&mut lumen, 5, t0);
    lumen.caps_lock = true;
    shots.push(("lock-offscreen-lumen", lumen, (1920.0, 1080.0), 1.0, ms(10)));

    for (name, mut ui, size, scale, at) in shots {
        if name == "lock-offscreen-armed" {
            // draw once to learn the button rects, then press "Reboot"
            gfx.render_offscreen(&mut text, &mut ui, size, scale, at)?;
            ui.pointer_at(LockPointer::Press { x: size.0 - 200.0, y: size.1 - 63.0 }, size, at);
        }
        let img = gfx.render_offscreen(&mut text, &mut ui, size, scale, at)?;
        let path = out.join(format!("{name}.png"));
        image::RgbaImage::from_raw(img.width, img.height, img.data)
            .ok_or_else(|| anyhow::anyhow!("bad image buffer"))?
            .save(&path)?;
        println!("{}", path.display());
    }
    Ok(())
}
