//! `cargo xtask fullscreen`: the shell next to the compositor's fullscreen handling (the ashd
//! niri fork: `fullscreen-workspaces`, `edge-reveal`, `create-workspaces-by-index`; set
//! `NIRI=` the fork's binary). A nested session with `assets/nested-niri-fullscreen.kdl`, the
//! shell, and a `kitty` window:
//!
//! 1. the window goes fullscreen: niri lists a workspace with `fullscreen_origin_id` /
//!    `fullscreen_window_id` and `idx` 0; the rail and the bar are covered (the compositor
//!    does it, the shell does not blank anything);
//!    the OSD and a toast (overlay layer) still show over the window;
//! 2. the pointer stops at the left edge for a moment: nothing (the rail waits `left-dwell-ms`, so
//!    that it does not cover the left sidebar of a fullscreen app); it rests there: the rail
//!    slides in over the window with its real content (the desk and the compact app entry, whose
//!    tick is lit); at the bottom edge: the bar, after the shorter `dwell-ms`, with the status block exactly as before and one pressed fullscreen button where
//!    the strip | canvas switch is;
//! 3. the pointer leaves: both go again; `ashd scratch open` shows the scratchpad over the
//!    window (overlay layer), `close` takes it away; leaving fullscreen puts everything back;
//! 4. a toast stands next to what is on screen: in every order of reveals (bar, rail, both, the
//!    pointer resting until its cursor hides, a hold by the keyboard or a popup, fullscreen entered
//!    from the bar or the rail) the place of the toast is compared with the panels in the same picture.
//!    `--only edges` runs this part alone.
//!
//! Screenshots land in `target-notes/fullscreen-<step>.png`.

use std::{fs, path::PathBuf, process::ExitCode, time::{Duration, Instant}};

use anyhow::{Context, Result, bail};
use ashd_tokens::ThemeName;
use clap::Args;
use image::RgbaImage;

use crate::{
    check::each_theme,
    harness::{self, Harness},
    nested::{StartOpts, parse_size},
    probes::{self, Rect},
    shot::{self, Via},
    util,
};

#[derive(Args)]
pub struct FullscreenArgs {
    /// Theme to run in: ash, lumen, or `all` (one after the other, a session each).
    #[arg(long, default_value = "all")]
    pub theme: String,
    #[arg(long, default_value = "1920x1080")]
    pub size: String,
    /// Do not `cargo build -p ashd-shell -p ashd-cli` first.
    #[arg(long)]
    pub no_build: bool,
    #[arg(long, value_enum, default_value = "grim")]
    pub via: Via,
    /// A niri config to use instead of `assets/nested-niri-fullscreen.kdl`.
    #[arg(long)]
    pub niri_config: Option<PathBuf>,
    /// Only this part: `edges` (where a toast stands while the bar and the rail come and go).
    #[arg(long)]
    pub only: Option<String>,
}

impl FullscreenArgs {
    pub fn defaults() -> Self {
        Self { theme: "all".into(), size: "1920x1080".into(), no_build: false, via: Via::Grim, niri_config: None, only: None }
    }
}

pub fn dispatch(args: FullscreenArgs) -> Result<ExitCode> {
    Ok(if run(&args)? { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

/// `dwell-ms` and `left-dwell-ms` of `assets/nested-niri-fullscreen.kdl`.
const BAR_DWELL_MS: u128 = 150;
const RAIL_DWELL_MS: u128 = 600;

/// The scratchpad column (attached Ash: 340 wide, full height above the bar).
const SCRATCH: Rect = (1580, 0, 340, 1034);
/// The rail column.
const RAIL: Rect = (0, 0, 64, 1034);
/// The status block of the bar without the time (the pointer rests at the middle of the bar).
const STATUS: Rect = (80, 1036, 540, 44);
const TOAST: Rect = (0, 860, 420, 170);

fn crop(f: &RgbaImage, r: Rect) -> RgbaImage {
    image::imageops::crop_imm(f, r.0, r.1, r.2, r.3).to_image()
}

/// Pixels of `r` that differ between `a` and `b` (any channel by more than 2).
fn changed(a: &RgbaImage, b: &RgbaImage, r: Rect) -> usize {
    crop(a, r).as_raw().chunks_exact(4).zip(crop(b, r).as_raw().chunks_exact(4)).filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 2)).count()
}

/// Pixels of `r` close to `theme`'s accent colour.
fn accent(f: &RgbaImage, r: Rect, theme: ThemeName) -> usize {
    let a = crate::check::rgb(ashd_tokens::tokens(theme).colors.accent);
    crop(f, r).as_raw().chunks_exact(4).filter(|p| p.iter().zip(a).all(|(x, y)| x.abs_diff(y) < 12)).count()
}

/// The box of what differs between `a` and `b` in `r`.
fn changed_box(a: &RgbaImage, b: &RgbaImage, r: Rect) -> Option<Rect> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in r.1..r.1 + r.3 {
        for x in r.0..r.0 + r.2 {
            if a.get_pixel(x, y).0.iter().zip(b.get_pixel(x, y).0).any(|(p, q)| p.abs_diff(q) > 40) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    (x1 > x0 && y1 > y0).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

/// Is `r` one flat colour (nothing of the shell drawn over the window)?
fn flat(f: &RgbaImage, r: Rect) -> bool {
    let c = crop(f, r);
    let first = *c.get_pixel(0, 0);
    c.pixels().all(|p| p.0.iter().zip(first.0.iter()).all(|(x, y)| x.abs_diff(*y) <= 2))
}

/// When a panel came in, in ms, as far as pictures taken one after the other can tell.
struct Reveal {
    /// The last picture without the panel was begun this long after the pointer was at the edge.
    out_until: u128,
    /// The first picture with the panel was finished this long after the pointer began to move.
    in_by: u128,
}

struct Run<'a> {
    h: &'a mut Harness,
    notes: PathBuf,
    theme: ThemeName,
    n: usize,
    /// Where the pointer is (relative moves from here: going through a corner would rest it at an edge).
    pos: (i32, i32),
    rows: Vec<(String, bool, String)>,
    /// Steps that this niri is too old for.
    known: usize,
}

impl Run<'_> {
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        let detail = detail.into();
        println!("  {} {name}: {detail}", if ok { "PASS" } else { "FAIL" });
        self.rows.push((name.to_string(), ok, detail));
    }

    /// A settled screenshot saved as `fullscreen-<theme>-<n>-<name>.png`.
    fn shot(&mut self, name: &str) -> Result<RgbaImage> {
        self.n += 1;
        let p = self.notes.join(format!("fullscreen-{}-{:02}-{name}.png", self.theme, self.n));
        shot::capture_settled(&self.h.session, &p, self.h.via, Duration::from_secs(6))
    }

    fn tool(&self, env: &str, bin: &str, args: &[&str]) -> Result<String> {
        let path = util::resolve_tool(env, bin, bin)?;
        let mut cmd = self.h.session.command(path);
        cmd.args(args);
        let c = util::run_captured(cmd, Duration::from_secs(10))?;
        if c.code != Some(0) {
            bail!("{bin} {}: exit {:?}: {}", args.join(" "), c.code, c.stderr.trim());
        }
        Ok(c.stdout)
    }

    /// The pointer to `(x, y)`: the first time from the corner, then relative to where it is
    /// (`x` 0 / `y` 1079 and the far sides overshoot, so they clamp to the edge).
    fn pointer(&mut self, x: i32, y: i32) -> Result<()> {
        if self.pos == (0, 0) {
            self.tool("WLRCTL", "wlrctl", &["pointer", "move", "-5000", "-5000"])?;
        }
        let (dx, dy) = (if x <= 0 { -5000 } else { x - self.pos.0 }, if y >= 1079 { 5000 } else { y - self.pos.1 });
        self.tool("WLRCTL", "wlrctl", &["pointer", "move", &dx.to_string(), &dy.to_string()])?;
        self.pos = (x.max(0), y.min(1079));
        Ok(())
    }

    /// The pointer to `(x, y)` at an edge, then pictures of `r` until it differs from `covered`
    /// (the slide itself is instant here: animations are off). `None`: not within 3 s.
    fn reveal(&mut self, x: i32, y: i32, covered: &RgbaImage, r: Rect) -> Result<Option<Reveal>> {
        let grim = util::resolve_tool("GRIM", "grim", "grim")?;
        let png = self.h.session.root.join("reveal.png");
        let before = crop(covered, r);
        let full = (0, 0, r.2, r.3);
        let start = Instant::now();
        self.pointer(x, y)?;
        let there = Instant::now();
        let mut out_until = 0;
        while there.elapsed() < Duration::from_secs(3) {
            let begun = there.elapsed().as_millis();
            let mut cmd = self.h.session.command(&grim);
            cmd.env("WAYLAND_DISPLAY", &self.h.session.parent_display);
            cmd.args(["-l", "0", "-g", &format!("{},{} {}x{}", r.0, r.1, r.2, r.3)]).arg(&png);
            let c = util::run_captured(cmd, Duration::from_secs(10))?;
            if c.code != Some(0) {
                bail!("grim: exit {:?}: {}", c.code, c.stderr.trim());
            }
            let in_by = start.elapsed().as_millis();
            if changed(&before, &shot::load(&png)?, full) > 300 {
                return Ok(Some(Reveal { out_until, in_by }));
            }
            out_until = begun;
        }
        Ok(None)
    }

    fn niri_json(&self, what: &str) -> Result<serde_json::Value> {
        let out = self.tool("NIRI", "niri", &["msg", "--json", what])?;
        serde_json::from_str(out.trim()).with_context(|| format!("niri msg --json {what}: {out}"))
    }

    /// The fullscreen workspaces niri reports: (id, idx, origin, window).
    fn fullscreen_workspaces(&self) -> Result<Vec<(u64, u64, u64, Option<u64>)>> {
        let v = self.niri_json("workspaces")?;
        Ok(v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|w| {
                        let origin = w.get("fullscreen_origin_id")?.as_u64()?;
                        Some((w["id"].as_u64()?, w["idx"].as_u64()?, origin, w.get("fullscreen_window_id").and_then(|x| x.as_u64())))
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    fn fullscreen_toggle(&self) -> Result<()> {
        self.tool("NIRI", "niri", &["msg", "action", "fullscreen-window"]).map(|_| ())
    }
}

/// Steps that need niri to say which edges are revealed (`EdgeRevealChanged`): the panel comes or
/// stays without any event for the shell. With an older niri the toast may stand wrong there.
const NEEDS_NIRI: [&str; 10] = [
    "bar then rail, the toast",
    "the bottom left corner, the toast",
    "bar, fullscreen under a hidden cursor at the edge",
    "rail, fullscreen under a hidden cursor at the edge",
    "bar, a popup came and went under a hidden cursor",
    "rail, a popup came and went under a hidden cursor",
    "bar, the overview closed over it",
    "rail, the overview closed over it",
    "fullscreen from the bar's edge",
    "rail, revealed under an open popup",
];

/// Which of the two panels: the bar, the rail.
type Panels = (bool, bool);

fn panels(p: Panels) -> &'static str {
    match p {
        (false, false) => "neither",
        (true, false) => "the bar",
        (false, true) => "the rail",
        (true, true) => "both",
    }
}

/// A toast's picture in the corner of the screen, to find it again in another one.
struct Corner {
    covered: RgbaImage,
    toast: RgbaImage,
    at: Rect,
    bar_h: u32,
    /// The old look's toasts stand 10 px from the left edge whether the rail is there or not.
    beside_rail: bool,
    /// niri says which edges are revealed.
    told: bool,
}

/// The rail and the bar where no toast reaches in any of its places.
const RAIL_TOP: Rect = (0, 60, 64, 300);
const BAR_END: Rect = (1400, 1040, 520, 40);
/// How far a toast goes to the right for the rail (76 to 12 px).
const FOR_THE_RAIL: u32 = 64;

impl Corner {
    /// The place that goes with the panels in sight.
    fn beside(&self, shown: Panels) -> Panels {
        (shown.0, shown.1 && self.beside_rail)
    }

    /// What is on screen, and what the toast makes room for (`None`: not at one of the four places).
    fn read(&self, f: &RgbaImage) -> (Panels, Option<Panels>) {
        let shown = (changed(&self.covered, f, BAR_END) > 300, changed(&self.covered, f, RAIL_TOP) > 300);
        let place = [(false, false), (true, false), (false, true), (true, true)].into_iter().find(|(bar, rail)| {
            let (x, y) = (self.at.0 + if *rail { FOR_THE_RAIL } else { 0 }, self.at.1 - if *bar { self.bar_h } else { 0 });
            let here = crop(f, (x, y, self.at.2, self.at.3));
            let same = here.pixels().zip(self.toast.pixels()).filter(|(a, b)| a.0.iter().zip(b.0).all(|(p, q)| p.abs_diff(q) < 12)).count();
            same * 100 > here.pixels().len() * 96
        });
        (shown, place)
    }
}

/// Where the pointer rests: the middle of the screen, the edges, and on the panels but off the edge.
const AWAY: (i32, i32) = (960, 540);
const AT_LEFT: (i32, i32) = (0, 500);
const AT_BOTTOM: (i32, i32) = (960, 1079);
const ON_RAIL: (i32, i32) = (32, 500);
const ON_BAR: (i32, i32) = (960, 1060);
/// Longer than a reveal, the hide delay and the way of the toast.
const SETTLE: u64 = 1300;
/// Longer than `cursor { hide-after-inactive-ms }`: a hidden cursor has left every surface.
const CURSOR_GONE: u64 = 4300;

impl Run<'_> {
    fn go(&mut self, to: (i32, i32), wait: u64) -> Result<()> {
        self.pointer(to.0, to.1)?;
        util::sleep_ms(wait);
        Ok(())
    }

    fn toast(&self) -> Result<String> {
        let notify = util::find_in_path("notify-send").context("notify-send is not on PATH")?;
        let mut cmd = self.h.session.command(notify);
        cmd.args(["-p", "-t", "0", "-a", "fullscreen", "A toast", "makes room for the bar and the rail"]);
        let id = util::run_captured(cmd, Duration::from_secs(10))?.stdout.trim().to_string();
        util::sleep_ms(900);
        Ok(id)
    }

    fn close_toast(&self, id: &str) -> Result<()> {
        self.tool(
            "GDBUS",
            "gdbus",
            &["call", "--session", "--dest", "org.freedesktop.Notifications", "--object-path", "/org/freedesktop/Notifications", "--method", "org.freedesktop.Notifications.CloseNotification", id],
        )?;
        util::sleep_ms(500);
        Ok(())
    }

    fn edge_check(&mut self, corner: &Corner, name: &str, ok: bool, detail: String) {
        if !ok && !corner.told && NEEDS_NIRI.iter().any(|n| name.starts_with(n)) {
            println!("  KNOWN edges: {name}: {detail}; this niri does not say which edges are revealed");
            self.known += 1;
        } else {
            self.check(&format!("edges: {name}"), ok, detail);
        }
    }

    /// `want` is on screen, and the toast stands next to it.
    fn agree(&mut self, corner: &Corner, name: &str, want: Panels) -> Result<()> {
        let slug: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let f = self.shot(&format!("edges-{slug}"))?;
        let (shown, place) = corner.read(&f);
        self.edge_check(
            corner,
            name,
            shown == want && place == Some(corner.beside(shown)),
            format!("on screen: {}{}; the toast makes room for {}", panels(shown), if shown == want { String::new() } else { format!(" (expected {})", panels(want)) }, place.map_or("something else", panels)),
        );
        Ok(())
    }

    fn log_len(&self) -> usize {
        fs::read_to_string(&self.h.shell_log).map_or(0, |log| log.len())
    }

    /// Both panels stay in sight for the next second, and the toast next to them in every picture;
    /// nor did the shell send it to the corner between two (`from`: the length of its log before).
    fn stays(&mut self, corner: &Corner, name: &str, from: usize) -> Result<()> {
        let path = self.h.session.root.join("stays.png");
        let want = corner.beside((true, true));
        let (mut places, start) = (Vec::new(), Instant::now());
        while start.elapsed() < Duration::from_secs(1) {
            self.h.screenshot(&path)?;
            places.push(corner.read(&shot::load(&path)?).1);
        }
        let log = fs::read_to_string(&self.h.shell_log)?;
        let lines: Vec<&str> = log.get(from..).unwrap_or_default().lines().filter(|l| l.contains("edges: covered")).collect();
        let away = lines.iter().find(|l| l.contains("bar false") || l.contains("rail false"));
        let off = places.iter().filter(|p| **p != Some(want)).count();
        self.check(
            &format!("edges: {name}"),
            off == 0 && places.len() > 3 && away.is_none(),
            format!("{} pictures, the toast elsewhere in {off}; {}", places.len(), away.map_or("the shell never let a panel go".into(), |l| format!("the shell: {l}"))),
        );
        Ok(())
    }

    /// The other cards that stand next to the panels: the OSD and the capture's.
    fn others(&mut self, corner: &Corner, name: &str, want: Panels) -> Result<()> {
        let slug: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let bar_top = 1080 - corner.bar_h;
        // The old look has the OSD 24 px over the bar and its card at the right, over the bar's place always.
        let (osd_gap, left, card_at) = match (self.theme, want.1) {
            (ThemeName::Lumen, true) => (12, 76, (0, 700, 600, bar_top - 700)),
            (ThemeName::Lumen, false) => (12, 12, (0, 700, 600, bar_top - 700)),
            _ => (24, 1520, (1400, 700, 520, bar_top - 700)),
        };
        let before = self.shot(&format!("edges-{slug}-without"))?;
        let _ = self.h.ashd(&["osd", "volume", "+5"])?;
        util::sleep_ms(700);
        let with = self.shot(&format!("edges-{slug}-osd"))?;
        let there = changed_box(&before, &with, (500, 700, 900, 380));
        let ok = there.is_some_and(|b| (b.1 + b.3).abs_diff(bar_top - osd_gap) <= 1);
        self.check(&format!("edges: {name}, the OSD"), ok, format!("it is {there:?}, beside {} it ends at y {}", panels(want), bar_top - osd_gap));
        util::sleep_ms(2500);

        self.h.ashd(&["screenshot", "--output"])?;
        util::sleep_ms(1500);
        crate::keys::Keyboard::connect(&self.h.session)?.run("return")?;
        util::sleep_ms(1500);
        // (its line runs: no two pictures of it are the same)
        self.n += 1;
        let p = self.notes.join(format!("fullscreen-{}-{:02}-edges-{slug}-saved.png", self.theme, self.n));
        self.h.screenshot(&p)?;
        let f = shot::load(&p)?;
        let card = changed_box(&before, &f, card_at);
        self.check(
            &format!("edges: {name}, the capture's card"),
            card.is_some_and(|b| b.0.abs_diff(left) <= 1 && b.1 + b.3 < bar_top),
            format!("it is {card:?}, beside {} it begins at x {left} and ends over y {bar_top}", panels(want)),
        );
        util::sleep_ms(6000);
        Ok(())
    }

    /// The panels the shell takes for shown, from the last line of its log about them.
    fn shell_says(&self) -> Option<Panels> {
        let log = fs::read_to_string(&self.h.shell_log).ok()?;
        let line = log.lines().rev().find(|l| l.contains("edges: covered"))?;
        Some((line.contains("bar true"), line.contains("rail true")))
    }

    /// The same while a popup is open: no toast is drawn then, but the shell must go on knowing.
    fn agree_under_popup(&mut self, corner: &Corner, name: &str, want: Panels) -> Result<()> {
        let slug: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let f = self.shot(&format!("edges-{slug}"))?;
        let (shown, says) = (corner.read(&f).0, self.shell_says());
        self.edge_check(
            corner,
            name,
            shown == want && says == Some(shown),
            format!("on screen: {}{}; the shell knows of {}", panels(shown), if shown == want { String::new() } else { format!(" (expected {})", panels(want)) }, says.map_or("nothing", panels)),
        );
        Ok(())
    }

    /// `path` (each a place and how long to rest there), with a toast that is there before and one
    /// that comes after.
    fn order(&mut self, corner: &Corner, name: &str, path: &[((i32, i32), u64)], want: Panels) -> Result<()> {
        for before in [true, false] {
            self.go(AWAY, SETTLE)?;
            let mut id = if before { Some(self.toast()?) } else { None };
            for (to, wait) in path {
                self.go(*to, *wait)?;
            }
            if id.is_none() {
                id = Some(self.toast()?);
            }
            self.agree(corner, &format!("{name}, the toast {}", if before { "before" } else { "after" }), want)?;
            if before {
                self.go(AWAY, SETTLE)?;
                self.agree(corner, &format!("{name}, then away"), (false, false))?;
            }
            self.close_toast(&id.unwrap_or_default())?;
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<bool> {
        let panics = self.h.panics();
        self.check("no panic in the shell log", panics.is_empty(), panics.first().cloned().unwrap_or_default());
        self.h.save_log(&format!("fullscreen-{}-shell.log", self.theme));
        let failed = self.rows.iter().filter(|r| !r.1).count();
        println!("\nfullscreen: {} checks, {failed} failed, {} known with an older niri", self.rows.len() + self.known, self.known);
        Ok(failed == 0)
    }

    /// The compositor's animations on (as in the generated config) or off.
    fn slides(&self, on: bool) -> Result<()> {
        let path = self.h.session.root.join("niri.kdl");
        let (off, slow) = ("animations {\n    off\n}", "animations {\n}");
        let text = fs::read_to_string(&path)?;
        fs::write(&path, if on { text.replacen(off, slow, 1) } else { text.replacen(slow, off, 1) })?;
        util::sleep_ms(1000);
        Ok(())
    }

    /// The window is fullscreen and nothing else is there. The panels really slide here: one that
    /// comes back before it was all the way out never lost the pointer.
    fn edges(&mut self) -> Result<()> {
        self.slides(true)?;
        self.edge_orders()?;
        self.slides(false)
    }

    fn edge_orders(&mut self) -> Result<()> {
        println!("== a toast next to what is on screen ==");
        self.go(AWAY, SETTLE)?;
        let covered = self.shot("edges-covered")?;
        let id = self.toast()?;
        let with = self.shot("edges-corner")?;
        let Some(b) = changed_box(&covered, &with, (0, 700, 600, 380)) else { bail!("no toast in the corner") };
        // (its frame and shadow stay out)
        let at = (b.0 + 16, b.1 + 16, b.2 - 32, b.3 - 32);
        let told = self.niri_json("edge-reveal").is_ok();
        println!("  this niri {} which edges are revealed", if told { "says" } else { "does not say" });
        let bar_h = ashd_tokens::tokens(self.theme).shape.dock_height.round() as u32;
        let corner = Corner { covered, toast: crop(&with, at), at, bar_h, beside_rail: self.theme == ThemeName::Lumen, told };
        self.close_toast(&id)?;

        self.order(&corner, "bar", &[(AT_BOTTOM, SETTLE)], (true, false))?;
        self.order(&corner, "bar, on it", &[(AT_BOTTOM, 600), (ON_BAR, SETTLE)], (true, false))?;
        self.order(&corner, "rail", &[(AT_LEFT, SETTLE)], (false, true))?;
        self.order(&corner, "rail, on it", &[(AT_LEFT, 900), (ON_RAIL, SETTLE)], (false, true))?;
        self.order(&corner, "rail then bar", &[(AT_LEFT, 1000), (AT_BOTTOM, SETTLE)], (true, true))?;
        self.order(&corner, "bar then rail", &[(AT_BOTTOM, 600), ((0, 1060), SETTLE)], (true, true))?;
        self.order(&corner, "the bottom left corner", &[((0, 1079), SETTLE)], (true, true))?;
        self.order(&corner, "bar, the cursor hides at the edge", &[(AT_BOTTOM, CURSOR_GONE)], (true, false))?;
        self.order(&corner, "rail, the cursor hides at the edge", &[(AT_LEFT, CURSOR_GONE)], (false, true))?;
        self.order(&corner, "rail, the cursor hides on it", &[(AT_LEFT, 900), (ON_RAIL, CURSOR_GONE)], (false, true))?;

        for (name, edge, want) in [("bar", AT_BOTTOM, (true, false)), ("rail", AT_LEFT, (false, true))] {
            // A hidden cursor keeps its surface until something changes under it; then it has none,
            // and only a movement gives it one again. The edge counts all the same.
            self.go(AWAY, SETTLE)?;
            self.fullscreen_toggle()?;
            util::sleep_ms(SETTLE);
            self.go(edge, CURSOR_GONE)?;
            self.fullscreen_toggle()?;
            util::sleep_ms(SETTLE);
            let id = self.toast()?;
            self.agree(&corner, &format!("{name}, fullscreen under a hidden cursor at the edge"), want)?;
            self.go(AWAY, SETTLE)?;
            self.agree(&corner, &format!("{name}, fullscreen under a hidden cursor, then away"), (false, false))?;
            self.go(edge, CURSOR_GONE)?;
            self.h.ashd(&["quick-settings", "--open"])?;
            util::sleep_ms(700);
            self.h.ashd(&["quick-settings", "--close"])?;
            util::sleep_ms(SETTLE);
            self.agree(&corner, &format!("{name}, a popup came and went under a hidden cursor"), want)?;
            self.go(AWAY, SETTLE)?;
            self.agree(&corner, &format!("{name}, a popup came and went, then away"), (false, false))?;
            for _ in 0..2 {
                self.tool("NIRI", "niri", &["msg", "action", "toggle-overview"])?;
                util::sleep_ms(900);
                self.go(edge, 100)?;
            }
            util::sleep_ms(SETTLE);
            self.agree(&corner, &format!("{name}, the overview closed over it"), want)?;
            self.close_toast(&id)?;
        }


        if corner.told {
            self.go(AWAY, SETTLE)?;
            self.go((0, 1079), SETTLE)?;
            self.others(&corner, "the bottom left corner", (true, true))?;
        }

        for (name, from, back, want) in [
            ("from the bar's edge", AT_BOTTOM, AT_BOTTOM, (true, false)),
            ("from the bar", ON_BAR, AT_BOTTOM, (true, false)),
            ("from the rail's edge", AT_LEFT, AT_LEFT, (false, true)),
            ("from the rail", ON_RAIL, AT_LEFT, (false, true)),
        ] {
            self.go(AWAY, SETTLE)?;
            self.fullscreen_toggle()?;
            util::sleep_ms(SETTLE);
            self.go(from, 700)?;
            self.fullscreen_toggle()?;
            util::sleep_ms(SETTLE);
            let id = self.toast()?;
            self.agree(&corner, &format!("fullscreen {name}"), if from == back { want } else { (false, false) })?;
            if from == AT_BOTTOM && corner.told {
                self.others(&corner, "fullscreen from the bar's edge", want)?;
            }
            self.go(back, SETTLE)?;
            self.agree(&corner, &format!("fullscreen {name}, at the edge"), want)?;
            self.go(AWAY, SETTLE)?;
            self.agree(&corner, &format!("fullscreen {name}, then away"), (false, false))?;
            self.close_toast(&id)?;
        }

        let id = self.toast()?;
        self.go(AT_LEFT, 1000)?;
        self.h.ashd(&["scratch", "open"])?;
        util::sleep_ms(1000);
        self.go(AWAY, SETTLE)?;
        self.agree(&corner, "rail, held by the scratchpad's keyboard", (false, true))?;
        self.h.ashd(&["scratch", "close"])?;
        util::sleep_ms(SETTLE);
        self.agree(&corner, "the scratchpad closed", (false, false))?;

        for (name, edge, want) in [("bar", AT_BOTTOM, (true, false)), ("rail", AT_LEFT, (false, true))] {
            self.go(edge, 1000)?;
            self.h.ashd(&["quick-settings", "--open"])?;
            util::sleep_ms(700);
            self.go(AWAY, SETTLE)?;
            self.agree_under_popup(&corner, &format!("{name}, held by an open popup"), want)?;
            self.h.ashd(&["quick-settings", "--close"])?;
            util::sleep_ms(SETTLE);
            self.agree(&corner, &format!("{name}, the popup closed"), (false, false))?;
        }
        self.h.ashd(&["quick-settings", "--open"])?;
        util::sleep_ms(700);
        self.go(AT_LEFT, SETTLE)?;
        self.agree_under_popup(&corner, "rail, revealed under an open popup", (false, true))?;
        self.h.ashd(&["quick-settings", "--close"])?;
        util::sleep_ms(SETTLE);
        self.agree(&corner, "rail, that popup closed over it", (false, true))?;
        self.go(AWAY, SETTLE)?;
        self.agree(&corner, "rail, that popup closed, then away", (false, false))?;

        self.go(AT_LEFT, 1000)?;
        self.go(AT_BOTTOM, 1000)?;
        // Uncovered and not revealed are two events: the toast stays where it is in between.
        let from = self.log_len();
        self.tool("NIRI", "niri", &["msg", "action", "toggle-overview"])?;
        self.stays(&corner, "the overview opens while both are out", from)?;
        self.tool("NIRI", "niri", &["msg", "action", "toggle-overview"])?;
        self.go(AWAY, SETTLE)?;
        self.go(AT_LEFT, 1000)?;
        self.go(AT_BOTTOM, 1000)?;
        let from = self.log_len();
        self.fullscreen_toggle()?;
        self.stays(&corner, "fullscreen left, on the way", from)?;
        util::sleep_ms(SETTLE);
        self.agree(&corner, "fullscreen left while both are out", (true, true))?;
        self.go(AWAY, SETTLE)?;
        self.fullscreen_toggle()?;
        util::sleep_ms(SETTLE);
        self.agree(&corner, "fullscreen again", (false, false))?;
        self.close_toast(&id)
    }
}

pub fn run(args: &FullscreenArgs) -> Result<bool> {
    if !args.no_build {
        harness::build_bins()?;
    }
    each_theme(&args.theme, |theme| run_in(args, theme))
}

fn run_in(args: &FullscreenArgs, theme: ThemeName) -> Result<bool> {
    let (w, h) = parse_size(&args.size)?;
    let p = &probes::of(theme).fullscreen;
    let config = args.niri_config.clone().unwrap_or_else(|| util::workspace_root().join("xtask/assets/nested-niri-fullscreen.kdl"));
    let opts = StartOpts { size: (w, h), with_bus: true, die_with_parent: true, niri_config: Some(config), theme };
    let mut hs = Harness::new(&opts, args.via)?;
    let notes = util::notes_dir();
    fs::create_dir_all(&notes)?;
    hs.start_shell_env(&[], &[("ASHD_BAR_FIXTURE", "calm"), ("ASHD_NET_MOCK", "vpn"), ("RUST_LOG", "info,ashd_shell_core::edges=debug")])?;
    hs.wait_ping(Duration::from_secs(90)).context("waiting for ashd ping")?;
    println!("fullscreen: ashd-shell up in {}", hs.session.root.display());
    util::sleep_ms(1500);
    let mut run = Run { h: &mut hs, notes, theme, n: 0, pos: (0, 0), rows: Vec::new(), known: 0 };
    let kitty = util::find_in_path("kitty").context("kitty is not on PATH")?;

    println!("== a window, then fullscreen ==");
    run.pointer(960, 540)?;
    let normal = run.shot("normal")?;
    let mut cmd = run.h.session.command(kitty);
    // (a blinking text cursor would be a difference in the rail column)
    cmd.args(["--class", "fullscreenprobe", "-o", "confirm_os_window_close=0", "-o", "cursor_blink_interval=0"]).args(util::STAND_IN).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let mut child = cmd.spawn().context("starting kitty")?;
    let up = util::wait_until(Duration::from_secs(20), Duration::from_millis(300), || {
        run.niri_json("windows").ok().filter(|v| v.as_array().is_some_and(|a| !a.is_empty()))
    });
    run.check("a window opened", up.is_some(), "");
    util::sleep_ms(1500);
    let windowed = run.shot("windowed")?;
    let desk_before = run.fullscreen_workspaces()?;
    run.check("no fullscreen workspace before", desk_before.is_empty(), format!("{desk_before:?}"));
    run.fullscreen_toggle()?;
    util::sleep_ms(1200);
    let fs_ws = run.fullscreen_workspaces()?;
    run.check(
        "niri makes a fullscreen workspace (idx 0, origin and window ids set)",
        matches!(fs_ws.as_slice(), [(_, 0, _, Some(_))]),
        format!("{fs_ws:?}"),
    );
    let covered = run.shot("fullscreen")?;
    let alive = run.h.shell_alive();
    run.check("the shell is alive", alive, "");
    run.check("the rail is covered by the window", changed(&windowed, &covered, RAIL) > 500 && flat(&covered, (0, 300, 64, 400)), format!("{} px of the rail column changed", changed(&windowed, &covered, RAIL)));
    run.check("the bar is covered by the window", changed(&windowed, &covered, STATUS) > 300, format!("{} px of the status block changed", changed(&windowed, &covered, STATUS)));
    if let Some(strip_end) = p.strip_end {
        run.check("the strip header (overlay layer) is not drawn over the window", flat(&covered, strip_end), "");
    }

    if args.only.as_deref() == Some("edges") {
        run.edges()?;
        let _ = child.kill();
        let _ = child.wait();
        return run.finish();
    }

    println!("== overlays over the fullscreen window ==");
    let _ = run.h.ashd(&["osd", "volume", "+5"])?;
    util::sleep_ms(500);
    let with_osd = run.shot("osd")?;
    run.check("the OSD shows over the fullscreen window", changed(&covered, &with_osd, p.osd) > 200, format!("{} px", changed(&covered, &with_osd, p.osd)));
    util::sleep_ms(2500);
    println!("== edge reveal ==");
    // On the way to an app's left sidebar: at the edge for longer than the bar's dwell, then off it.
    run.pointer(0, 500)?;
    util::sleep_ms(300);
    run.pointer(120, 500)?;
    util::sleep_ms(1000);
    let passed = run.shot("rail-short-stop")?;
    run.check("a stop of 300 ms at the left edge does not bring the rail in", changed(&covered, &passed, RAIL) < 60, format!("{} px of the rail column changed", changed(&covered, &passed, RAIL)));
    let rail = run.reveal(0, 500, &covered, RAIL)?;
    run.check(
        "the rail waits for its own dwell (left-dwell-ms 600)",
        rail.as_ref().is_some_and(|t| t.out_until > 2 * BAR_DWELL_MS && t.in_by >= RAIL_DWELL_MS && t.in_by < 2 * RAIL_DWELL_MS),
        rail.map_or("never came".into(), |t| format!("still out at {} ms, in by {} ms", t.out_until, t.in_by)),
    );
    util::sleep_ms(1500);
    let rail_in = run.shot("rail-revealed")?;
    let desk_btn = changed(&normal, &rail_in, p.desk);
    run.check("the rail slides in over the window", changed(&covered, &rail_in, RAIL) > 1500, format!("{} px of the rail column differ from the covered picture", changed(&covered, &rail_in, RAIL)));
    run.check(
        "the revealed rail has real content: the desk and the mark at the app entry",
        accent(&rail_in, p.entry_marker, theme) >= 10 && accent(&rail_in, p.desk_marker, theme) == 0 && changed(&windowed, &rail_in, p.entry) > 60,
        format!(
            "{} accent px at the entry's mark, {} at the desk's; entry differs from the windowed rail by {} px; desk cell by {desk_btn}",
            accent(&rail_in, p.entry_marker, theme),
            accent(&rail_in, p.desk_marker, theme),
            changed(&windowed, &rail_in, p.entry)
        ),
    );
    let bar = run.reveal(960, 1079, &covered, STATUS)?;
    run.check(
        "the bar does not (dwell-ms 150)",
        bar.as_ref().is_some_and(|t| t.in_by >= BAR_DWELL_MS && t.in_by < RAIL_DWELL_MS),
        bar.map_or("never came".into(), |t| format!("still out at {} ms, in by {} ms", t.out_until, t.in_by)),
    );
    util::sleep_ms(1500);
    let bar_in = run.shot("bar-revealed")?;
    run.check("the bar slides in over the window", changed(&covered, &bar_in, STATUS) > 300, format!("{} px of the status block differ from the covered picture", changed(&covered, &bar_in, STATUS)));
    run.check(
        "the revealed bar has real content (its status block as before)",
        changed(&windowed, &bar_in, STATUS) < 60,
        format!("{} px differ from the windowed bar", changed(&windowed, &bar_in, STATUS)),
    );
    run.check(
        "the revealed bar shows the fullscreen mode instead of strip | canvas",
        changed(&windowed, &bar_in, p.modes) > 150,
        format!("{} px of the mode control differ from the windowed bar", changed(&windowed, &bar_in, p.modes)),
    );
    // (the compositor keeps a revealed panel while the pointer is on any revealed panel: the
    // rail stays here, which is its rule, not the shell's)
    run.pointer(960, 540)?;
    util::sleep_ms(1500);
    let hidden = run.shot("hidden-again")?;
    run.check(
        "both are gone when the pointer leaves",
        changed(&covered, &hidden, RAIL) < 60 && changed(&covered, &hidden, STATUS) < 60,
        format!("rail {} px, status {} px", changed(&covered, &hidden, RAIL), changed(&covered, &hidden, STATUS)),
    );

    println!("== the scratchpad over the fullscreen window ==");
    run.h.ashd(&["scratch", "open"])?;
    util::sleep_ms(1500);
    let scratch = run.shot("scratchpad")?;
    run.check(
        "`ashd scratch open` shows the scratchpad over the window",
        changed(&covered, &scratch, SCRATCH) > 5000,
        format!("{} px of the scratchpad column differ from the covered picture", changed(&covered, &scratch, SCRATCH)),
    );
    run.h.ashd(&["scratch", "close"])?;
    util::sleep_ms(1500);
    let closed = run.shot("scratchpad-closed")?;
    run.check(
        "`ashd scratch close` takes it away again",
        changed(&covered, &closed, SCRATCH) < 60,
        format!("{} px", changed(&covered, &closed, SCRATCH)),
    );

    println!("== a toast over the fullscreen window ==");
    let notify = util::find_in_path("notify-send").context("notify-send is not on PATH")?;
    let mut cmd = run.h.session.command(notify);
    cmd.args(["-p", "-t", "0", "-a", "fullscreen", "A toast", "over the fullscreen window"]);
    let id = util::run_captured(cmd, Duration::from_secs(10))?.stdout;
    util::sleep_ms(800);
    let with_toast = run.shot("toast")?;
    run.check("a toast shows over the fullscreen window", changed(&covered, &with_toast, TOAST) > 300, format!("{} px", changed(&covered, &with_toast, TOAST)));
    // (a toast's shadow reaches into the bar: close it before the next comparison)
    let id = id.trim().to_string();
    run.tool(
        "GDBUS",
        "gdbus",
        &["call", "--session", "--dest", "org.freedesktop.Notifications", "--object-path", "/org/freedesktop/Notifications", "--method", "org.freedesktop.Notifications.CloseNotification", &id],
    )?;
    util::sleep_ms(800);
    run.edges()?;

    println!("== leaving fullscreen ==");
    run.fullscreen_toggle()?;
    util::sleep_ms(1200);
    let after = run.fullscreen_workspaces()?;
    run.check("niri removed the fullscreen workspace", after.is_empty(), format!("{after:?}"));
    let back = run.shot("windowed-again")?;
    run.check(
        "rail and bar are back as before",
        changed(&windowed, &back, RAIL) < 60 && changed(&windowed, &back, STATUS) < 60,
        format!("rail {} px, status {} px", changed(&windowed, &back, RAIL), changed(&windowed, &back, STATUS)),
    );
    let _ = child.kill();
    let _ = child.wait();

    run.finish()
}
