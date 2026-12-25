//! Offscreen renders of the lock screen for pixel checks against the boards, no Wayland:
//!
//!     cargo run -p ashd-lockui --example render -- <dir>
//!
//! Writes `<Board>.png` for `Lock`, `LockAsk`, `LockWrong`, `LockWait`, `LockOpen` (clock
//! 14:51, Friday 13 November, 1920×1080, Lumen), `-ash` and `-surface` (1664×1109 at 1.5)
//! variants of each, and `lock-*.png` for the states no board shows.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use ashd_gfx::{Gfx, Text};
use ashd_lockui::{Face, LockInput, LockPointer, LockUi, Media, Spot};
use ashd_tokens::ThemeName;

/// What happens to a fresh lock at `t0`; the picture is taken `ms` later.
type Shot = (&'static str, fn(&mut LockUi, Instant), u64);

const FULL: (f64, f64) = (1920.0, 1080.0);
const SURFACE: (f64, f64) = (1664.0, 1109.0);

fn typed(ui: &mut LockUi, n: usize, at: Instant) {
    for _ in 0..n {
        ui.input_at(LockInput::Char('x'), at);
    }
}

fn fail(ui: &mut LockUi, times: u32, at: Instant) {
    ui.failures = times - 1;
    typed(ui, 3, at);
    ui.input_at(LockInput::Submit, at);
    ui.auth_result_at(false, None, at);
}

const BOARDS: [Shot; 5] = [
    ("Lock", |_, _| {}, 1000),
    ("LockAsk", |ui, t| typed(ui, 10, t), 1000),
    ("LockWrong", |ui, t| fail(ui, 1, t), 1000),
    // the 8th failure: 40 s, 24 left
    ("LockWait", |ui, t| fail(ui, 8, t), 16_100),
    ("LockOpen", |ui, t| {
        typed(ui, 10, t);
        ui.input_at(LockInput::Submit, t);
        ui.auth_result_at(true, None, t);
    }, 260),
];

const STATES: [Shot; 14] = [
    ("lock-ask-empty", |ui, _| _ = ui.ask(), 400),
    ("lock-opening-gate", |ui, _| _ = ui.ask(), 40),
    ("lock-checking", |ui, t| {
        typed(ui, 10, t);
        ui.input_at(LockInput::Submit, t);
    }, 700),
    ("lock-shake", |ui, t| fail(ui, 4, t), 65),
    ("lock-open-line-half", |ui, t| {
        typed(ui, 10, t);
        ui.input_at(LockInput::Submit, t);
        ui.auth_result_at(true, None, t);
    }, 50),
    ("lock-fading", |ui, t| {
        typed(ui, 10, t);
        ui.input_at(LockInput::Submit, t);
        ui.auth_result_at(true, None, t);
    }, 360),
    ("lock-caps", |ui, t| {
        typed(ui, 80, t);
        ui.caps_lock = true;
    }, 400),
    ("lock-selected", |ui, t| {
        typed(ui, 8, t);
        ui.input_at(LockInput::SelectAll, t);
    }, 400),
    ("lock-face-scanning", |ui, _| ui.face = Face::Scanning, 700),
    ("lock-face-not-recognized", |ui, _| ui.face = Face::NotRecognized, 400),
    ("lock-face-unavailable", |ui, _| ui.face = Face::Unavailable, 400),
    ("lock-long-message", |ui, _| ui.message = Some("The account has expired and a new password is needed, please contact the administrator".into()), 400),
    ("lock-laptop-long-track", |ui, _| {
        ui.battery = Some(86);
        ui.notifications = Some(1);
        ui.media = Some(Media { title: "A field recording with a name that never seems to end, take three".into(), artist: "Halden".into(), playing: false });
    }, 10),
    ("lock-quiet", |ui, _| {
        ui.media = None;
        ui.notifications = Some(0);
        ui.can_suspend = false;
        ui.layout = None;
        ui.ask();
    }, 400),
];

fn lock(theme: ThemeName) -> LockUi {
    let mut ui = LockUi::new(theme, "vxwwx".into());
    ui.layout = Some("EN".into());
    ui.can_suspend = true;
    ui.media = Some(Media { title: "Night ferry".into(), artist: "Halden".into(), playing: true });
    ui.notifications = Some(3);
    ui.set_clock(Some(chrono::NaiveDate::from_ymd_opt(2026, 11, 13).unwrap().and_hms_opt(14, 51, 0).unwrap()));
    ui
}

fn main() -> anyhow::Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target-notes".into()));
    std::fs::create_dir_all(&out)?;
    let mut gfx = Gfx::new()?;
    let mut text = Text::new();
    let t0 = Instant::now();
    let mut shoot = |name: String, ui: &mut LockUi, size, scale, ms| -> anyhow::Result<()> {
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
                let mut ui = lock(theme);
                setup(&mut ui, t0);
                shoot(format!("{name}{theme_suffix}{size_suffix}"), &mut ui, size, scale, ms)?;
            }
        }
        for (name, setup, ms) in STATES {
            let mut ui = lock(theme);
            setup(&mut ui, t0);
            shoot(format!("{name}{theme_suffix}"), &mut ui, FULL, 1.0, ms)?;
        }
    }

    // Under the pointer, and a power button that waits for its second press.
    let mut ui = lock(ThemeName::Lumen);
    typed(&mut ui, 10, t0);
    shoot("lock-armed".into(), &mut ui, FULL, 1.0, 0)?;
    ui.pointer_at(LockPointer::Press { x: 1860.0, y: 1038.0 }, FULL, t0);
    ui.pointer_at(LockPointer::Motion { x: 1182.0, y: 648.0 }, FULL, t0);
    assert_eq!(ui.spot_at(FULL, 1182.0, 648.0), Some(Spot::Submit));
    shoot("lock-armed".into(), &mut ui, FULL, 1.0, 400)?;
    for (name, size) in [("lock-1504x1003", (1504.0, 1003.0)), ("lock-1366x768", (1366.0, 768.0)), ("lock-portrait", (1080.0, 1920.0))] {
        let mut ui = lock(ThemeName::Lumen);
        typed(&mut ui, 10, t0);
        shoot(name.into(), &mut ui, size, if size.0 == 1504.0 { 1.5 } else { 1.0 }, 400)?;
    }
    Ok(())
}
