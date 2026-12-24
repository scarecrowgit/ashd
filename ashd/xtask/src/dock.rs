//! The dock fixture and its pixel checks (the app glyphs: det-15 and the `rice-icons` marks).
//!
//! Fixture (`install`): a user `shell.json` pinning the nine apps of the board, the task
//! monitor `btop`, fm and one app that matches nothing (`gimp`), and a desktop entry for each (in the session's
//! `XDG_DATA_HOME`) whose `Icon=` is the same four-colour PNG. A matched app must draw its
//! stroke glyph and ignore that icon; `gimp` must keep it. `kitty` and `zen-twilight` are
//! then started as windows (`--class`): kitty is focused, zen running, the rest idle.
//!
//! Checks (`check_dock`, run by `shot-check` per theme): find the app buttons in the bottom
//! row (a run of blobs one button pitch apart), then per button
//! - matched: every pixel of the glyph box lies on the line background -> state colour (the
//!   glyph is monochrome, anti-aliased only against its own background), the brightest pixel
//!   reaches fg for an app with a window and fg-muted for a pinned app that is not running
//!   ("Dock — several windows of one app"), the plate behind it is surface-2 when focused;
//! - unmatched: the box has colours that are on no such line (the application's icon).

use std::{fs, path::Path};

use anyhow::{Context, Result};
use image::{Rgba, RgbaImage};
use ashd_tokens::{DockVariant, Tokens};

use crate::check::{Layout, Report, hex, px, rgb};

/// A pinned app of the fixture: desktop id (= pin), window class, expected to draw a glyph.
#[derive(Clone, Copy, Debug)]
pub struct Pin {
    pub id: &'static str,
    pub class: &'static str,
    pub glyph: bool,
}

/// The dock of the fixture, in the order of the board's dock row (fm first), the Claude
/// desktop app, the task monitor and an app without a glyph last.
pub const PINS: [Pin; 12] = [
    Pin { id: "ashd-fm", class: "ashd-fm", glyph: true },
    Pin { id: "kitty", class: "kitty", glyph: true },
    Pin { id: "zen-twilight", class: "zen-twilight", glyph: true },
    Pin { id: "obsidian", class: "obsidian", glyph: true },
    Pin { id: "thunderbird", class: "thunderbird", glyph: true },
    Pin { id: "discord", class: "discord", glyph: true },
    Pin { id: "com.ayugram.desktop", class: "com.ayugram.desktop", glyph: true },
    Pin { id: "spotify", class: "spotify", glyph: true },
    Pin { id: "mpv", class: "mpv", glyph: true },
    Pin { id: "claude-desktop", class: "com.anthropic.Claude", glyph: true },
    Pin { id: "btop", class: "btop", glyph: true },
    Pin { id: "gimp", class: "gimp", glyph: false },
];

/// Index of the pin whose window is focused / merely running in the "states" phase.
pub const FOCUSED: usize = 1;
pub const RUNNING: usize = 2;

/// Write the fixture into the session root (`$root/home/...`, before the shell starts).
pub fn install(root: &Path) -> Result<()> {
    let home = root.join("home");
    let icon = home.join("icons/fixture.png");
    fs::create_dir_all(icon.parent().context("icon dir")?)?;
    // red | green over blue | yellow: colours no token has
    let colours = [[230, 40, 40], [40, 200, 60], [50, 80, 230], [240, 210, 40]];
    let png = RgbaImage::from_fn(64, 64, |x, y| {
        let c = colours[(y / 32 * 2 + x / 32) as usize];
        Rgba([c[0], c[1], c[2], 255])
    });
    png.save(&icon).context("writing the fixture icon")?;

    let apps = home.join(".local/share/applications");
    fs::create_dir_all(&apps)?;
    for p in PINS {
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName={id}\nExec=true\nIcon={icon}\nStartupWMClass={class}\n",
            id = p.id,
            icon = icon.display(),
            class = p.class
        );
        fs::write(apps.join(format!("{}.desktop", p.id)), entry)?;
    }
    let cfg = home.join(".config/ashd");
    fs::create_dir_all(&cfg)?;
    let dock: Vec<_> = PINS.iter().map(|p| format!("\"{}.desktop\"", p.id)).collect();
    fs::write(cfg.join("shell.json"), format!("{{ \"dock\": [{}] }}\n", dock.join(", ")))?;
    Ok(())
}

/// What the screenshot is expected to show.
#[derive(Clone, Copy, Debug)]
pub struct Expect {
    /// Pins (indices into [`PINS`]) with a window.
    pub running: &'static [usize],
    pub focused: Option<usize>,
}

impl Expect {
    pub const IDLE: Expect = Expect { running: &[], focused: None };
    pub const STATES: Expect = Expect { running: &[FOCUSED, RUNNING], focused: Some(FOCUSED) };
}

/// Button size and pitch of the dock row of `t` (frame::dock_app_size + the 4 px gap).
fn pitch(t: &Tokens) -> i32 {
    match t.shape.dock {
        DockVariant::Bar => 40 + 4,
        DockVariant::Split | DockVariant::Pill => 38 + 4,
    }
}

/// Column runs `[x0, x1]` with at least one pixel in rows `y0..y1` that is none of `skip`;
/// runs closer than 4 columns are one.
pub(crate) fn blobs(img: &RgbaImage, y0: i32, y1: i32, skip: &[[u8; 3]]) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = Vec::new();
    for x in 0..img.width() as i32 {
        let ink = (y0..y1).any(|y| px(img, x, y).is_some_and(|p| !skip.contains(&p)));
        if !ink {
            continue;
        }
        match out.last_mut() {
            Some(last) if x - last.1 <= 4 => last.1 = x,
            _ => out.push((x, x)),
        }
    }
    out
}

/// Centres of `n` consecutive blobs one `pitch` apart, if the row has such a run.
fn button_centres(blobs: &[(i32, i32)], n: usize, pitch: i32) -> Option<Vec<i32>> {
    let centres: Vec<i32> = blobs.iter().map(|b| (b.0 + b.1) / 2).collect();
    (0..centres.len()).find_map(|i| {
        let run: Vec<i32> = (0..n as i32)
            .map_while(|k| centres.iter().copied().find(|c| (c - (centres[i] + k * pitch)).abs() <= 3))
            .collect();
        (run.len() == n).then_some(run)
    })
}

#[derive(Debug, Default, PartialEq)]
pub struct BoxStats {
    /// Pixels that differ from the plate.
    pub ink: usize,
    /// Brightest ink along plate -> tint, 1.0 = the tint itself.
    pub tmax: f32,
    /// Largest per-channel distance of any pixel from the line plate -> tint.
    pub resid: i32,
    /// Pixels more than 6 off that line (colour that is not the tint).
    pub off_line: usize,
}

/// Statistics of the 21x21 box around (cx, cy) against the line `plate` -> `tint`.
pub fn box_stats(img: &RgbaImage, cx: i32, cy: i32, plate: [u8; 3], tint: [u8; 3]) -> BoxStats {
    let d = [0, 1, 2].map(|i| f32::from(tint[i]) - f32::from(plate[i]));
    let d2: f32 = d.iter().map(|v| v * v).sum::<f32>().max(1.0);
    let mut s = BoxStats::default();
    for y in cy - 10..=cy + 10 {
        for x in cx - 10..=cx + 10 {
            let Some(p) = px(img, x, y) else { continue };
            if p == plate {
                continue;
            }
            let v = [0, 1, 2].map(|i| f32::from(p[i]) - f32::from(plate[i]));
            let t = (v[0] * d[0] + v[1] * d[1] + v[2] * d[2]) / d2;
            let resid = (0..3).map(|i| (v[i] - t * d[i]).abs().round() as i32).max().unwrap_or(0);
            s.ink += 1;
            s.tmax = s.tmax.max(t);
            s.resid = s.resid.max(resid);
            s.off_line += usize::from(resid > 6);
        }
    }
    s
}

/// The dock probes for the current frame; `ex` says which pins have windows.
pub fn check_dock(img: &RgbaImage, lay: &Layout, t: &Tokens, ex: &Expect) -> Report {
    let mut r = Report::default();
    let c = &t.colors;
    let (bg, surface, surface_2, line, frame, fg, muted) =
        (rgb(c.bg), rgb(c.surface), rgb(c.surface_2), rgb(c.line), rgb(c.frame), rgb(c.fg), rgb(c.fg_muted));
    let cy = lay.bar.y + lay.bar.h / 2;
    let found = button_centres(&blobs(img, cy - 11, cy + 12, &[bg, surface, surface_2, line, frame]), PINS.len(), pitch(t));
    let Some(centres) = found else {
        r.push("dock: the app buttons are found in the bottom row", false, format!("{} blobs one {} px apart", PINS.len(), pitch(t)), "none");
        return r;
    };
    r.push("dock: the app buttons are found in the bottom row", true, "", format!("{} buttons, x {}..{}", centres.len(), centres[0], centres[centres.len() - 1]));
    for (i, (pin, &cx)) in PINS.iter().zip(&centres).enumerate() {
        let running = ex.running.contains(&i);
        let focused = ex.focused == Some(i);
        let plate_want = if focused { surface_2 } else { surface };
        let plate = px(img, cx - 15, cy).unwrap_or([0, 0, 0]);
        let tint = if running || focused { fg } else { muted };
        let state = if focused { "focused" } else if running { "running" } else { "idle" };
        let name = format!("dock: {} ({state})", pin.id);
        let plate_ok = plate == plate_want;
        // an idle colour icon is drawn at 55 % opacity: it is judged only on having colour
        let s = box_stats(img, cx, cy, plate_want, tint);
        if pin.glyph {
            let tint_ok = (0.75..=1.04).contains(&s.tmax);
            let ok = plate_ok && s.ink >= 25 && s.resid <= 3 && tint_ok;
            r.push(
                format!("{name}: monochrome glyph in {}", if tint == fg { "fg" } else { "fg-muted" }),
                ok,
                format!("plate {}, >= 25 px on the line to {}, brightest 0.75..1.04, off-line <= 3", hex(plate_want), hex(tint)),
                format!("plate {}, {} px, brightest {:.2}, off-line {}", hex(plate), s.ink, s.tmax, s.resid),
            );
        } else {
            let ok = plate_ok && s.off_line >= 20;
            r.push(
                format!("{name}: keeps its colour icon"),
                ok,
                format!("plate {}, >= 20 px of colour", hex(plate_want)),
                format!("plate {}, {} px of colour", hex(plate), s.off_line),
            );
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use ashd_tokens::ThemeName;

    use super::*;
    use crate::check::layout_for;

    /// A synthetic bottom row: surface, PINS.len() buttons, a 15x15 "glyph" per button
    /// blended `cover` toward the state colour; the last one a four-colour square.
    fn synth(theme: ThemeName, ex: &Expect, cover: f32, glyph_colour: impl Fn(usize, bool) -> [u8; 3]) -> (RgbaImage, Layout) {
        let t = ashd_tokens::tokens(theme);
        let lay = layout_for(t, 1920, 1080);
        let c = &t.colors;
        let (surface, surface_2) = (rgb(c.surface), rgb(c.surface_2));
        let mut img = RgbaImage::from_pixel(1920, 1080, Rgba([surface[0], surface[1], surface[2], 255]));
        let cy = lay.bar.y + lay.bar.h / 2;
        let pitch = pitch(t);
        let x0 = 700;
        for (i, pin) in PINS.iter().enumerate() {
            let cx = x0 + i as i32 * pitch;
            let plate = if ex.focused == Some(i) { surface_2 } else { surface };
            for y in cy - 17..cy + 17 {
                for x in cx - 17..cx + 17 {
                    img.put_pixel(x as u32, y as u32, Rgba([plate[0], plate[1], plate[2], 255]));
                }
            }
            let tint = glyph_colour(i, ex.running.contains(&i));
            for y in cy - 8..cy + 8 {
                for x in cx - 8..cx + 8 {
                    let p = if pin.glyph {
                        // the ring of the glyph at partial coverage, solid in the middle row
                        let a = if y == cy { 1.0 } else { cover };
                        [0, 1, 2].map(|k| (f32::from(plate[k]) + a * (f32::from(tint[k]) - f32::from(plate[k]))).round() as u8)
                    } else {
                        [[230, 40, 40], [40, 200, 60], [50, 80, 230], [240, 210, 40]][((y >= cy) as usize) * 2 + (x >= cx) as usize]
                    };
                    img.put_pixel(x as u32, y as u32, Rgba([p[0], p[1], p[2], 255]));
                }
            }
        }
        (img, lay)
    }

    fn failed(r: &Report) -> Vec<String> {
        r.checks.iter().filter(|c| !c.ok).map(|c| format!("{}: {}", c.name, c.actual)).collect()
    }

    #[test]
    fn glyphs_and_colour_icons_are_told_apart_in_every_theme() {
        for theme in ThemeName::ALL {
            let t = ashd_tokens::tokens(theme);
            let tint = |_, running: bool| if running { rgb(t.colors.fg) } else { rgb(t.colors.fg_muted) };
            for ex in [Expect::IDLE, Expect::STATES] {
                let (img, lay) = synth(theme, &ex, 0.6, tint);
                let r = check_dock(&img, &lay, t, &ex);
                assert!(failed(&r).is_empty(), "{theme}: {:?}", failed(&r));
                assert_eq!(r.checks.len(), PINS.len() + 1);
            }
        }
    }

    #[test]
    fn a_wrong_state_colour_a_stray_hue_and_a_missing_glyph_fail() {
        let theme = ThemeName::Ash;
        let t = ashd_tokens::tokens(theme);
        let (fg, muted) = (rgb(t.colors.fg), rgb(t.colors.fg_muted));
        // running apps drawn muted
        let (img, lay) = synth(theme, &Expect::STATES, 0.6, |_, _| muted);
        let f = failed(&check_dock(&img, &lay, t, &Expect::STATES));
        assert!(f.iter().any(|m| m.contains("kitty (focused)")) && f.iter().any(|m| m.contains("zen-twilight (running)")), "{f:?}");
        // idle apps drawn in fg are wrong too: a pinned app that is not running is fg-muted
        let (img, lay) = synth(theme, &Expect::IDLE, 0.6, |_, _| fg);
        let f = failed(&check_dock(&img, &lay, t, &Expect::IDLE));
        assert!(f.iter().any(|m| m.contains("obsidian (idle)")), "{f:?}");
        // ... and the state colours pass
        let state = |_, running: bool| if running { fg } else { muted };
        let (img, lay) = synth(theme, &Expect::STATES, 0.6, state);
        assert!(failed(&check_dock(&img, &lay, t, &Expect::STATES)).is_empty());
        // a colour icon where a glyph belongs
        let (mut img, lay) = synth(theme, &Expect::IDLE, 0.6, |_, _| muted);
        let cy = lay.bar.y + lay.bar.h / 2;
        img.put_pixel((700 + 4 * pitch(t) + 3) as u32, (cy + 2) as u32, Rgba([230, 40, 40, 255]));
        let f = failed(&check_dock(&img, &lay, t, &Expect::IDLE));
        assert!(f.iter().any(|m| m.contains("thunderbird")), "{f:?}");
        // the glyph where the colour icon belongs: the gimp button turned monochrome
        let (mut img, lay) = synth(theme, &Expect::IDLE, 0.6, |_, _| muted);
        let cx = 700 + (PINS.len() as i32 - 1) * pitch(t);
        for y in cy - 8..cy + 8 {
            for x in cx - 8..cx + 8 {
                img.put_pixel(x as u32, y as u32, Rgba([fg[0], fg[1], fg[2], 255]));
            }
        }
        let f = failed(&check_dock(&img, &lay, t, &Expect::IDLE));
        assert!(f.iter().any(|m| m.contains("gimp")), "{f:?}");
        // no dock at all
        let (img, lay) = synth(theme, &Expect::IDLE, 0.6, |_, _| fg);
        let blank = RgbaImage::from_pixel(img.width(), img.height(), Rgba([0x16, 0x16, 0x15, 255]));
        assert!(!failed(&check_dock(&blank, &lay, t, &Expect::IDLE)).is_empty());
    }

    #[test]
    fn the_fixture_is_written_where_the_shell_reads_it() {
        let dir = tempfile::tempdir().unwrap();
        install(dir.path()).unwrap();
        let cfg = fs::read_to_string(dir.path().join("home/.config/ashd/shell.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&cfg).unwrap();
        assert_eq!(v["dock"].as_array().unwrap().len(), PINS.len());
        let entry = fs::read_to_string(dir.path().join("home/.local/share/applications/zen-twilight.desktop")).unwrap();
        assert!(entry.contains("StartupWMClass=zen-twilight") && entry.contains("fixture.png"), "{entry}");
        assert!(dir.path().join("home/icons/fixture.png").exists());
    }
}
