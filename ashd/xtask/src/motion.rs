//! `cargo xtask motion`: does every surface really move? The shell runs in a nested session
//! with `ASHD_MOTION_SCALE` (every tween and spring takes N× as long) and
//! `ASHD_FRAME_LOG=1` (frames drawn per second, per surface kind). For each scenario:
//!
//! 1. a settled screenshot (the *before* state);
//! 2. the open command, then a burst of screenshots as fast as `grim` goes: at least two of
//!    them must differ from both the before state and the settled *after* state (the frames
//!    in between exist), and the settled picture must be the same as a second settled one
//!    (the animation really ends);
//! 3. the close command and another burst; the settled picture must equal the *before* state
//!    (nothing stuck, nothing half-transparent);
//! 4. open → close → open as fast as the CLI can run (a reversal mid-flight): the settled
//!    picture must equal the plain *after* state, then close again and equal the *before*;
//! 5. idle: three seconds with nothing happening must log zero frames for every surface.
//!
//! Screenshots land in `target-notes/motion-<scenario>-<phase>-<n>.png`.

use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use clap::Args;
use image::RgbaImage;

use crate::{
    harness::{self, Harness},
    nested::{StartOpts, parse_size},
    shot::{self, Via},
    util,
};

#[derive(Args)]
pub struct MotionArgs {
    #[arg(long, default_value = "1920x1080")]
    pub size: String,
    /// Do not `cargo build -p ashd-shell -p ashd-cli` first.
    #[arg(long)]
    pub no_build: bool,
    /// Slow-motion factor handed to the shell (`ASHD_MOTION_SCALE`).
    #[arg(long, default_value_t = 10.0)]
    pub scale: f32,
    /// Frames per burst.
    #[arg(long, default_value_t = 14)]
    pub frames: usize,
    /// Only these scenarios (default: all).
    #[arg(long)]
    pub only: Vec<String>,
    /// Extra `KEY=VALUE` for the shell's environment (e.g. `--env ASHD_NET_MOCK=connected`).
    #[arg(long = "env", value_name = "KEY=VALUE")]
    pub env: Vec<String>,
    /// Run the shell with reduced motion (`ASHD_REDUCE_MOTION=1`): bursts must then show no
    /// frame that is neither state, apart from 80 ms fades.
    #[arg(long)]
    pub reduce_motion: bool,
    #[arg(long, value_enum, default_value = "grim")]
    pub via: Via,
    #[arg(long)]
    pub niri_config: Option<PathBuf>,
}

pub fn dispatch(args: MotionArgs) -> Result<ExitCode> {
    Ok(if run(&args)? { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

struct Scenario {
    name: &'static str,
    open: &'static [&'static str],
    close: &'static [&'static str],
    /// A popup anchored to a bar icon: its position follows the live status block.
    anchored: bool,
}

const SCENARIOS: &[Scenario] = &[
    Scenario { name: "launcher", open: &["launcher", "--open"], close: &["launcher", "--close"], anchored: false },
    Scenario { name: "quick-settings", open: &["quick-settings", "--open"], close: &["quick-settings", "--close"], anchored: true },
    Scenario { name: "calendar", open: &["calendar", "--open"], close: &["calendar", "--close"], anchored: true },
    Scenario { name: "session", open: &["session", "--open"], close: &["session", "--close"], anchored: true },
    Scenario { name: "notifications", open: &["notifications", "--open"], close: &["notifications", "--close"], anchored: true },
    Scenario { name: "clipboard", open: &["clipboard", "--open"], close: &["clipboard", "--close"], anchored: false },
    Scenario { name: "cheatsheet", open: &["cheatsheet", "--open"], close: &["cheatsheet", "--close"], anchored: false },
    Scenario { name: "theme-pick", open: &["theme", "pick", "--open"], close: &["theme", "pick", "--close"], anchored: false },
    Scenario { name: "scratchpad", open: &["scratch", "open"], close: &["scratch", "close"], anchored: false },
];

/// The status block of the bar (clock, cpu, mem, network) shows live data and is not part
/// of what the transitions are judged on.
fn live(x: u32, y: u32, h: u32) -> bool {
    y + 52 >= h && x < 570
}

/// Pixels (any channel off by more than 2) that differ, outside the live status block,
/// and the box around them.
fn diff_px(a: &RgbaImage, b: &RgbaImage) -> (usize, Option<(u32, u32, u32, u32)>) {
    if a.dimensions() != b.dimensions() {
        return (usize::MAX, None);
    }
    let (w, h) = a.dimensions();
    let (mut n, mut bb): (usize, Option<(u32, u32, u32, u32)>) = (0, None);
    for (i, (p, q)) in a.as_raw().chunks_exact(4).zip(b.as_raw().chunks_exact(4)).enumerate() {
        if p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 2) {
            let (px, py) = (i as u32 % w, i as u32 / w);
            if live(px, py, h) {
                continue;
            }
            n += 1;
            bb = Some(match bb {
                None => (px, py, px, py),
                Some((x0, y0, x1, y1)) => (x0.min(px), y0.min(py), x1.max(px), y1.max(py)),
            });
        }
    }
    (n, bb)
}

/// Fraction of pixels that differ ([`diff_px`]).
fn diff(a: &RgbaImage, b: &RgbaImage) -> f64 {
    match diff_px(a, b) {
        (usize::MAX, _) => 1.0,
        (n, _) => n as f64 / (a.width() as f64 * a.height() as f64),
    }
}

/// `b` shifted right by `dx` px (vacated pixels are copied from the edge).
fn shifted(b: &RgbaImage, dx: i32) -> RgbaImage {
    let (w, h) = b.dimensions();
    RgbaImage::from_fn(w, h, |x, y| *b.get_pixel((x as i32 - dx).clamp(0, w as i32 - 1) as u32, y))
}

/// The smallest [`diff`] of `a` against `b` moved sideways by up to ±12 px. Popups anchored to
/// bar icons move with the live width of the status block (the cpu percentage gains or loses a
/// digit); a stuck or half-transparent panel differs everywhere and still fails.
fn diff_anchored(a: &RgbaImage, b: &RgbaImage) -> f64 {
    (-12..=12).map(|dx| diff(a, &shifted(b, dx))).fold(f64::MAX, f64::min)
}

/// "0.012 % (box x0,y0–x1,y1)" for a report line.
fn describe(a: &RgbaImage, b: &RgbaImage) -> String {
    let (n, bb) = diff_px(a, b);
    let pct = diff(a, b) * 100.0;
    match bb {
        Some((x0, y0, x1, y1)) if n > 0 => format!("{pct:.3} % ({n} px in {x0},{y0}-{x1},{y1})"),
        _ => format!("{pct:.3} %"),
    }
}

/// The clock and the age labels tick; a settled picture is "the same" below this.
const SAME: f64 = 0.0006;
/// A frame counts as "in between" when it differs from both end states by more than this.
const BETWEEN: f64 = 0.0004;

struct Run<'a> {
    h: &'a mut Harness,
    notes: PathBuf,
    frames: usize,
}

impl Run<'_> {
    fn path(&self, scenario: &str, phase: &str, n: usize) -> PathBuf {
        self.notes.join(format!("motion-{scenario}-{phase}-{n:02}.png"))
    }

    /// Wait until the shell itself has stopped drawing (two consecutive one-second samples of
    /// `ASHD_FRAME_LOG` where nothing but the bar drew a frame), then screenshot. A spring's
    /// tail moves less than a pixel per capture for seconds at slow motion, so "two identical
    /// pictures" alone would call it settled too early.
    fn settled(&self, out: &Path, timeout: Duration) -> Result<RgbaImage> {
        let start = fs::read_to_string(&self.h.shell_log).unwrap_or_default().lines().count();
        let end = std::time::Instant::now() + timeout.max(Duration::from_secs(20));
        loop {
            util::sleep_ms(400);
            let log = fs::read_to_string(&self.h.shell_log).unwrap_or_default();
            let quiet: Vec<bool> = log
                .lines()
                .skip(start)
                .filter(|l| l.contains("frames/s"))
                .map(|l| {
                    l.split_whitespace()
                        .skip_while(|w| *w != "frames/s")
                        .skip(1)
                        .filter(|kv| !kv.starts_with("bar="))
                        .all(|kv| kv.ends_with("=0"))
                })
                .collect();
            if quiet.len() >= 3 && quiet[quiet.len() - 2..].iter().all(|q| *q) || std::time::Instant::now() >= end {
                break;
            }
        }
        shot::capture_settled(&self.h.session, out, self.h.via, Duration::from_secs(4))
    }

    /// Run `args`, then screenshot `frames` times back to back. Returns the frames.
    fn burst(&self, args: &[&str], scenario: &str, phase: &str) -> Result<Vec<RgbaImage>> {
        let o = self.h.ashd(args)?;
        if o.code != Some(0) {
            bail!("ashd {} failed: {:?} {}", args.join(" "), o.code, o.stderr.trim());
        }
        let mut out = Vec::new();
        for n in 0..self.frames {
            let p = self.path(scenario, phase, n);
            shot::capture(&self.h.session, &p, self.h.via)?;
            out.push(shot::load(&p)?);
        }
        Ok(out)
    }
}

#[derive(Default)]
struct Table {
    rows: Vec<(String, bool, String)>,
}

impl Table {
    fn add(&mut self, name: impl Into<String>, ok: bool, detail: impl Into<String>) {
        let (name, detail) = (name.into(), detail.into());
        println!("  {} {name}: {detail}", if ok { "PASS" } else { "FAIL" });
        self.rows.push((name, ok, detail));
    }

    fn failures(&self) -> usize {
        self.rows.iter().filter(|r| !r.1).count()
    }
}

/// How many frames of the burst lie strictly between the two end states.
fn between(frames: &[RgbaImage], a: &RgbaImage, b: &RgbaImage) -> usize {
    frames.iter().filter(|f| diff(f, a) > BETWEEN && diff(f, b) > BETWEEN).count()
}

/// `notify-send` / `gdbus` inside the session; stdout.
fn in_session(run: &Run<'_>, program: &str, args: &[&str]) -> Result<String> {
    let path = util::find_in_path(program).with_context(|| format!("{program} is not on PATH"))?;
    let mut cmd = run.h.session.command(path);
    cmd.args(args);
    let c = util::run_captured(cmd, Duration::from_secs(10))?;
    if c.code != Some(0) {
        bail!("{program} {}: exit {:?}: {}", args.join(" "), c.code, c.stderr.trim());
    }
    Ok(c.stdout)
}

fn notify(run: &Run<'_>, summary: &str) -> Result<String> {
    Ok(in_session(run, "notify-send", &["-p", "-t", "0", "-a", "motion", summary, "a notification that stays"])?.trim().to_string())
}

fn close_notification(run: &Run<'_>, id: &str) -> Result<()> {
    in_session(
        run,
        "gdbus",
        &["call", "--session", "--dest", "org.freedesktop.Notifications", "--object-path", "/org/freedesktop/Notifications", "--method", "org.freedesktop.Notifications.CloseNotification", id],
    )?;
    Ok(())
}

/// Toasts: the first enters, the second enters and moves the first, closing the first
/// makes the second glide down; the last one leaves.
fn toasts(run: &mut Run<'_>, table: &mut Table, settle: Duration) -> Result<()> {
    println!("== toasts ==");
    let before = run.settled(&run.path("toasts", "before", 0), settle)?;
    let first = notify(run, "First toast")?;
    let mut frames = Vec::new();
    for n in 0..run.frames {
        let p = run.path("toasts", "in1", n);
        shot::capture(&run.h.session, &p, run.h.via)?;
        frames.push(shot::load(&p)?);
    }
    let one = run.settled(&run.path("toasts", "one", 0), settle)?;
    table.add("toasts: one enters", between(&frames, &before, &one) >= 2, format!("{} in-between frames", between(&frames, &before, &one)));

    let second = notify(run, "Second toast")?;
    let mut frames = Vec::new();
    for n in 0..run.frames {
        let p = run.path("toasts", "in2", n);
        shot::capture(&run.h.session, &p, run.h.via)?;
        frames.push(shot::load(&p)?);
    }
    let two = run.settled(&run.path("toasts", "two", 0), settle)?;
    table.add("toasts: a second enters", between(&frames, &one, &two) >= 2, format!("{} in-between frames", between(&frames, &one, &two)));

    close_notification(run, &first)?;
    let mut frames = Vec::new();
    for n in 0..run.frames {
        let p = run.path("toasts", "out1", n);
        shot::capture(&run.h.session, &p, run.h.via)?;
        frames.push(shot::load(&p)?);
    }
    let left = run.settled(&run.path("toasts", "left", 0), settle)?;
    table.add("toasts: closing one animates (fade, then the rest glides)", between(&frames, &two, &left) >= 2, format!("{} in-between frames", between(&frames, &two, &left)));

    close_notification(run, &second)?;
    let _ = run.burst(&["status"], "toasts", "out2")?;
    let gone = run.settled(&run.path("toasts", "gone", 0), settle)?;
    table.add("toasts: all gone restores the start", diff(&before, &gone) <= SAME, format!("differs by {}", describe(&before, &gone)));
    Ok(())
}

fn run(args: &MotionArgs) -> Result<bool> {
    let (w, h) = parse_size(&args.size)?;
    if !args.no_build {
        harness::build_bins()?;
    }
    let opts = StartOpts { size: (w, h), with_bus: true, die_with_parent: true, niri_config: args.niri_config.clone(), ..Default::default() };
    let mut hs = Harness::new(&opts, args.via)?;
    let notes = util::notes_dir();
    fs::create_dir_all(&notes)?;
    let scale = args.scale.to_string();
    let mut env = vec![("ASHD_MOTION_SCALE", scale.as_str()), ("ASHD_FRAME_LOG", "1")];
    if args.reduce_motion {
        env.push(("ASHD_REDUCE_MOTION", "1"));
    }
    for kv in &args.env {
        match kv.split_once('=') {
            Some((k, v)) => env.push((k, v)),
            None => bail!("--env expects KEY=VALUE, got `{kv}`"),
        }
    }
    hs.start_shell_env(&[], &env)?;
    hs.wait_ping(Duration::from_secs(90)).context("waiting for ashd ping")?;
    println!("motion: ashd-shell up in {} (scale {}, {} frames per burst)", hs.session.root.display(), args.scale, args.frames);
    util::sleep_ms(1500);

    let mut table = Table::default();
    let mut run = Run { h: &mut hs, notes: notes.clone(), frames: args.frames };
    let settle = Duration::from_millis((2500.0 + 160.0 * f64::from(args.scale)) as u64);
    for sc in SCENARIOS.iter().filter(|s| args.only.is_empty() || args.only.iter().any(|o| o == s.name)) {
        println!("== {} ==", sc.name);
        let before = run.settled(&run.path(sc.name, "before", 0), settle)?;

        let open = run.burst(sc.open, sc.name, "open")?;
        let after = run.settled(&run.path(sc.name, "after", 0), settle)?;
        let after2 = run.settled(&run.path(sc.name, "after", 1), settle)?;
        let mid = between(&open, &before, &after);
        let changed = diff(&before, &after);
        table.add(format!("{} opens", sc.name), changed > BETWEEN, format!("before/after differ by {:.2} %", changed * 100.0));
        if args.reduce_motion {
            table.add(format!("{} open (reduced motion)", sc.name), mid <= 3, format!("{mid} in-between frames (80 ms fade only)"));
        } else {
            table.add(format!("{} open animates", sc.name), mid >= 2, format!("{mid} of {} frames between the end states", open.len()));
        }
        table.add(
            format!("{} open ends", sc.name),
            diff(&after, &after2) <= SAME,
            format!("two settled pictures differ by {}", describe(&after, &after2)),
        );

        let close = run.burst(sc.close, sc.name, "close")?;
        let back = run.settled(&run.path(sc.name, "back", 0), settle)?;
        let mid = between(&close, &after, &back);
        if args.reduce_motion {
            table.add(format!("{} close (reduced motion)", sc.name), mid <= 3, format!("{mid} in-between frames"));
        } else {
            table.add(format!("{} close animates", sc.name), mid >= 2, format!("{mid} of {} frames between the end states", close.len()));
        }
        table.add(
            format!("{} close restores the before state", sc.name),
            diff(&before, &back) <= SAME,
            format!("differs by {}", describe(&before, &back)),
        );

        // open → close → open, as fast as the CLI goes: a reversal in flight.
        for a in [sc.open, sc.close, sc.open] {
            let o = run.h.ashd(a)?;
            if o.code != Some(0) {
                bail!("ashd {} failed: {:?}", a.join(" "), o.stderr.trim());
            }
        }
        let again = run.settled(&run.path(sc.name, "reopen", 0), settle)?;
        let again_diff = if sc.anchored { diff_anchored(&after, &again) } else { diff(&after, &again) };
        table.add(
            format!("{} open-close-open settles open", sc.name),
            again_diff <= SAME,
            format!(
                "differs from the plain open by {}{}",
                describe(&after, &again),
                if sc.anchored { format!("; {:.3} % after realigning the anchor", again_diff * 100.0) } else { String::new() }
            ),
        );
        for a in [sc.close, sc.open, sc.close] {
            let _ = run.h.ashd(a)?;
        }
        let gone = run.settled(&run.path(sc.name, "reclose", 0), settle)?;
        table.add(
            format!("{} close-open-close settles closed", sc.name),
            diff(&before, &gone) <= SAME,
            format!("differs from the start by {}", describe(&before, &gone)),
        );
        if !run.h.shell_alive() {
            bail!("ashd-shell died during {}", sc.name);
        }
    }

    if args.only.is_empty() || args.only.iter().any(|o| o == "toasts") {
        toasts(&mut run, &mut table, settle)?;
    }

    // Idle: nothing running, nothing drawn. The bar is the one surface fed by live data
    // (the 1 Hz system sample: a draw per sample, plus the 160 ms ease of the cpu / mem meters
    // when a value moved); every other surface must read 0, and the bar must not hold a
    // frame loop (a loop is ~60 per second, every second).
    println!("== idle ==");
    util::sleep_ms(2500);
    let mark = fs::read_to_string(&run.h.shell_log).unwrap_or_default().lines().count();
    util::sleep_ms(6500);
    let log = fs::read_to_string(&run.h.shell_log).unwrap_or_default();
    let samples: Vec<std::collections::HashMap<String, u32>> = log
        .lines()
        .skip(mark)
        .filter(|l| l.contains("frames/s"))
        .map(|l| {
            l.split_whitespace()
                .skip_while(|w| *w != "frames/s")
                .skip(1)
                .filter_map(|kv| kv.split_once('='))
                .filter_map(|(k, v)| Some((k.to_string(), v.parse().ok()?)))
                .collect()
        })
        .collect();
    let max = |k: &str| samples.iter().map(|s| s.get(k).copied().unwrap_or(0)).max().unwrap_or(0);
    let quiet_bar = samples.iter().filter(|s| s.get("bar").copied().unwrap_or(0) <= 3).count();
    let others = ["rail", "scratchpad", "scratchpad-zone", "overlay-passive", "overlay-modal"];
    table.add(
        "idle: rail, scratchpad and overlays draw no frames",
        !samples.is_empty() && others.iter().all(|k| max(k) == 0),
        format!("{} one-second samples; max per second: {}", samples.len(), others.iter().map(|k| format!("{k}={}", max(k))).collect::<Vec<_>>().join(" ")),
    );
    table.add(
        "idle: the bar holds no frame loop",
        !samples.is_empty() && max("bar") <= 20 && quiet_bar * 2 >= samples.len(),
        format!("bar frames/s: max {}, {} of {} samples at most 3 (data-driven: 1 Hz sample + meter ease)", max("bar"), quiet_bar, samples.len()),
    );
    let panics = run.h.panics();
    table.add("no panic in the shell log", panics.is_empty(), panics.first().cloned().unwrap_or_default());
    run.h.save_log("motion-shell.log");

    println!("\nmotion: {} checks, {} failed", table.rows.len(), table.failures());
    Ok(table.failures() == 0)
}
