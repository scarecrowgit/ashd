//! `cargo xtask dock-preview`: the dock's window groups ("Dock — several windows of one app",
//! "Dock — 40+ windows or tabs") with real pointer events (a virtual pointer on the headless
//! parent, [`crate::pointer`]) and real keys (virtual keyboard) in a nested session.
//!
//! Fixture: `kitty --class grp -T <name> sh -c 'sleep 600'` windows (fixed titles), one of them
//! moved to workspace 2; `grp` is not pinned, so its button is the dock's last.
//!
//! Scenarios (each prints PASS / FAIL):
//! 1. three windows: the marks (screenshot + 4x crop); hovering a pinned, idle button shows
//!    its tooltip (no preview); hovering the grp button opens the
//!    preview (`dock-windows`, cards); leaving it closes it;
//! 2. ↵ in the cards focuses the window used before (the chosen one) and closes the preview; ← →
//!    choose another;
//! 3. clicks on the button cycle through all three windows; Escape closes the preview and it
//!    does not reopen while the pointer rests on the button;
//! 4. eight windows: the list; typing filters, Escape clears the filter (still open), space
//!    ticks the cursor row, ctrl+w closes the cursor row's window; a right click opens the row's
//!    menu, whose Escape leaves the list open; Escape closes.
//!
//! Screenshots go to `--evidence` (default `target-notes/`).

use std::{
    fs,
    path::PathBuf,
    process::{Child, ExitCode, Stdio},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use clap::Args;
use ashd_tokens::{Design, ThemeName};
use image::{RgbaImage, imageops};

use crate::{
    check::{each_theme, layout_for},
    harness::{self, Harness},
    keys::Keyboard,
    nested::{StartOpts, parse_size},
    pointer::{BTN_LEFT, BTN_RIGHT, Pointer},
    shot::Via,
    util,
};

#[derive(Args)]
pub struct DockPreviewArgs {
    /// Theme to run in: ash, lumen, or `all` (one after the other, a session each).
    #[arg(long, default_value = "all")]
    pub theme: String,
    #[arg(long, default_value = "1920x1080")]
    pub size: String,
    #[arg(long, value_enum, default_value = "grim")]
    pub via: Via,
    /// A niri config to use instead of the built-in one.
    #[arg(long)]
    pub niri_config: Option<PathBuf>,
    /// Where the screenshots go (default `target-notes/`).
    #[arg(long)]
    pub evidence: Option<PathBuf>,
    /// Do not `cargo build` the shell and the CLI first.
    #[arg(long)]
    pub no_build: bool,
}

pub fn dispatch(args: DockPreviewArgs) -> Result<ExitCode> {
    Ok(if run(&args)? { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

struct Run {
    theme: ThemeName,
    hs: Harness,
    kb: Keyboard,
    ptr: Pointer,
    out: PathBuf,
    w: i32,
    h: i32,
    rows: Vec<(String, bool)>,
    children: Vec<Child>,
}

pub fn run(args: &DockPreviewArgs) -> Result<bool> {
    if !args.no_build {
        harness::build_bins()?;
    }
    each_theme(&args.theme, |theme| run_in(args, theme))
}

fn run_in(args: &DockPreviewArgs, theme: ThemeName) -> Result<bool> {
    let (w, h) = parse_size(&args.size)?;
    let opts = StartOpts { size: (w, h), niri_config: args.niri_config.clone(), theme, ..Default::default() };
    let mut hs = Harness::new(&opts, args.via)?;
    hs.start_shell(&[])?;
    hs.wait_ping(Duration::from_secs(90)).context("waiting for ashd ping")?;
    println!("dock-preview: ashd-shell is up in {}", hs.session.root.display());
    let kb = Keyboard::connect(&hs.session)?;
    let ptr = Pointer::connect(&hs.session, w, h)?;
    let out = args.evidence.clone().unwrap_or_else(util::notes_dir);
    fs::create_dir_all(&out)?;
    let mut r = Run { theme, hs, kb, ptr, out, w: w as i32, h: h as i32, rows: Vec::new(), children: Vec::new() };
    if let Err(e) = scenarios(&mut r) {
        r.check("scenarios ran to the end", false, format!("{e:#}"));
    }
    r.hs.save_log(&format!("dock-preview-{theme}-shell.log"));
    let panics = r.hs.panics();
    r.check("the shell logged no panic", panics.is_empty(), panics.join("; "));
    for c in &mut r.children {
        let _ = c.kill();
        let _ = c.wait();
    }
    let failed = r.rows.iter().filter(|x| !x.1).count();
    println!("\ndock-preview: {} checks, {failed} failed", r.rows.len());
    Ok(failed == 0)
}

impl Run {
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        println!("  {} {name}: {}", if ok { "PASS" } else { "FAIL" }, detail.into());
        self.rows.push((name.to_string(), ok));
    }

    fn niri(&self, args: &[&str]) -> Result<String> {
        let mut cmd = self.hs.session.command(util::resolve_tool("NIRI", "niri", "niri")?);
        cmd.arg("msg").args(args);
        let c = util::run_captured(cmd, Duration::from_secs(10))?;
        if c.code != Some(0) {
            bail!("niri msg {}: exit {:?}: {}", args.join(" "), c.code, c.stderr.trim());
        }
        Ok(c.stdout)
    }

    /// (id, title) of the `grp` windows, and the focused window's id.
    fn windows(&self) -> (Vec<(u64, String)>, Option<u64>) {
        let Ok(out) = self.niri(&["--json", "windows"]) else { return (Vec::new(), None) };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(out.trim()) else { return (Vec::new(), None) };
        let list = v.as_array().cloned().unwrap_or_default();
        let grp = list
            .iter()
            .filter(|w| w["app_id"].as_str() == Some("grp"))
            .filter_map(|w| Some((w["id"].as_u64()?, w["title"].as_str().unwrap_or_default().to_string())))
            .collect();
        // while a popup holds the keyboard niri reports no focused window: the focused
        // workspace's active window is the one that gets it back
        let focused = list.iter().find(|w| w["is_focused"].as_bool() == Some(true)).and_then(|w| w["id"].as_u64()).or_else(|| {
            let out = self.niri(&["--json", "workspaces"]).ok()?;
            let v: serde_json::Value = serde_json::from_str(out.trim()).ok()?;
            v.as_array()?.iter().find(|w| w["is_focused"].as_bool() == Some(true))?["active_window_id"].as_u64()
        });
        (grp, focused)
    }

    fn kitty(&mut self, title: &str) -> Result<u64> {
        let kitty = util::find_in_path("kitty").context("kitty is not on PATH")?;
        let mut cmd = self.hs.session.command(kitty);
        cmd.args(["--class", "grp", "-T", title, "-o", "confirm_os_window_close=0", "-o", "shell_integration=disabled"])
            .args(["sh", "-c", "sleep 600"])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        self.children.push(cmd.spawn().context("starting kitty")?);
        util::wait_until(Duration::from_secs(30), Duration::from_millis(200), || {
            self.windows().0.into_iter().find(|(_, t)| t == title).map(|w| w.0)
        })
        .with_context(|| format!("window {title} did not open"))
    }

    fn modal(&self) -> Option<String> {
        self.hs.status().ok().and_then(|s| s.modal)
    }

    fn wait_modal(&self, want: Option<&str>, secs: u64) -> bool {
        util::wait_until(Duration::from_secs(secs), Duration::from_millis(50), || (self.modal().as_deref() == want).then_some(()))
            .is_some()
    }

    fn move_to(&mut self, x: i32, y: i32, settle_ms: u64) -> Result<()> {
        self.ptr.move_to(x, y)?;
        util::sleep_ms(settle_ms);
        Ok(())
    }

    fn keys(&mut self, seq: &str) -> Result<()> {
        self.kb.run(seq)?;
        util::sleep_ms(300);
        Ok(())
    }

    fn shot(&self, name: &str) -> Result<RgbaImage> {
        self.hs.screenshot_settled(&self.out.join(format!("dock-preview-{}-{name}.png", self.theme)))
    }

    fn bar_cy(&self) -> i32 {
        let lay = layout_for(ashd_tokens::tokens(self.theme), self.w, self.h);
        lay.bar.y + lay.bar.h / 2
    }

    /// The app buttons' centres from a settled screenshot.
    fn buttons(&self, name: &str) -> Result<(RgbaImage, Vec<i32>)> {
        let img = self.shot(name)?;
        let t = ashd_tokens::tokens(self.theme);
        let v = crate::dock::dock_centres(&img, &layout_for(t, self.w, self.h), t);
        Ok((img, v))
    }

    /// A 4x crop around (x, bottom of the output) `w`×`h` px.
    fn crop(&self, img: &RgbaImage, name: &str, cx: i32, w: i32, h: i32) -> Result<()> {
        let x0 = (cx - w / 2).clamp(0, self.w - w);
        let y0 = self.h - h;
        let crop = imageops::crop_imm(img, x0 as u32, y0 as u32, w as u32, h as u32).to_image();
        let big = imageops::resize(&crop, crop.width() * 4, crop.height() * 4, imageops::FilterType::Nearest);
        big.save(self.out.join(format!("dock-preview-{}-{name}-4x.png", self.theme)))?;
        Ok(())
    }
}

fn scenarios(r: &mut Run) -> Result<()> {
    println!("== 1. indicator, hover, leave ==");
    let ids: Vec<u64> = ["alpha", "beta", "gamma"].iter().map(|t| r.kitty(t)).collect::<Result<_>>()?;
    // gamma to the second workspace: its mark looks like the others
    r.niri(&["action", "move-window-to-workspace", "--window-id", &ids[2].to_string(), "--focus", "false", "2"])?;
    r.niri(&["action", "focus-window", "--id", &ids[0].to_string()])?;
    r.move_to(900, 400, 300)?;
    // the session's pins come first; the running, unpinned app is the last button
    let (img, c) = r.buttons("01-indicator")?;
    r.check("the dock has a button for the grp windows", !c.is_empty(), format!("{c:?}"));
    let Some(&bx) = c.last() else { bail!("no dock button") };
    r.crop(&img, "01-indicator", bx, 80, 46)?;
    let by = r.bar_cy();
    if c.len() > 1 {
        r.move_to(c[0], by, 700)?;
        r.check("a pinned app without windows gets the tooltip, no preview", r.modal().is_none(), format!("modal {:?}", r.modal()));
        let img = r.shot("01-tooltip")?;
        r.crop(&img, "01-tooltip", c[0], 200, 90)?;
        r.move_to(1500, 300, 300)?;
    }
    r.move_to(bx, by, 150)?;
    r.check("not open before 300 ms", r.modal().is_none(), format!("modal {:?}", r.modal()));
    r.check("hovering 300 ms opens the preview", r.wait_modal(Some("dock-windows"), 3), format!("modal {:?}", r.modal()));
    util::sleep_ms(2500); // the pictures
    let img = r.shot("02-cards")?;
    r.crop(&img, "02-cards", bx, 700, 280)?;
    r.move_to(bx, by - 300, 100)?;
    r.move_to(1500, 300, 600)?;
    r.check("leaving the button and the preview closes it", r.wait_modal(None, 2), format!("modal {:?}", r.modal()));

    println!("== 2. keys in the cards ==");
    r.move_to(bx, by, 200)?;
    r.check("open again", r.wait_modal(Some("dock-windows"), 3), "");
    util::sleep_ms(300);
    // alpha has the focus; the card after it, the window used before, is chosen (the old cards start
    // on the window in focus: ← goes to another one)
    let classic = r.theme.design() == Design::Classic;
    r.keys(if classic { "left return" } else { "return" })?;
    r.check("↵ closes the preview", r.wait_modal(None, 2), format!("modal {:?}", r.modal()));
    let (_, focused) = r.windows();
    r.check(if classic { "← ↵ focused another window of the app" } else { "↵ focused the window used before" }, focused.is_some_and(|f| f != ids[0] && ids.contains(&f)), format!("focused {focused:?}"));

    println!("== 3. clicks cycle; Escape does not reopen ==");
    // closed under the pointer: the button does not reopen it until the pointer leaves
    util::sleep_ms(800);
    r.check("closed by a key under the resting pointer: not reopened", r.modal().is_none(), format!("modal {:?}", r.modal()));
    // clicks on the bar's button (no preview) and then on its stand-in in the open preview
    let mut seen = Vec::new();
    for _ in 0..3 {
        r.ptr.click(BTN_LEFT)?;
        util::sleep_ms(500);
        seen.extend(r.windows().1);
    }
    seen.sort_unstable();
    seen.dedup();
    r.check("three clicks on the button visit all three windows", seen.len() == 3, format!("focused {seen:?}"));
    r.move_to(1500, 300, 400)?;
    r.move_to(bx, by, 200)?;
    r.check("open again after leaving", r.wait_modal(Some("dock-windows"), 3), format!("modal {:?}", r.modal()));
    let mut seen = Vec::new();
    for _ in 0..3 {
        r.ptr.click(BTN_LEFT)?;
        util::sleep_ms(500);
        seen.extend(r.windows().1);
    }
    seen.sort_unstable();
    seen.dedup();
    r.check("three clicks with the preview open visit all three too", seen.len() == 3, format!("focused {seen:?}"));
    r.check("and the preview stays open", r.modal().as_deref() == Some("dock-windows"), format!("modal {:?}", r.modal()));
    r.keys("esc")?;
    r.check("Escape closes the preview", r.wait_modal(None, 2), format!("modal {:?}", r.modal()));
    util::sleep_ms(800);
    r.check("it does not reopen under the resting pointer", r.modal().is_none(), format!("modal {:?}", r.modal()));

    // right click in the open popup: the button's menu; the next hover opens the popup again
    r.move_to(1500, 300, 900)?;
    r.move_to(bx, by, 200)?;
    r.check("open for the right click", r.wait_modal(Some("dock-windows"), 3), format!("modal {:?}", r.modal()));
    r.ptr.click(BTN_RIGHT)?;
    r.check("right click opens the menu in its place", r.wait_modal(Some("dock-menu"), 2), format!("modal {:?}", r.modal()));
    util::sleep_ms(300);
    r.keys("esc")?;
    r.check("Escape closes the menu", r.wait_modal(None, 2), format!("modal {:?}", r.modal()));
    util::sleep_ms(800);
    r.check("nothing opens under the resting pointer", r.modal().is_none(), format!("modal {:?}", r.modal()));
    r.move_to(1500, 300, 900)?;
    r.move_to(bx, by, 200)?;
    r.check("the next hover opens the popup again", r.wait_modal(Some("dock-windows"), 3), format!("modal {:?}", r.modal()));
    r.move_to(1500, 300, 900)?;

    println!("== 4. eight windows: the list ==");
    r.move_to(1500, 300, 300)?;
    for t in ["delta", "epsilon", "zeta", "eta", "theta"] {
        r.kitty(t)?;
    }
    r.move_to(bx, by, 200)?;
    r.check("the list opens on hover", r.wait_modal(Some("dock-windows"), 3), format!("modal {:?}", r.modal()));
    util::sleep_ms(1500);
    let img = r.shot("03-list")?;
    r.crop(&img, "03-list", bx, 480, 560)?;
    r.keys("e t")?;
    let img = r.shot("04-filter")?;
    r.crop(&img, "04-filter", bx, 480, 560)?;
    r.keys("esc")?;
    r.check("Escape with a filter clears it and keeps the list", r.modal().as_deref() == Some("dock-windows"), format!("modal {:?}", r.modal()));
    r.keys("down space")?;
    let img = r.shot("05-ticked")?;
    r.crop(&img, "05-ticked", bx, 480, 560)?;
    let before = r.windows().0.len();
    r.keys("+ctrl w -ctrl")?;
    let after = util::wait_until(Duration::from_secs(3), Duration::from_millis(100), || {
        let n = r.windows().0.len();
        (n < before).then_some(n)
    });
    r.check("ctrl+w closes the cursor row's window", after == Some(before - 1), format!("{before} -> {after:?}"));
    // (the old rows have no menu)
    if !classic {
        // the first row: 12 above the bar, 426 high; border, search row, padding, caption, half a row
        let lay = layout_for(ashd_tokens::tokens(r.theme), r.w, r.h);
        let row = lay.bar.y - 12 - 426 + 1 + 52 + 6 + 32 + 17;
        r.move_to(bx, by - 60, 80)?;
        r.move_to(bx, row, 200)?;
        r.ptr.click(BTN_RIGHT)?;
        util::sleep_ms(500);
        let img = r.shot("06-row-menu")?;
        r.crop(&img, "06-row-menu", bx, 480, 560)?;
        let before = r.windows().0.len();
        // Go, (Move here,) Select, Select all, Close window: the last one
        r.keys("up return")?;
        let after = util::wait_until(Duration::from_secs(3), Duration::from_millis(100), || {
            let n = r.windows().0.len();
            (n < before).then_some(n)
        });
        r.check("the last entry of a row's menu closes its window", after == Some(before - 1), format!("{before} -> {after:?}"));
        r.ptr.click(BTN_RIGHT)?;
        util::sleep_ms(300);
        r.keys("esc")?;
        r.check("Escape closes the row's menu and keeps the list", r.modal().as_deref() == Some("dock-windows"), format!("modal {:?}", r.modal()));
    }
    r.keys("esc")?;
    r.check("Escape closes the list", r.wait_modal(None, 2), format!("modal {:?}", r.modal()));
    Ok(())
}
