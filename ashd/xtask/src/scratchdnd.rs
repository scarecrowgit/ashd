//! `cargo xtask scratch-dnd`: drag and drop into and out of the scratchpad panel, with real
//! pointer events (a virtual pointer on the headless parent, see [`crate::pointer`]), real keys
//! (virtual keyboard) and a real Wayland DnD peer (`dragon-drop`, GTK) in a nested session.
//! Needs the ashd niri fork with the `hide-dropped-windows` layer rule: `NIRI=<fork binary>`.
//!
//! Fixture: `$root/home/dnd/{pic.png (magenta), note.txt}` to drop in, a cyan
//! `~/Pictures/Screenshots/shot.png` for the Screenshots section; the niri config is
//! `crates/panels/scratchpad/tests/assets/nested-niri-scratch.kdl` plus the layer rule for
//! `ashd-scratchpad` and a floating, top-left rule for `dragon-drop` windows.
//!
//! Scenarios (each prints PASS / FAIL):
//! 1. files dragged from `dragon-drop --all` onto the open panel land on the shelf (state file,
//!    the magenta thumbnail in the panel);
//! 2. the shelf's image dragged out of the panel into `dragon-drop --target` arrives there as its
//!    `file://` URI; the screenshot from the Screenshots section too;
//! 3. a hidden window's row dragged out of the panel and released over the desktop comes back;
//!    released inside the panel nothing happens;
//! 4. a window Mod+dragged onto the panel is hidden (niri fork), one dropped elsewhere is not;
//!    while it is over the panel (button still held) the panel is tinted with the insert-hint
//!    colour, and the tint is gone after the drop.
//!
//! Screenshots go to `--evidence` (default `target-notes/`).

use std::{
    fs,
    io::Read as _,
    path::{Path, PathBuf},
    process::{Child, ExitCode, Stdio},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use ashd_tokens::ThemeName;
use clap::Args;
use image::RgbaImage;

use crate::{
    check::{Layout, each_theme, layout_for, px, rgb},
    harness::{self, Harness},
    keys::Keyboard,
    nested::{StartOpts, parse_size},
    pointer::{BTN_LEFT, Pointer},
    probes::{self, ScratchItem},
    shot::Via,
    util,
};

const NIRI_BASE: &str = include_str!("../../crates/panels/scratchpad/tests/assets/nested-niri-scratch.kdl");
const NIRI_EXTRA: &str = r##"
layer-rule {
    match namespace="^ashd-scratchpad$"
    hide-dropped-windows true
}

window-rule {
    match app-id=r#"(?i)dragon"#
    open-floating true
    default-floating-position x=40 y=40 relative-to="top-left"
}
"##;

const MAGENTA: [u8; 3] = [255, 0, 255];
const CYAN: [u8; 3] = [0, 255, 255];

#[derive(Args)]
pub struct ScratchDndArgs {
    /// Theme to run in: ash, lumen, or `all` (one after the other, a session each).
    #[arg(long, default_value = "all")]
    pub theme: String,
    #[arg(long, default_value = "1920x1080")]
    pub size: String,
    #[arg(long, value_enum, default_value = "grim")]
    pub via: Via,
    /// Where the screenshots go (default `target-notes/`).
    #[arg(long)]
    pub evidence: Option<PathBuf>,
    /// Do not `cargo build` the shell and the CLI first.
    #[arg(long)]
    pub no_build: bool,
}

pub fn dispatch(args: ScratchDndArgs) -> Result<ExitCode> {
    Ok(if run(&args)? { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

struct Run {
    hs: Harness,
    theme: ThemeName,
    kb: Keyboard,
    ptr: Pointer,
    out: PathBuf,
    lay: Layout,
    rows: Vec<(String, bool)>,
    children: Vec<Child>,
}

pub fn run(args: &ScratchDndArgs) -> Result<bool> {
    if !args.no_build {
        harness::build_bins()?;
    }
    each_theme(&args.theme, |theme| run_in(args, theme))
}

fn run_in(args: &ScratchDndArgs, theme: ThemeName) -> Result<bool> {
    let (w, h) = parse_size(&args.size)?;
    let out = args.evidence.clone().unwrap_or_else(util::notes_dir);
    fs::create_dir_all(&out)?;
    let cfg = out.join("scratch-dnd-niri.kdl");
    fs::write(&cfg, format!("{NIRI_BASE}\n{NIRI_EXTRA}"))?;

    let opts = StartOpts { size: (w, h), niri_config: Some(cfg), theme, ..Default::default() };
    let mut hs = Harness::new(&opts, args.via)?;
    install(&hs.session.root)?;
    hs.start_shell(&[])?;
    hs.wait_ping(Duration::from_secs(90)).context("waiting for ashd ping")?;
    println!("scratch-dnd: ashd-shell is up in {}", hs.session.root.display());
    let kb = Keyboard::connect(&hs.session)?;
    let ptr = Pointer::connect(&hs.session, w, h)?;
    let lay = layout_for(ashd_tokens::tokens(theme), w as i32, h as i32);
    let mut r = Run { hs, theme, kb, ptr, out, lay, rows: Vec::new(), children: Vec::new() };
    if let Err(e) = scenarios(&mut r) {
        r.check("scenarios ran to the end", false, format!("{e:#}"));
    }
    r.hs.save_log(&format!("scratch-dnd-{theme}-shell.log"));
    let panics = r.hs.panics();
    r.check("the shell logged no panic", panics.is_empty(), panics.join("; "));
    for c in &mut r.children {
        let _ = c.kill();
        let _ = c.wait();
    }
    let failed = r.rows.iter().filter(|x| !x.1).count();
    println!("\nscratch-dnd: {} checks, {failed} failed", r.rows.len());
    Ok(failed == 0)
}

fn solid_png(path: &Path, w: u32, h: u32, c: [u8; 3]) -> Result<()> {
    image::RgbaImage::from_pixel(w, h, image::Rgba([c[0], c[1], c[2], 255])).save(path)?;
    Ok(())
}

fn install(root: &Path) -> Result<()> {
    let home = root.join("home");
    let dnd = home.join("dnd");
    fs::create_dir_all(&dnd)?;
    solid_png(&dnd.join("pic.png"), 400, 300, MAGENTA)?;
    fs::write(dnd.join("note.txt"), "dropped on the shelf\n")?;
    let shots = home.join("Pictures/Screenshots");
    fs::create_dir_all(&shots)?;
    solid_png(&shots.join("shot.png"), 640, 360, CYAN)?;
    Ok(())
}

impl Run {
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        println!("  {} {name}: {}", if ok { "PASS" } else { "FAIL" }, detail.into());
        self.rows.push((name.to_string(), ok));
    }

    fn home(&self) -> PathBuf {
        self.hs.session.root.join("home")
    }

    fn shelf_file(&self) -> PathBuf {
        self.hs.session.root.join("ashd-state").join("scratch-shelf.json")
    }

    /// The paths the shelf file holds, newest first.
    fn shelf(&self) -> Vec<String> {
        let Ok(text) = fs::read_to_string(self.shelf_file()) else { return Vec::new() };
        let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        v["files"]
            .as_array()
            .map(|a| a.iter().filter_map(|f| f["path"].as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }

    fn ashd(&self, args: &[&str]) -> Result<String> {
        let o = self.hs.ashd(args)?;
        if o.code != Some(0) {
            bail!("ashd {}: exit {:?}: {}", args.join(" "), o.code, o.stderr.trim());
        }
        Ok(o.stdout)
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

    fn json(&self, what: &str) -> Vec<serde_json::Value> {
        self.niri(&["--json", what])
            .ok()
            .and_then(|o| serde_json::from_str::<serde_json::Value>(o.trim()).ok())
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
    }

    fn window(&self, app_id: &str) -> Option<serde_json::Value> {
        self.json("windows").into_iter().find(|w| w["app_id"].as_str() == Some(app_id))
    }

    /// Whether the window `app_id` is on a hidden workspace (`None`: no such window).
    fn hidden(&self, app_id: &str) -> Option<bool> {
        let ws = self.window(app_id)?["workspace_id"].as_u64()?;
        let hidden = self.json("workspaces").iter().any(|w| w["id"].as_u64() == Some(ws) && w["is_hidden"].as_bool() == Some(true));
        Some(hidden)
    }

    fn wait_hidden(&self, app_id: &str, want: bool) -> bool {
        util::wait_until(Duration::from_secs(4), Duration::from_millis(100), || (self.hidden(app_id) == Some(want)).then_some(())).is_some()
    }

    fn spawn(&mut self, program: &str, args: &[&str], stdout: bool) -> Result<usize> {
        let bin = match program {
            "dragon-drop" => util::resolve_tool("DRAGON", "dragon-drop", "dragon-drop")?,
            p => util::find_in_path(p).with_context(|| format!("{p} is not on PATH"))?,
        };
        let mut cmd = self.hs.session.command(bin);
        cmd.args(args).stderr(Stdio::null()).stdout(if stdout { Stdio::piped() } else { Stdio::null() });
        self.children.push(cmd.spawn().with_context(|| format!("starting {program}"))?);
        Ok(self.children.len() - 1)
    }

    fn kitty(&mut self, class: &str) -> Result<()> {
        let args: Vec<&str> = ["--class", class, "-o", "confirm_os_window_close=0"].into_iter().chain(util::STAND_IN).collect();
        self.spawn("kitty", &args, false)?;
        util::wait_until(Duration::from_secs(30), Duration::from_millis(200), || self.window(class))
            .with_context(|| format!("window {class} did not open"))?;
        Ok(())
    }

    /// Output-pixel centre of a window, from niri's layout (floating windows: their position in
    /// the workspace view, which starts at the output's origin in this session).
    fn window_centre(&self, app_id: &str) -> Option<(i32, i32)> {
        let w = self.window(app_id)?;
        let pos = w["layout"]["tile_pos_in_workspace_view"].as_array()?;
        let size = w["layout"]["tile_size"].as_array()?;
        let f = |v: &serde_json::Value| v.as_f64().unwrap_or(0.);
        Some(((f(&pos[0]) + f(&size[0]) / 2.) as i32, (f(&pos[1]) + f(&size[1]) / 2.) as i32))
    }

    fn wait_dragon(&self) -> Option<(i32, i32)> {
        util::wait_until(Duration::from_secs(20), Duration::from_millis(200), || {
            self.json("windows")
                .into_iter()
                .find(|w| w["app_id"].as_str().is_some_and(|a| a.to_lowercase().contains("dragon")))
                .and_then(|w| w["app_id"].as_str().map(str::to_string))
                .and_then(|a| self.window_centre(&a))
        })
    }

    // ── pointer ──

    fn move_to(&mut self, x: i32, y: i32) -> Result<()> {
        self.ptr.move_to(x, y)?;
        util::sleep_ms(120);
        Ok(())
    }

    /// Press at `from`, glide to `to`, hold a moment, release.
    fn drag(&mut self, from: (i32, i32), to: (i32, i32)) -> Result<()> {
        self.move_to(from.0, from.1)?;
        self.ptr.button(BTN_LEFT, true)?;
        util::sleep_ms(150);
        // a few small steps first: past every toolkit's drag threshold
        self.ptr.glide(from, (from.0 + 12, from.1 + 6), 4, 30)?;
        self.ptr.glide((from.0 + 12, from.1 + 6), to, 30, 25)?;
        util::sleep_ms(300);
        self.ptr.button(BTN_LEFT, false)?;
        util::sleep_ms(500);
        Ok(())
    }

    // ── screen ──

    fn shot(&self, name: &str) -> Result<RgbaImage> {
        self.hs.screenshot_settled(&self.out.join(format!("scratch-dnd-{}-{name}.png", self.theme)))
    }

    /// The centre of the pixels of colour `c` inside the panel.
    fn find_colour(&self, img: &RgbaImage, c: [u8; 3]) -> Option<(i32, i32)> {
        let s = self.lay.scratch;
        let (mut n, mut sx, mut sy) = (0i64, 0i64, 0i64);
        for y in s.y..s.y + s.h {
            for x in s.x..s.x + s.w {
                if px(img, x, y).is_some_and(|p| p.iter().zip(c).all(|(a, b)| a.abs_diff(b) <= 12)) {
                    n += 1;
                    sx += x as i64;
                    sy += y as i64;
                }
            }
        }
        (n > 20).then(|| ((sx / n) as i32, (sy / n) as i32))
    }

    /// Where to take hold of the first hidden window in the panel, if one is shown. Rows: the middle
    /// of the first, if there is a title in it ("Nothing is hidden." stands there otherwise, and is
    /// not in the title's colour). Cards: the first run of `surface-2` (≥ 60 px) in the panel's left
    /// column.
    fn find_item(&self, img: &RgbaImage) -> Option<(i32, i32)> {
        let t = ashd_tokens::tokens(self.theme);
        let s = self.lay.scratch;
        match probes::of(self.theme).scratch.item {
            ScratchItem::Rows { top, height } => {
                let strong = rgb(t.roles.strong);
                let title = (s.y + top..s.y + top + height / 2)
                    .flat_map(|y| (s.x + 50..s.x + s.w - 20).map(move |x| (x, y)))
                    .filter(|&(x, y)| px(img, x, y).is_some_and(|p| p.iter().zip(strong).all(|(a, b)| a.abs_diff(b) <= 24)))
                    .count();
                (title >= 8).then_some((s.x + s.w / 2, s.y + top + height / 2))
            }
            ScratchItem::Cards { top } => {
                let fill = rgb(t.colors.surface_2);
                let mut run = None::<(i32, i32)>;
                // text and the stand-in bars interrupt the fill: gaps up to 14 px stay in one run
                for y in s.y + top..s.y + s.h / 2 {
                    if px(img, s.x + 40, y) == Some(fill) {
                        run = Some(run.map_or((y, y), |(a, b)| if y - b <= 14 { (a, y) } else { (y, y) }));
                    } else if let Some((a, b)) = run
                        && y - b > 14
                    {
                        if b - a >= 60 {
                            return Some((s.x + 16 + 70, (a + b) / 2));
                        }
                        run = None;
                    }
                }
                None
            }
        }
    }

    fn panel_centre(&self) -> (i32, i32) {
        let s = self.lay.scratch;
        (s.x + s.w / 2, s.y + s.h / 2)
    }
}

/// Read what a `dragon-drop --target` child printed (it exits after one drop).
fn child_stdout(child: &mut Child) -> String {
    let _ = util::wait_until(Duration::from_secs(5), Duration::from_millis(100), || child.try_wait().ok().flatten());
    let mut s = String::new();
    if let Some(out) = child.stdout.as_mut() {
        let _ = out.read_to_string(&mut s);
    }
    s
}

fn scenarios(r: &mut Run) -> Result<()> {
    let home = r.home();
    let pic = home.join("dnd/pic.png").display().to_string();
    let note = home.join("dnd/note.txt").display().to_string();

    println!("== 1. files from another app onto the panel: the shelf ==");
    r.ashd(&["scratch", "open"])?;
    util::sleep_ms(800);
    let src = r.spawn("dragon-drop", &["--all", "--and-exit", &pic, &note], false)?;
    let at = r.wait_dragon().context("the dragon-drop source window did not open")?;
    r.shot("01-source")?;
    let to = r.panel_centre();
    r.drag(at, to)?;
    let want = vec![pic.clone(), note.clone()];
    let got = util::wait_until(Duration::from_secs(4), Duration::from_millis(100), || (r.shelf() == want).then_some(()));
    r.check("the dropped files are on the shelf, in drop order", got.is_some(), format!("{:?}", r.shelf()));
    let _ = r.children[src].kill();
    util::sleep_ms(500);
    let img = r.shot("02-shelf")?;
    let thumb = r.find_colour(&img, MAGENTA);
    r.check("the panel shows the dropped image's thumbnail", thumb.is_some(), format!("{thumb:?}"));
    let shot = r.find_colour(&img, CYAN);
    r.check("the Screenshots section shows the screenshot", shot.is_some(), format!("{shot:?}"));

    println!("== 2. a shelf file and a screenshot out of the panel into another app ==");
    for (name, from, path) in [("shelf image", thumb, pic.clone()), ("screenshot", shot, home.join("Pictures/Screenshots/shot.png").display().to_string())] {
        let Some(from) = from else {
            r.check(&format!("{name}: dragged out"), false, "not found on screen");
            continue;
        };
        let target = r.spawn("dragon-drop", &["--target", "--and-exit", "--print-path"], true)?;
        let at = r.wait_dragon().context("the dragon-drop target window did not open")?;
        r.drag(from, at)?;
        let printed = child_stdout(&mut r.children[target]);
        r.check(&format!("{name}: the other app received the file"), printed.lines().any(|l| l.trim() == path), format!("printed {:?}", printed.trim()));
        let _ = r.children[target].kill();
        util::sleep_ms(400);
    }
    r.check("dragging out did not change the shelf", r.shelf() == want, format!("{:?}", r.shelf()));

    println!("== 3. a hidden window's row or card out of the panel: unhide ==");
    r.kitty("dnd-hid")?;
    let id = r.window("dnd-hid").and_then(|w| w["id"].as_u64()).context("no dnd-hid id")?;
    r.ashd(&["scratch", "hide", "--id", &id.to_string()])?;
    r.check("dnd-hid is hidden", r.wait_hidden("dnd-hid", true), "");
    r.ashd(&["scratch", "open"])?;
    util::sleep_ms(600);
    let img = r.shot("03-row")?;
    let row = r.find_item(&img).context("no hidden window in the panel")?;
    // released inside the panel: nothing
    r.drag(row, (row.0, row.1 + 120))?;
    util::sleep_ms(400);
    r.check("a hidden window released inside the panel stays hidden", r.hidden("dnd-hid") == Some(true), "");
    let img = r.shot("04-row-again")?;
    let row = r.find_item(&img).context("no hidden window in the panel")?;
    r.drag(row, (700, 500))?;
    r.check("a hidden window dragged out and released over the desktop comes back", r.wait_hidden("dnd-hid", false), format!("{:?}", r.hidden("dnd-hid")));
    r.shot("05-unhidden")?;

    println!("== 4. a window Mod+dragged onto the panel is hidden ==");
    r.ashd(&["scratch", "open"])?;
    util::sleep_ms(600);
    let c = r.window_centre("dnd-hid").context("no dnd-hid position")?;
    r.kb.run("+alt")?;
    util::sleep_ms(150);
    r.drag(c, (c.0 + 200, c.1 + 40))?;
    r.kb.run("-alt")?;
    r.check("a window dropped over the desktop stays visible", r.hidden("dnd-hid") == Some(false), "");
    let before = r.shot("06-before-drop")?;
    let c = r.window_centre("dnd-hid").context("no dnd-hid position")?;
    let to = r.panel_centre();
    r.kb.run("+alt")?;
    util::sleep_ms(150);
    // the drag of `Run::drag`, with a screenshot before the release
    r.move_to(c.0, c.1)?;
    r.ptr.button(BTN_LEFT, true)?;
    util::sleep_ms(150);
    r.ptr.glide(c, (c.0 + 12, c.1 + 6), 4, 30)?;
    r.ptr.glide((c.0 + 12, c.1 + 6), to, 30, 25)?;
    util::sleep_ms(400);
    let over = r.hs.screenshot_settled(&r.out.join(format!("scratch-dnd-{}-07-over-panel.png", r.theme)))?;
    r.ptr.button(BTN_LEFT, false)?;
    util::sleep_ms(500);
    r.kb.run("-alt")?;
    let s = r.lay.scratch;
    let probe = (s.x + s.w - 20, s.y + s.h - 40);
    let (a, b) = (px(&before, probe.0, probe.1), px(&over, probe.0, probe.1));
    // the default insert hint is a light blue: blue clearly above red over the dark panel
    let tinted = b.is_some_and(|p| p[2] as i32 - p[0] as i32 > 30) && a != b;
    r.check("while a window is over the panel, the panel is tinted (drop hint)", tinted, format!("{a:?} -> {b:?} at {probe:?}"));
    // niri's own insert hint (where the window would land in the strip) is not drawn meanwhile
    let blue = |img: &RgbaImage| {
        (100..s.x - 100).step_by(40).flat_map(|x| (100..900).step_by(40).map(move |y| (x, y))).filter(|&(x, y)| px(img, x, y).is_some_and(|p| p[2] as i32 - p[0] as i32 > 30)).count()
    };
    r.check("no insert hint in the strip while the drop hint shows", blue(&over) <= blue(&before), format!("{} tinted probes, {} before", blue(&over), blue(&before)));
    r.check("a window dropped on the panel is hidden", r.wait_hidden("dnd-hid", true), format!("{:?}", r.hidden("dnd-hid")));
    let after = r.shot("08-dropped-window")?;
    let c_after = px(&after, probe.0, probe.1);
    r.check("the tint is gone after the drop", c_after == a, format!("{c_after:?}, before the drag {a:?}"));
    Ok(())
}
