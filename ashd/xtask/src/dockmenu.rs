//! `cargo xtask dock-menu`: pin and unpin dock apps by right click and by `ashd dock`, with real
//! pointer events (a virtual pointer on the headless parent, which sway hands to the nested niri
//! window like a physical mouse, see [`crate::pointer`]) and real keys (virtual keyboard) in a
//! nested session whose `ASHD_STATE_DIR` is `$root/ashd-state`.
//!
//! Fixture (before the shell starts, `$root/home`): `shell.json` pinning `pinned-a` and `pinned-c`
//! (the Nix list), desktop entries `pinned-a`, `pinned-c`, `run-b` (no icon: the generic glyph);
//! `kitty --class run-b` and `kitty --class ghost` (no desktop entry) are the running apps.
//!
//! Scenarios (each prints PASS / FAIL):
//! 1. the dock shows the Nix list then the running apps; right click on `run-b` opens the menu
//!    ("New window", "Pin to the dock", "Close window", above the button); a click on the second row
//!    pins it: the state file
//!    holds the Nix list + `run-b`, the menu is gone, the button is a pinned one;
//! 2. `run-b` closes: its button stays (pinned); right click on it shows "Unpin from the dock", on
//!    `pinned-a` (not running) too; unpinning `pinned-a` removes its button;
//! 3. a running app (`ghost`, no desktop entry, so no "New window") is pinned by its window app id,
//!    with ↵ on the first row;
//! 4. Escape and a click outside close the menu without changing anything;
//! 5. `ashd dock pin|unpin|reset` change the running shell's dock at once (no restart), a corrupt
//!    state file is the Nix list, the real `~/.local/state/ashd` is never written;
//! 6. with 40 pins the row stays between the status block and the end group, and its last button
//!    opens the list of the apps that did not fit.
//!
//! In `ash` (the Classic design) the menu is the old one ("Pin to dock", "Close window"; no "New
//! window", no keys but Escape), the launcher button left of the apps has no menu, and 6 does not
//! apply: the old row grows to the right.
//!
//! Screenshots (+ 4x crops of the menu) go to `--evidence` (default `target-notes/`).

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, ExitCode, Stdio},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use clap::Args;
use ashd_tokens::{Design, ThemeName};
use image::{RgbaImage, imageops};

use crate::{
    check::{each_theme, layout_for, px, rgb},
    harness::{self, Harness},
    keys::Keyboard,
    pointer::{BTN_LEFT, BTN_RIGHT, Pointer},
    nested::{StartOpts, parse_size},
    shot::Via,
    util,
};

#[derive(Args)]
pub struct DockMenuArgs {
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

pub fn dispatch(args: DockMenuArgs) -> Result<ExitCode> {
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

pub fn run(args: &DockMenuArgs) -> Result<bool> {
    if !args.no_build {
        harness::build_bins()?;
    }
    each_theme(&args.theme, |theme| run_in(args, theme))
}

fn run_in(args: &DockMenuArgs, theme: ThemeName) -> Result<bool> {
    let (w, h) = parse_size(&args.size)?;
    let live_state = ashd_tokens::state::state_dir().join(ashd_tokens::dock_pins::FILE_NAME);
    let live_before = fs::metadata(&live_state).ok().and_then(|m| m.modified().ok());

    let opts = StartOpts { size: (w, h), niri_config: args.niri_config.clone(), theme, ..Default::default() };
    let mut hs = Harness::new(&opts, args.via)?;
    install(&hs.session.root)?;
    hs.start_shell(&[])?;
    hs.wait_ping(Duration::from_secs(90)).context("waiting for ashd ping")?;
    println!("dock-menu: ashd-shell is up in {}", hs.session.root.display());
    let kb = Keyboard::connect(&hs.session)?;
    let ptr = Pointer::connect(&hs.session, w, h)?;
    let out = args.evidence.clone().unwrap_or_else(util::notes_dir);
    fs::create_dir_all(&out)?;
    let mut r = Run { theme, hs, kb, ptr, out, w: w as i32, h: h as i32, rows: Vec::new(), children: Vec::new() };
    let res = scenarios(&mut r);
    if let Err(e) = res {
        r.check("scenarios ran to the end", false, format!("{e:#}"));
        r.hs.save_log(&format!("dock-menu-{theme}-shell.log"));
    }
    let panics = r.hs.panics();
    r.check("the shell logged no panic", panics.is_empty(), panics.join("; "));
    let live_after = fs::metadata(&live_state).ok().and_then(|m| m.modified().ok());
    r.check(
        "the live ~/.local/state/ashd/dock.json was not touched",
        live_before == live_after,
        format!("{} {live_before:?} -> {live_after:?}", live_state.display()),
    );
    for c in &mut r.children {
        let _ = c.kill();
        let _ = c.wait();
    }
    let failed = r.rows.iter().filter(|x| !x.1).count();
    println!("\ndock-menu: {} checks, {failed} failed", r.rows.len());
    Ok(failed == 0)
}

fn install(root: &Path) -> Result<()> {
    let home = root.join("home");
    let apps = home.join(".local/share/applications");
    fs::create_dir_all(&apps)?;
    for id in ["pinned-a", "pinned-c", "run-b"] {
        fs::write(
            apps.join(format!("{id}.desktop")),
            format!("[Desktop Entry]\nType=Application\nName={id}\nExec=true\nStartupWMClass={id}\n"),
        )?;
    }
    let cfg = home.join(".config/ashd");
    fs::create_dir_all(&cfg)?;
    fs::write(cfg.join("shell.json"), "{ \"dock\": [\"pinned-a.desktop\", \"pinned-c.desktop\"] }\n")?;
    Ok(())
}

impl Run {
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        println!("  {} {name}: {}", if ok { "PASS" } else { "FAIL" }, detail.into());
        self.rows.push((name.to_string(), ok));
    }

    fn state_file(&self) -> PathBuf {
        self.hs.session.root.join("ashd-state").join(ashd_tokens::dock_pins::FILE_NAME)
    }

    /// The user's pins as the state file holds them (`None`: no file).
    fn pins(&self) -> Option<Vec<String>> {
        ashd_tokens::dock_pins::read(&self.state_file()).ok().flatten()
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

    fn window_id(&self, app_id: &str) -> Option<u64> {
        let out = self.niri(&["--json", "windows"]).ok()?;
        let v: serde_json::Value = serde_json::from_str(out.trim()).ok()?;
        v.as_array()?.iter().find(|w| w["app_id"].as_str() == Some(app_id))?["id"].as_u64()
    }

    fn kitty(&mut self, class: &str) -> Result<u64> {
        let kitty = util::find_in_path("kitty").context("kitty is not on PATH")?;
        let mut cmd = self.hs.session.command(kitty);
        cmd.args(["--class", class, "-o", "confirm_os_window_close=0"]).args(util::STAND_IN).stdout(Stdio::null()).stderr(Stdio::null());
        self.children.push(cmd.spawn().context("starting kitty")?);
        util::wait_until(Duration::from_secs(30), Duration::from_millis(200), || self.window_id(class))
            .with_context(|| format!("window {class} did not open"))
    }

    fn close_window(&self, app_id: &str) -> Result<()> {
        let id = self.window_id(app_id).with_context(|| format!("no window {app_id}"))?;
        self.niri(&["action", "close-window", "--id", &id.to_string()])?;
        util::wait_until(Duration::from_secs(10), Duration::from_millis(100), || self.window_id(app_id).is_none().then_some(()))
            .with_context(|| format!("window {app_id} did not close"))
    }

    fn modal(&self) -> Option<String> {
        self.hs.status().ok().and_then(|s| s.modal)
    }

    fn wait_modal(&self, want: Option<&str>) -> bool {
        util::wait_until(Duration::from_secs(5), Duration::from_millis(100), || (self.modal().as_deref() == want).then_some(()))
            .is_some()
    }

    // ── pointer (a virtual pointer on the headless parent) ──

    fn move_to(&mut self, x: i32, y: i32) -> Result<()> {
        self.ptr.move_to(x, y)?;
        util::sleep_ms(250);
        Ok(())
    }

    fn click(&mut self, button: u32) -> Result<()> {
        self.ptr.click(button)?;
        util::sleep_ms(400);
        Ok(())
    }

    fn right_click_at(&mut self, x: i32, y: i32) -> Result<()> {
        self.move_to(x, y)?;
        self.click(BTN_RIGHT)
    }

    fn left_click_at(&mut self, x: i32, y: i32) -> Result<()> {
        self.move_to(x, y)?;
        self.click(BTN_LEFT)
    }

    // ── screen ──

    fn classic(&self) -> bool {
        self.theme.design() == Design::Classic
    }

    /// What differs between the designs: (Lumen's, Classic's).
    fn pick<T>(&self, lumen: T, classic: T) -> T {
        if self.classic() { classic } else { lumen }
    }

    /// Height of a menu of `rows` rows, and how far it stands above the bar. The old one has rows of
    /// 30 with 4 px around them in a 1 px border, and a separator (9) before its second row.
    fn menu_size(&self, rows: i32) -> (i32, i32) {
        self.pick((40 * rows + 14, 12), (30 * rows + 10 + 9 * (rows - 1), 8))
    }

    fn shot(&self, name: &str) -> Result<RgbaImage> {
        let path = self.out.join(format!("dock-menu-{}-{name}.png", self.theme));
        self.hs.screenshot_settled(&path)
    }

    /// Centres of the app buttons, left to right.
    fn dock_centres(&self, img: &RgbaImage) -> Vec<i32> {
        let t = ashd_tokens::tokens(self.theme);
        let lay = layout_for(t, self.w, self.h);
        crate::dock::dock_centres(img, &lay, t)
    }

    /// Settle, then the app buttons' centres (the dock has nothing else).
    fn app_buttons(&self, name: &str) -> Result<(RgbaImage, Vec<i32>)> {
        let img = self.shot(name)?;
        let c = self.dock_centres(&img);
        Ok((img, c))
    }

    fn bar_cy(&self) -> i32 {
        let lay = layout_for(ashd_tokens::tokens(self.theme), self.w, self.h);
        lay.bar.y + lay.bar.h / 2
    }

    /// Wait until the dock has `n` app buttons; the settled screenshot and their centres.
    fn wait_buttons(&self, n: usize, name: &str) -> Result<(RgbaImage, Vec<i32>)> {
        let mut last = self.app_buttons(name)?;
        for _ in 0..12 {
            if last.1.len() == n {
                break;
            }
            util::sleep_ms(250);
            last = self.app_buttons(name)?;
        }
        Ok(last)
    }

    /// The menu of `rows` rows (`DockPeek.dc.html`, view "menu"): 240 wide, rows of 40 with 6 px
    /// around them inside a 1 px border, 12 above the bar, centred on the button; `surface` fill
    /// and the first row on the `line` plate. Returns its output rectangle if the pixels agree.
    /// (The outermost pixel is the lit frame's: not probed.)
    fn menu_rect(&self, img: &RgbaImage, centre_x: i32, rows: i32) -> Option<(i32, i32, i32, i32)> {
        let t = ashd_tokens::tokens(self.theme);
        let (surface, plate) = (rgb(t.colors.surface), rgb(t.colors.line));
        let lay = layout_for(t, self.w, self.h);
        let (mw, (mh, gap)) = (240, self.menu_size(rows));
        let top = lay.bar.y - gap - mh;
        let on = |left: i32| {
            if self.classic() {
                // the shared menu of ashd-ui: a `line` border, square, `surface` inside
                let line = plate;
                let sides = (top + 5..top + mh - 5).step_by(5);
                let border_ok = (left + 20..left + 200).step_by(20).all(|x| px(img, x, top) == Some(line))
                    && sides.clone().all(|y| px(img, left, y) == Some(line) && px(img, left + mw - 1, y) == Some(line));
                let fill_ok = px(img, left + 6, top + 3) == Some(surface) && px(img, left + mw - 7, top + mh - 4) == Some(surface);
                return border_ok && fill_ok && (rows == 1 || px(img, left + 100, top + 5 + 30 + 4) == Some(line));
            }
            // the padding all the way down on both sides, nothing of the menu outside of it
            let sides = (top + 16..top + mh - 16).step_by(8);
            let fill_ok = sides.clone().all(|y| px(img, left + 4, y) == Some(surface) && px(img, left + mw - 5, y) == Some(surface));
            let end_ok = sides.clone().all(|y| px(img, left - 3, y) != Some(surface) && px(img, left + mw + 2, y) != Some(surface));
            let edge_ok = px(img, left + mw / 2, top + 4) == Some(surface) && px(img, left + mw / 2, top - 3) != Some(surface);
            // left of the first row's glyph, and of the second one's
            let plate_ok = px(img, left + 12, top + 27) == Some(plate) && px(img, left + 12, top + 67) == Some(surface);
            fill_ok && end_ok && edge_ok && plate_ok
        };
        // (the button's centre may sit between two pixels, its glyph a little beside it)
        (centre_x - mw / 2 - 2..=centre_x - mw / 2 + 2).find(|l| on(*l)).map(|left| (left, top, mw, mh))
    }

    /// Middle of row `row` (from 0) of a menu of `rows` rows.
    fn menu_row_y(&self, rows: i32, row: i32) -> i32 {
        let lay = layout_for(ashd_tokens::tokens(self.theme), self.w, self.h);
        let (h, gap) = self.menu_size(rows);
        lay.bar.y - gap - h + self.pick(7 + 40 * row + 20, 5 + 39 * row + 15)
    }

    fn save_menu_crop(&self, img: &RgbaImage, name: &str, centre_x: i32) -> Result<()> {
        let lay = layout_for(ashd_tokens::tokens(self.theme), self.w, self.h);
        let (x0, y0) = ((centre_x - 150).max(0), lay.bar.y - 12 - 134 - 16);
        let crop = imageops::crop_imm(img, x0 as u32, y0 as u32, 300, (lay.h - y0) as u32).to_image();
        let big = imageops::resize(&crop, crop.width() * 4, crop.height() * 4, imageops::FilterType::Nearest);
        big.save(self.out.join(format!("dock-menu-{}-{name}-4x.png", self.theme)))?;
        Ok(())
    }

    fn escape(&mut self) -> Result<()> {
        self.kb.run("esc")?;
        util::sleep_ms(300);
        Ok(())
    }
}

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn scenarios(r: &mut Run) -> Result<()> {
    // niri needs a moment before kitty can open; the apps service before the dock has its buttons
    println!("== 1. pin a running app from its menu ==");
    r.kitty("run-b")?;
    r.kitty("ghost")?;
    let (_, centres) = r.wait_buttons(4, "01-before")?;
    r.check("the dock shows pinned-a, pinned-c, run-b, ghost", centres.len() == 4, format!("buttons at x {centres:?}"));
    if centres.len() != 4 {
        bail!("cannot find the dock buttons");
    }
    let cy = r.bar_cy();
    r.check("no user list yet: the Nix list applies", r.pins().is_none() && !r.state_file().exists(), "");
    let listed = r.ashd(&["dock", "list"])?;
    r.check("ashd dock list is the Nix list", listed.contains("pinned-a") && listed.contains("\"default\""), listed.trim().to_string());

    // run-b is the third button
    let run_b = centres[2];
    r.right_click_at(run_b, cy)?;
    r.check("right click on a running, unpinned app opens the dock menu", r.wait_modal(Some("dock-menu")), format!("modal {:?}", r.modal()));
    util::sleep_ms(500);
    let img = r.shot("02-menu-pin")?;
    // "New window", "Pin to the dock", "Close window"; the old one without the first
    let rows = r.pick(3, 2);
    let rect = r.menu_rect(&img, run_b, rows);
    r.check(&format!("the menu has {rows} rows and stands centred above the button"), rect.is_some(), format!("{rect:?}"));
    r.save_menu_crop(&img, "02-menu-pin", run_b)?;
    let entry_y = r.menu_row_y(rows, rows - 2);
    r.left_click_at(run_b, entry_y)?;
    r.check("choosing closes the menu", r.wait_modal(None), format!("modal {:?}", r.modal()));
    let want = names(&["pinned-a.desktop", "pinned-c.desktop", "run-b"]);
    let got = util::wait_until(Duration::from_secs(3), Duration::from_millis(100), || (r.pins().as_ref() == Some(&want)).then_some(()));
    r.check("the state file is the Nix list plus run-b", got.is_some(), format!("{:?}", r.pins()));
    let (_, c) = r.wait_buttons(4, "03-after-pin")?;
    r.check("the dock still has four buttons, run-b now pinned", c.len() == 4, format!("{c:?}"));

    println!("== 2. a pinned app survives its window; unpin ==");
    r.close_window("run-b")?;
    let (_, c) = r.wait_buttons(4, "04-run-b-closed")?;
    r.check("run-b closed: its button stays (pinned)", c.len() == 4, format!("{c:?}"));
    r.right_click_at(c[2], cy)?;
    r.check("right click on a pinned app opens the menu", r.wait_modal(Some("dock-menu")), format!("modal {:?}", r.modal()));
    util::sleep_ms(500);
    let img = r.shot("05-menu-unpin")?;
    let rows = r.pick(2, 1);
    let rect = r.menu_rect(&img, c[2], rows);
    r.check(&format!("without a window the menu has {rows}: no \"Close\""), rect.is_some(), format!("{rect:?}"));
    r.save_menu_crop(&img, "05-menu-unpin", c[2])?;
    r.escape()?;
    r.check("Escape closes the menu", r.wait_modal(None), format!("modal {:?}", r.modal()));
    r.check("Escape changed nothing", r.pins().as_ref() == Some(&want), format!("{:?}", r.pins()));

    // pinned-a (not running) is the first button
    r.right_click_at(c[0], cy)?;
    r.check("right click on pinned-a opens the menu", r.wait_modal(Some("dock-menu")), format!("modal {:?}", r.modal()));
    util::sleep_ms(500);
    let img = r.shot("06-menu-unpin-idle")?;
    r.save_menu_crop(&img, "06-menu-unpin-idle", c[0])?;
    // "New window", "Unpin from the dock"
    let entry_y = r.menu_row_y(rows, rows - 1);
    r.left_click_at(c[0], entry_y)?;
    r.check("choosing closes the menu", r.wait_modal(None), format!("modal {:?}", r.modal()));
    let want = names(&["pinned-c.desktop", "run-b"]);
    let got = util::wait_until(Duration::from_secs(3), Duration::from_millis(100), || (r.pins().as_ref() == Some(&want)).then_some(()));
    r.check("unpinned pinned-a: the state file lost it", got.is_some(), format!("{:?}", r.pins()));
    let (_, c) = r.wait_buttons(3, "07-after-unpin")?;
    r.check("pinned-a is gone from the dock (not running)", c.len() == 3, format!("{c:?}"));

    println!("== 3. an app without a desktop entry is pinned by its window app id ==");
    // order now: pinned-c, run-b (pinned, idle), ghost (running)
    r.right_click_at(c[2], cy)?;
    r.check("right click on ghost opens the menu", r.wait_modal(Some("dock-menu")), format!("modal {:?}", r.modal()));
    util::sleep_ms(500);
    // "Pin to the dock", "Close window": nothing is known to open another window of it
    let img = r.shot("08-menu-pin-ghost")?;
    let rect = r.menu_rect(&img, c[2], 2);
    r.check("its menu has no \"New window\"", rect.is_some(), format!("{rect:?}"));
    if r.classic() {
        let y = r.menu_row_y(2, 0);
        r.left_click_at(c[2], y)?;
    } else {
        // the pointer still rests on the button: the choice is the keyboard's
        r.kb.run("down up return")?;
    }
    util::sleep_ms(300);
    r.check("choosing the first row closes the menu", r.wait_modal(None), format!("modal {:?}", r.modal()));
    let want = names(&["pinned-c.desktop", "run-b", "ghost"]);
    let got = util::wait_until(Duration::from_secs(3), Duration::from_millis(100), || (r.pins().as_ref() == Some(&want)).then_some(()));
    r.check("ghost is stored by its window app id", got.is_some(), format!("{:?}", r.pins()));
    r.close_window("ghost")?;
    let (_, c) = r.wait_buttons(3, "09-ghost-closed")?;
    r.check("ghost closed: its pinned button stays", c.len() == 3, format!("{c:?}"));

    println!("== 4. dismissing, and what has no menu ==");
    r.right_click_at(c[1], cy)?;
    r.check("menu open", r.wait_modal(Some("dock-menu")), "");
    r.left_click_at(900, 400)?;
    r.check("a click outside closes the menu", r.wait_modal(None), format!("modal {:?}", r.modal()));
    r.check("and changes nothing", r.pins().as_ref() == Some(&want), format!("{:?}", r.pins()));
    if r.classic() {
        r.right_click_at(c[0] - crate::dock::classic::LAUNCHER, cy)?;
        util::sleep_ms(400);
        r.check("right click on the launcher button opens no menu", r.modal().is_none(), format!("modal {:?}", r.modal()));
        r.left_click_at(c[0] - crate::dock::classic::LAUNCHER, cy)?;
        r.check("a click on it opens the launcher", r.wait_modal(Some("launcher")), format!("modal {:?}", r.modal()));
        r.escape()?;
        r.check("Escape closes the launcher", r.wait_modal(None), format!("modal {:?}", r.modal()));
        // (off the dock: the cursor would count as a button)
        r.move_to(900, 400)?;
    } else {
        // no launcher button, no separator: the apps alone are the row, in the middle of the output
        let mid = (c[0] + c[c.len() - 1]) / 2;
        r.check("the row of apps stands in the middle", (mid - r.w / 2).abs() <= 2, format!("{c:?}, middle {mid}"));
    }

    println!("== 5. ashd dock changes the running dock ==");
    r.ashd(&["dock", "unpin", "ghost"])?;
    let (_, c) = r.wait_buttons(2, "10-cli-unpin")?;
    r.check("`ashd dock unpin ghost`: the button goes, no restart", c.len() == 2, format!("{c:?}"));
    r.ashd(&["dock", "pin", "pinned-a.desktop"])?;
    let (_, c) = r.wait_buttons(3, "11-cli-pin")?;
    r.check("`ashd dock pin pinned-a.desktop`: a button comes", c.len() == 3, format!("{c:?}"));
    r.check("the state file says so", r.pins().as_ref() == Some(&names(&["pinned-c.desktop", "run-b", "pinned-a.desktop"])), format!("{:?}", r.pins()));
    fs::write(r.state_file(), "{ corrupt")?;
    let (_, c) = r.wait_buttons(2, "12-corrupt")?;
    r.check("a corrupt state file: the Nix list (pinned-a, pinned-c)", c.len() == 2, format!("{c:?}"));
    let alive = r.hs.shell_alive();
    r.check("the shell survived it", alive, "");
    r.ashd(&["dock", "reset"])?;
    r.check("reset deleted the state file", !r.state_file().exists(), "");
    let (_, c) = r.wait_buttons(2, "13-reset")?;
    r.check("after reset the dock is the Nix list", c.len() == 2, format!("{c:?}"));

    if r.classic() {
        return Ok(());
    }
    println!("== 6. more apps than fit ==");
    for i in 0..40 {
        r.ashd(&["dock", "pin", &format!("many-{i}")])?;
    }
    util::sleep_ms(1500);
    let img = r.shot("14-many")?;
    let t = ashd_tokens::tokens(r.theme);
    let (row, left, right) = crate::dock::dock_row(&img, &layout_for(t, r.w, r.h), t);
    r.check(
        "42 pins: the row ends before both neighbours",
        row.len() > 15 && row.len() < 42 && left >= 20 && right >= 20,
        format!("{} buttons, {left} px to the status block, {right} px to the end group", row.len()),
    );
    let Some(&last) = row.last() else { bail!("no dock") };
    r.left_click_at(last, cy)?;
    r.check("the last button opens the list of the rest", r.wait_modal(Some("dock-menu")), format!("modal {:?}", r.modal()));
    util::sleep_ms(500);
    let rest = 42 - (row.len() as i32 - 1);
    let img = r.shot("15-rest")?;
    let lay = layout_for(t, r.w, r.h);
    let (x, y) = (last - 108, lay.bar.y - 12 - 7 - 40 * rest + 20);
    let first_on = px(&img, x, y) == Some(rgb(t.colors.line)) && px(&img, x, y - 40) != Some(rgb(t.colors.line));
    r.check("a row for each of them, the first one chosen", first_on, format!("{rest} rows"));
    r.escape()?;
    r.check("Escape closes it", r.wait_modal(None), format!("modal {:?}", r.modal()));
    r.ashd(&["dock", "reset"])?;
    Ok(())
}
