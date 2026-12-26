//! The dock's probes in the Classic design (the theme `ash`), as `08ac11d` had them: app buttons of
//! 40 with 4 between them, the glyph in fg for an app with a window and in fg-muted for a pinned
//! one that does not run, on a surface-2 plate when it has the focus. Left of the apps stands the
//! launcher button.

use ashd_tokens::Tokens;
use image::RgbaImage;

use super::{Expect, PINS, blobs, box_stats, button_centres};
use crate::check::{Layout, Report, hex, px, rgb};

/// Distance of two app buttons.
pub(super) const PITCH: i32 = 40 + 4;
/// From the first app button's centre to the launcher button's (20 + 10 + 1 + 10 + 18).
pub(crate) const LAUNCHER: i32 = 59;

fn row_blobs(img: &RgbaImage, lay: &Layout, t: &Tokens) -> Vec<(i32, i32)> {
    let c = &t.colors;
    let cy = lay.bar.y + lay.bar.h / 2;
    blobs(img, cy - 11, cy + 12, &[c.bg, c.surface, c.surface_2, c.line, c.frame].map(rgb))
}

/// The app buttons' centres; the launcher's glyph, the first of the row, is not one.
pub(super) fn dock_centres(img: &RgbaImage, lay: &Layout, t: &Tokens) -> Vec<i32> {
    // only the dock's own span of the bar, between the status block and the right end
    row_blobs(img, lay, t).into_iter().filter(|b| b.0 > 600 && b.1 < 1100).map(|b| (b.0 + b.1) / 2).skip(1).collect()
}

/// The dock probes for the current frame; `ex` says which pins have windows.
pub fn check_dock(img: &RgbaImage, lay: &Layout, t: &Tokens, ex: &Expect) -> Report {
    let mut r = Report::default();
    let c = &t.colors;
    let (surface, surface_2, fg, muted) = (rgb(c.surface), rgb(c.surface_2), rgb(c.fg), rgb(c.fg_muted));
    let cy = lay.bar.y + lay.bar.h / 2;
    let found = button_centres(&row_blobs(img, lay, t), PINS.len(), PITCH);
    let Some(centres) = found else {
        r.push("dock: the app buttons are found in the bottom row", false, format!("{} blobs one {} px apart", PINS.len(), PITCH), "none");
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
    use ashd_tokens::{Design, ThemeName};
    use image::Rgba;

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
        let x0 = 700;
        for (i, pin) in PINS.iter().enumerate() {
            let cx = x0 + i as i32 * PITCH;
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
    fn glyphs_and_colour_icons_are_told_apart_in_the_old_look() {
        for theme in ThemeName::ALL.into_iter().filter(|t| t.design() == Design::Classic) {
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
        img.put_pixel((700 + 4 * PITCH + 3) as u32, (cy + 2) as u32, Rgba([230, 40, 40, 255]));
        let f = failed(&check_dock(&img, &lay, t, &Expect::IDLE));
        assert!(f.iter().any(|m| m.contains("thunderbird")), "{f:?}");
        // the glyph where the colour icon belongs: the gimp button turned monochrome
        let (mut img, lay) = synth(theme, &Expect::IDLE, 0.6, |_, _| muted);
        let cx = 700 + (PINS.len() as i32 - 1) * PITCH;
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
}
