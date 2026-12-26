//! `cargo xtask design-switch`: the theme switches the shell between two layouts while it runs
//! (`ashd_tokens::Design`), and nothing of the old one stays behind.
//!
//! What a running shell shows after a switch is compared, pixel by pixel, with a shell started in
//! that theme: the bare frame, every popup, the scratchpad. Then what is open during a switch: an
//! ordinary popup closes, the panels a theme is picked in stay, a password half typed is still there, a toast
//! and the OSD go on, the capture overlay holds the theme until it is closed, a recording runs on.
//! Chrome that only the new design has (the strip header, the canvas chip) is there at once below
//! quick settings, and takes no click meant for it.
//! "Try" and "Go back" leave niri's file as it was, also when the shell dies in between. Many
//! switches in a row, then a minute without input that must draw nothing.
//!
//! Pictures of what differs: `target-notes/design-switch-<name>-{want,got}.png`. The clock and the
//! date and the pointer are not compared.

use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    process::{Child, Command, ExitCode, Stdio},
    time::Duration,
};

use anyhow::{Context, Result};
use ashd_tokens::{Design, ThemeName};
use clap::Args;
use image::RgbaImage;

use crate::{
    harness::{self, Harness},
    keys::Keyboard,
    nested::{StartOpts, parse_size},
    pointer::Pointer,
    shot::Via,
    util,
};

#[derive(Args)]
pub struct DesignSwitchArgs {
    #[arg(long, default_value = "1920x1080")]
    pub size: String,
    /// A niri config to use instead of the built-in one.
    #[arg(long)]
    pub niri_config: Option<PathBuf>,
    /// Do not `cargo build` the shell and the CLI first.
    #[arg(long)]
    pub no_build: bool,
    /// Seconds without input in each design at the end (0: skip).
    #[arg(long, default_value_t = 60)]
    pub idle: u64,
    /// Only these parts (repeatable): frame, popups, passive (toast, OSD, capture, recording),
    /// chrome (what stands under an open popup), password, switcher, storm (twenty switches), idle.
    #[arg(long)]
    pub only: Vec<String>,
}

pub fn dispatch(args: DesignSwitchArgs) -> Result<ExitCode> {
    Ok(if run(&args)? { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

/// The popups that look the same whenever they are opened, and how to open them.
const POPUPS: [(&str, &[&str]); 9] = [
    ("launcher", &["launcher", "--open"]),
    ("quick-settings", &["quick-settings", "--open"]),
    ("notification-center", &["notifications", "--open"]),
    ("clipboard", &["clipboard", "--open"]),
    ("calendar", &["calendar", "--open"]),
    ("media", &["media", "--open"]),
    ("cheatsheet", &["cheatsheet", "--open"]),
    ("session", &["session", "--open"]),
    ("canvas-map", &["overview", "--map", "--open"]),
];

const PARTS: [&str; 8] = ["frame", "popups", "passive", "chrome", "password", "switcher", "storm", "idle"];

/// What stands over the windows: where (x, y, width, height), the designs that have it, on a canvas or not.
type Chrome = (&'static str, [u32; 4], &'static [Design], bool);
const CHROME: [Chrome; 3] = [
    ("the strip header", [64, 0, 1856, 40], &[Design::Classic], false),
    ("the canvas chip", [64, 0, 640, 42], &[Design::Classic], true),
    ("the minimap", [1630, 770, 290, 256], &Design::ALL, true),
];

/// Pixels of `area` that differ between two pictures, and those of the second that are not its ground.
fn compare(a: &RgbaImage, b: &RgbaImage, [x, y, w, h]: [u32; 4]) -> (usize, usize) {
    let ground = b.get_pixel(x + w - 1, y);
    let all = || (y..y + h).flat_map(move |py| (x..x + w).map(move |px| (px, py)));
    (all().filter(|&(x, y)| a.get_pixel(x, y) != b.get_pixel(x, y)).count(), all().filter(|&(x, y)| b.get_pixel(x, y) != ground).count())
}

/// Stays open through a switch, in the design it was opened in: a theme is picked in it.
const STAYS: &str = "quick-settings";

/// Clock and date, at the left end of the bar in both designs.
const CLOCK_W: u32 = 150;
const BAR_H: u32 = 52;
/// Where the pointer waits; niri hides it after a while.
const PARK: (i32, i32) = (1500, 400);

struct Run {
    hs: Harness,
    kb: Keyboard,
    ptr: Pointer,
    /// What a freshly started shell shows, by (theme, name).
    fresh: HashMap<(ThemeName, String), RgbaImage>,
    rows: Vec<bool>,
}

fn other(name: ThemeName) -> ThemeName {
    match name {
        ThemeName::Ash => ThemeName::Lumen,
        ThemeName::Lumen => ThemeName::Ash,
    }
}

/// Where a popup says how long the machine has been up (x, y from the bottom, width, height): a minute
/// may pass between the two pictures.
fn uptime(popup: &str, theme: ThemeName, width: u32) -> Option<[u32; 4]> {
    match (popup, theme.design()) {
        ("quick-settings", Design::Classic) => Some([360, 90, 130, 14]),
        ("session", Design::Classic) => Some([width - 130, 240, 120, 18]),
        ("session", Design::Lumen) => Some([width - 260, 276, 200, 16]),
        _ => None,
    }
}

/// Differing pixels outside of the clock, the pointer and `skip`.
fn differing(a: &RgbaImage, b: &RgbaImage, skip: Option<[u32; 4]>) -> usize {
    if a.dimensions() != b.dimensions() {
        return usize::MAX;
    }
    let h = a.height();
    a.enumerate_pixels()
        .zip(b.pixels())
        .filter(|((x, y, p), q)| {
            let clock = *x < CLOCK_W && *y + BAR_H >= h;
            let pointer = x.abs_diff(PARK.0 as u32) < 24 && y.abs_diff(PARK.1 as u32) < 24;
            let skipped = skip.is_some_and(|[l, up, w, t]| (l..l + w).contains(x) && (h - up..h - up + t).contains(y));
            !clock && !pointer && !skipped && p != q
        })
        .count()
}

impl Run {
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        println!("  {} {name}: {}", if ok { "PASS" } else { "FAIL" }, detail.into());
        self.rows.push(ok);
    }

    fn modal(&self) -> Option<String> {
        self.hs.status().ok().and_then(|s| s.modal)
    }

    fn wait_modal(&self, want: Option<&str>) -> bool {
        util::wait_until(Duration::from_secs(4), Duration::from_millis(50), || (self.modal().as_deref() == want).then_some(())).is_some()
    }

    /// Kinds of the surfaces of the running shell.
    fn surfaces(&self) -> Vec<String> {
        let mut v: Vec<String> = self.hs.status().map(|s| s.surfaces.into_iter().map(|s| s.kind).collect()).unwrap_or_default();
        v.sort();
        v
    }

    fn shot(&self) -> Result<RgbaImage> {
        self.hs.screenshot_settled(&self.hs.session.root.join("design-switch.png"))
    }

    fn set(&self, name: ThemeName) -> Result<()> {
        self.hs.ashd(&["theme", "set", name.label()])?;
        // the crossfade is 300 ms
        util::sleep_ms(700);
        Ok(())
    }

    fn start(&mut self, name: ThemeName) -> Result<()> {
        self.hs.stop_shell();
        let root = self.hs.session.root.display().to_string();
        let bus = self.hs.session.env_vars().into_iter().find(|(k, _)| k == "DBUS_SESSION_BUS_ADDRESS").map(|(_, v)| v).unwrap_or_default();
        let helper = format!("socket:{root}/fake-helper.sock");
        let env = [
            ("ASHD_FRAME_LOG", "1"),
            ("ASHD_BAR_FIXTURE", "calm"),
            ("ASHD_BAR_FLIP", "system"),
            ("ASHD_NET_MOCK", "vpn"),
            ("ASHD_POLKIT_BUS", bus.as_str()),
            ("ASHD_POLKIT_HELPER", helper.as_str()),
        ];
        self.hs.start_shell_env(&["--theme", name.label()], &env)?;
        self.hs.wait_ping(Duration::from_secs(90))?;
        self.hs.ashd(&["theme", "set", name.label()])?;
        util::sleep_ms(1500);
        Ok(())
    }

    /// Compare what is on the screen with a fresh shell of `theme`.
    fn same(&mut self, what: &str, name: &str, theme: ThemeName) -> Result<()> {
        let got = self.shot()?;
        let Some(want) = self.fresh.get(&(theme, name.to_string())) else {
            self.check(what, false, format!("no picture of a fresh {theme} shell"));
            return Ok(());
        };
        let n = differing(want, &got, uptime(name, theme, got.width()));
        if n > 0 {
            let dir = util::notes_dir();
            fs::create_dir_all(&dir)?;
            let file = what.replace(|c: char| !c.is_ascii_alphanumeric(), "-");
            want.save(dir.join(format!("design-switch-{file}-want.png")))?;
            got.save(dir.join(format!("design-switch-{file}-got.png")))?;
        }
        self.check(what, n == 0, format!("{n} pixels differ from a shell started in {theme}"));
        Ok(())
    }

    /// Pictures of a shell started in `theme`.
    fn fresh(&mut self, theme: ThemeName, popups: bool) -> Result<()> {
        self.start(theme)?;
        self.ptr.move_to(PARK.0, PARK.1)?;
        util::sleep_ms(300);
        let pic = self.shot()?;
        self.fresh.insert((theme, "frame".into()), pic);
        if popups {
            for (id, open) in POPUPS {
                self.hs.ashd(open)?;
                self.wait_modal(Some(id));
                util::sleep_ms(900);
                let pic = self.shot()?;
                self.fresh.insert((theme, id.into()), pic);
                self.close()?;
            }
            self.hs.ashd(&["scratch", "open"])?;
            util::sleep_ms(1500);
            let pic = self.shot()?;
            self.fresh.insert((theme, "scratchpad".into()), pic);
            self.hs.ashd(&["scratch", "close"])?;
            util::sleep_ms(900);
        }
        Ok(())
    }

    fn close(&self) -> Result<()> {
        self.hs.ashd(&["dismiss"])?;
        self.wait_modal(None);
        util::sleep_ms(400);
        Ok(())
    }

    /// The surfaces a design has with nothing open: the desk belongs to Lumen.
    fn right_surfaces(&mut self, what: &str, theme: ThemeName) {
        let have = self.surfaces();
        let wrong = match theme.design() {
            Design::Classic => have.iter().any(|k| k == "desk"),
            Design::Lumen => false,
        };
        let frame = ["bar", "rail"].iter().all(|k| have.iter().filter(|h| h == k).count() == 1);
        self.check(what, frame && !wrong, have.join(" "));
    }

    fn frame(&mut self) -> Result<()> {
        println!("== the bare frame ==");
        let first = ThemeName::Lumen;
        self.start(first)?;
        let before = self.surfaces();
        for name in [ThemeName::Ash, ThemeName::Lumen, ThemeName::Ash, ThemeName::Lumen] {
            self.set(name)?;
            self.same(&format!("frame, switched to {name}"), "frame", name)?;
            self.right_surfaces(&format!("surfaces in {name}"), name);
        }
        let after = self.surfaces();
        self.check("the same surfaces after the round trip", before == after, format!("{before:?} -> {after:?}"));
        Ok(())
    }

    fn popups(&mut self) -> Result<()> {
        for from in [ThemeName::Lumen, ThemeName::Ash] {
            let to = other(from);
            println!("== popups, {from} to {to} ==");
            for (id, open) in POPUPS {
                self.set(from)?;
                self.hs.ashd(open)?;
                let up = self.wait_modal(Some(id));
                util::sleep_ms(400);
                self.set(to)?;
                let gone = self.modal().is_none();
                if id == STAYS {
                    self.kb.run("esc")?;
                    let closed = self.wait_modal(None);
                    util::sleep_ms(400);
                    self.check(&format!("{id} stays in the switch to {to}"), up && !gone && closed, format!("opened: {up}, stayed: {}, Escape closed it: {closed}", !gone));
                } else {
                    self.check(&format!("{id} closes with the switch to {to}"), up && gone, format!("opened: {up}, closed: {gone}"));
                }
                self.same(&format!("frame after {id}, {to}"), "frame", to)?;
                self.hs.ashd(open)?;
                self.wait_modal(Some(id));
                util::sleep_ms(900);
                self.same(&format!("{id} in {to}"), id, to)?;
                self.kb.run("esc")?;
                let closed = self.wait_modal(None);
                self.check(&format!("{id} in {to}, Escape"), closed, if closed { "closed" } else { "Escape is dead" });
                self.close()?;
            }
            self.set(from)?;
            self.hs.ashd(&["scratch", "open"])?;
            util::sleep_ms(1200);
            self.set(to)?;
            util::sleep_ms(500);
            let up = self.surfaces().iter().any(|k| k == "scratchpad");
            self.check(&format!("the scratchpad stays, {to}"), up, "");
            self.same(&format!("scratchpad in {to}"), "scratchpad", to)?;
            self.hs.ashd(&["scratch", "close"])?;
            util::sleep_ms(900);
        }
        Ok(())
    }

    fn passive(&mut self) -> Result<()> {
        println!("== toasts, the OSD, a capture, a recording ==");
        for from in [ThemeName::Lumen, ThemeName::Ash] {
            let to = other(from);
            self.set(from)?;
            let mut c = self.hs.session.command("notify-send");
            // (transient: it is not kept, the bell has nothing to count afterwards)
            c.args(["-e", "-a", "Chat", "A message", "that outlives the switch"]).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
            self.hs.ashd(&["osd", "brightness", "+5"])?;
            util::sleep_ms(200);
            self.set(to)?;
            let up = self.surfaces().iter().any(|k| k == "overlay-passive");
            self.check(&format!("toast and OSD go on, {to}"), up, self.surfaces().join(" "));
            let gone = util::wait_until(Duration::from_secs(12), Duration::from_millis(200), || {
                (!self.surfaces().iter().any(|k| k == "overlay-passive")).then_some(())
            });
            self.check(&format!("and end on time, {to}"), gone.is_some(), "");
            self.hs.ashd(&["osd", "brightness", "-5"])?;
            util::sleep_ms(2500);

            self.set(from)?;
            self.hs.ashd(&["screenshot", "--open"])?;
            let up = self.wait_modal(Some("screenshot"));
            util::sleep_ms(600);
            let before = self.shot()?;
            self.set(to)?;
            let says = self.hs.ashd(&["theme", "get"])?.stdout;
            let (still, now) = (self.modal().as_deref() == Some("screenshot"), self.shot()?);
            self.fresh.insert((from, "capture".into()), before);
            let n = differing(&self.fresh[&(from, "capture".to_string())], &now, None);
            let what = format!("a capture holds the theme, {from}");
            self.check(&what, up && still, format!("the shell says {}", says.trim()));
            if n > 0 {
                self.same(&what, "capture", from)?;
            }
            self.close()?;
            util::sleep_ms(1500);
            self.same(&format!("the theme comes when the capture is closed, {to}"), "frame", to)?;
        }
        self.hs.ashd(&["record", "toggle"])?;
        if self.wait_modal(Some("screenshot")) {
            util::sleep_ms(900);
            self.ptr.move_to(500, 250)?;
            self.ptr.button(crate::pointer::BTN_LEFT, true)?;
            self.ptr.glide((500, 250), (900, 550), 12, 20)?;
            self.ptr.button(crate::pointer::BTN_LEFT, false)?;
            util::sleep_ms(400);
            self.kb.run("return")?;
            util::sleep_ms(2500);
            for name in ThemeName::ALL {
                self.set(name)?;
            }
            let o = self.hs.ashd(&["record", "stop"])?;
            self.check("a recording runs through two switches", o.code == Some(0), o.stdout.trim().to_string() + o.stderr.trim());
            util::sleep_ms(6500);
        } else {
            self.check("a recording runs through two switches", false, "the overlay did not open");
        }
        self.ptr.move_to(PARK.0, PARK.1)?;
        Ok(())
    }

    /// Chrome under a popup that stays open: a window on a strip, then on a canvas, quick settings
    /// open, the switch. The header, the chip and the minimap are compared with a shell of the new
    /// theme in which quick settings was opened over them.
    fn chrome(&mut self) -> Result<()> {
        println!("== chrome under quick settings ==");
        let kitty = util::find_in_path("kitty").context("kitty is not on PATH")?;
        let mut c = self.hs.session.command(kitty);
        c.args(["--class", "chromeprobe", "-o", "confirm_os_window_close=0", "-o", "cursor_blink_interval=0"]).args(util::STAND_IN);
        let window = Ended(c.stdout(Stdio::null()).stderr(Stdio::null()).spawn().context("starting kitty")?);
        util::sleep_ms(2500);
        for canvas in [false, true] {
            if canvas {
                self.hs.ashd(&["canvas", "toggle"])?;
                util::sleep_ms(1000);
            }
            let mode = if canvas { "canvas" } else { "strip" };
            for to in [ThemeName::Ash, ThemeName::Lumen] {
                self.start(to)?;
                self.open_settings()?;
                let want = self.chrome_shot(canvas)?;
                self.start(other(to))?;
                self.open_settings()?;
                self.set(to)?;
                let got = self.chrome_shot(canvas)?;
                let up = self.modal().as_deref() == Some(STAYS);
                for (name, area, designs) in CHROME.iter().filter(|c| c.3 == canvas).map(|c| (c.0, c.1, c.2)) {
                    let (n, drawn) = compare(&want, &got, area);
                    let there = !designs.contains(&to.design()) || drawn > 200;
                    let what = format!("{name} on a {mode} under quick settings, switched to {to}");
                    if n > 0 || !there {
                        let dir = util::notes_dir();
                        fs::create_dir_all(&dir)?;
                        want.save(dir.join(format!("design-switch-chrome-{mode}-{to}-want.png")))?;
                        got.save(dir.join(format!("design-switch-chrome-{mode}-{to}-got.png")))?;
                    }
                    self.check(&what, up && n == 0 && there, format!("{n} pixels differ, {drawn} drawn; quick settings open: {up}"));
                }
                if !canvas && to.design() == Design::Classic {
                    // the header's own button: the click is the popup's, which it closes
                    self.ptr.move_to(1702, 22)?;
                    self.ptr.button(crate::pointer::BTN_LEFT, true)?;
                    self.ptr.button(crate::pointer::BTN_LEFT, false)?;
                    let closed = self.wait_modal(None);
                    self.check("a click on the header closes quick settings", closed, "");
                    self.ptr.move_to(PARK.0, PARK.1)?;
                }
                self.close()?;
                let gone = self.surfaces();
                let left = gone.iter().any(|k| k == "overlay-passive");
                let right = canvas || to.design() == Design::Classic;
                self.check(&format!("the overlay under the popup, afterwards ({mode}, {to})"), left == right, gone.join(" "));
            }
        }
        self.hs.ashd(&["canvas", "toggle"])?;
        drop(window);
        util::sleep_ms(1000);
        Ok(())
    }

    fn open_settings(&mut self) -> Result<()> {
        self.ptr.move_to(PARK.0, PARK.1)?;
        self.hs.ashd(&["quick-settings", "--open"])?;
        self.wait_modal(Some(STAYS));
        util::sleep_ms(700);
        Ok(())
    }

    /// The cards of a canvas hide when nothing moves: move the view first.
    fn chrome_shot(&self, canvas: bool) -> Result<RgbaImage> {
        if canvas {
            self.hs.ashd(&["canvas", "zoom-out"])?;
            util::sleep_ms(300);
            self.hs.ashd(&["canvas", "fit"])?;
            util::sleep_ms(700);
        }
        let path = self.hs.session.root.join("design-switch-chrome.png");
        self.hs.screenshot(&path)?;
        Ok(image::open(&path)?.to_rgba8())
    }

    /// Half a password typed, the switch, the other half: the right password lets the request pass.
    fn password(&mut self) -> Result<()> {
        println!("== a password half typed ==");
        let Some(mock) = self.mock() else {
            println!("  (skipped: the polkit_mock example is not built)");
            return Ok(());
        };
        let socket = self.hs.session.root.join("fake-helper.sock");
        let mut serve = Ended(self.hs.session.command(&mock).args(["serve", "--helper-socket"]).arg(&socket).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?);
        util::sleep_ms(800);
        for from in [ThemeName::Lumen, ThemeName::Ash] {
            let to = other(from);
            // (the agent registers when the shell starts)
            self.start(from)?;
            util::sleep_ms(800);
            let uid = nix::unistd::getuid().as_raw().to_string();
            let mut begin = self.begin(&mock, &uid)?;
            let up = self.wait_modal(Some("polkit-dialog"));
            util::sleep_ms(700);
            self.kb.run("h @40 u @40 n @40 t")?;
            util::sleep_ms(300);
            self.set(to)?;
            let still = self.modal().as_deref() == Some("polkit-dialog");
            self.kb.run("e @40 r @40 2 @40 return")?;
            let done = self.wait_modal(None);
            let code = util::wait_until(Duration::from_secs(4), Duration::from_millis(50), || begin.0.try_wait().ok().flatten());
            let ok = up && still && done && code.is_some_and(|c| c.success());
            self.check(&format!("the password dialog survives the switch to {to}"), ok, format!("opened: {up}, stays: {still}, accepted: {done} ({code:?})"));
            self.close()?;
        }
        let _ = serve.0.kill();
        Ok(())
    }

    fn mock(&self) -> Option<PathBuf> {
        self.hs.bins.ashd.parent().map(|d| d.join("examples/polkit_mock")).filter(|p| p.exists())
    }

    fn begin(&self, mock: &PathBuf, uid: &str) -> Result<Ended> {
        let mut c: Command = self.hs.session.command(mock);
        c.args(["begin", "--action", "org.freedesktop.policykit.exec", "--uids", uid, "--message", "A switch in the middle"]);
        Ok(Ended(c.stdout(Stdio::null()).stderr(Stdio::null()).spawn().context("polkit_mock begin")?))
    }

    fn picker(&mut self) -> Result<()> {
        println!("== the theme switcher ==");
        let state = self.hs.session.env_vars().into_iter().find(|(k, _)| k == "ASHD_STATE_DIR").map(|(_, v)| PathBuf::from(v)).context("ASHD_STATE_DIR")?;
        let niri = state.join("generated/niri.kdl");
        let read = |p: &PathBuf| fs::read_to_string(p).unwrap_or_default();
        // Lumen's switcher tries a theme on; Classic's applies one with Enter and nothing before.
        let from = ThemeName::Lumen;
        self.start(from)?;
        let (kept, file) = (read(&niri), read(&state.join("theme")));
        self.hs.ashd(&["theme", "pick", "--open"])?;
        let up = self.wait_modal(Some("theme-switcher"));
        util::sleep_ms(500);
        self.kb.run("right")?;
        util::sleep_ms(1200);
        let (still, tried) = (self.modal().as_deref() == Some("theme-switcher"), read(&niri));
        self.check("the switcher stays while a theme is tried", up && still, format!("{:?}", self.modal()));
        let one = tried != kept && !tried.is_empty() && read(&state.join("theme")) == file;
        self.check("niri follows, nothing is kept", one, tried.lines().next().unwrap_or("(no file)").to_string());
        self.kb.run("esc")?;
        let closed = self.wait_modal(None);
        util::sleep_ms(1200);
        self.check("Escape goes back", closed && read(&niri) == kept, if read(&niri) == kept { "niri.kdl is as it was" } else { "niri.kdl differs" });
        self.same("frame after going back", "frame", from)?;

        self.hs.ashd(&["theme", "pick", "--open"])?;
        self.wait_modal(Some("theme-switcher"));
        util::sleep_ms(500);
        self.kb.run("right")?;
        util::sleep_ms(1200);
        self.hs.crash_shell(); // nobody goes back
        let left = read(&niri) != kept;
        self.hs.start_shell(&[])?;
        self.hs.wait_ping(Duration::from_secs(90))?;
        util::sleep_ms(1200);
        self.check("the shell after a crash gives niri the kept theme", left && read(&niri) == kept, format!("left tried on: {left}"));
        Ok(())
    }

    fn storm(&mut self) -> Result<()> {
        println!("== twenty switches ==");
        self.start(ThemeName::Lumen)?;
        let before = self.surfaces();
        for i in 0..20 {
            self.hs.ashd(&["theme", "set", ThemeName::ALL[i % 2].label()])?;
            util::sleep_ms(if i % 3 == 0 { 120 } else { 450 });
        }
        util::sleep_ms(1500);
        self.same("the frame after twenty switches", "frame", ThemeName::Lumen)?;
        let after = self.surfaces();
        self.check("the same surfaces after twenty switches", before == after, format!("{before:?} -> {after:?}"));
        Ok(())
    }

    fn idle(&mut self, seconds: u64) -> Result<()> {
        println!("== {seconds} s without input ==");
        for name in ThemeName::ALL {
            self.set(name)?;
            util::sleep_ms(2500);
            let from = fs::read_to_string(&self.hs.shell_log)?.lines().count();
            util::sleep_ms(seconds * 1000);
            let log = fs::read_to_string(&self.hs.shell_log)?;
            let busy: Vec<String> = log
                .lines()
                .skip(from)
                .filter_map(|l| l.split_once("frames/s ").map(|(_, n)| n))
                .filter(|n| n.split_whitespace().any(|kv| !kv.ends_with("=0")))
                .map(|n| n.split_whitespace().filter(|kv| !kv.ends_with("=0")).collect::<Vec<_>>().join(" "))
                .collect();
            // the clock's minute, and a reading of a meter that the fixture does not hold still
            let ok = busy.len() as u64 <= 1 + seconds / 30 && busy.iter().all(|b| b.starts_with("bar=") && !b.contains(' '));
            self.check(&format!("{name} draws nothing"), ok, format!("{} seconds with a frame {busy:?}", busy.len()));
        }
        Ok(())
    }
}

/// A child that does not outlive the check.
struct Ended(Child);

impl Drop for Ended {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn run(args: &DesignSwitchArgs) -> Result<bool> {
    let (w, h) = parse_size(&args.size)?;
    if !args.no_build {
        harness::build_bins()?;
    }
    let hs = Harness::new(&StartOpts { size: (w, h), niri_config: args.niri_config.clone(), with_bus: true, ..Default::default() }, Via::Grim)?;
    let kb = Keyboard::connect(&hs.session)?;
    let ptr = Pointer::connect(&hs.session, w, h)?;
    let mut r = Run { hs, kb, ptr, fresh: HashMap::new(), rows: Vec::new() };
    if let Err(e) = all(&mut r, args) {
        r.check("ran to the end", false, format!("{e:#}"));
    }
    let failed = r.rows.iter().filter(|ok| !**ok).count();
    if failed > 0 {
        r.hs.save_log("design-switch-shell.log");
    }
    println!("\ndesign-switch: {} checks, {failed} failed", r.rows.len());
    Ok(failed == 0)
}

fn all(r: &mut Run, args: &DesignSwitchArgs) -> Result<()> {
    let wants = |part: &str| args.only.is_empty() || args.only.iter().any(|o| o == part);
    if let Some(o) = args.only.iter().find(|o| !PARTS.contains(&o.as_str())) {
        anyhow::bail!("--only {o}: one of {PARTS:?}");
    }
    println!("(pictures of a fresh shell of each theme)");
    for name in ThemeName::ALL {
        r.fresh(name, wants("popups"))?;
    }
    // One shell log per start: look for a panic at the end of each part.
    for (part, run) in [
        ("frame", Run::frame as fn(&mut Run) -> Result<()>),
        ("popups", Run::popups),
        ("passive", Run::passive),
        ("chrome", Run::chrome),
        ("password", Run::password),
        ("switcher", Run::picker),
        ("storm", Run::storm),
    ] {
        if wants(part) {
            run(r)?;
            r.no_panic(part);
        }
    }
    if args.idle > 0 && wants("idle") {
        r.idle(args.idle)?;
        r.no_panic("idle");
    }
    Ok(())
}

impl Run {
    fn no_panic(&mut self, part: &str) {
        let panics = self.hs.panics();
        self.check(&format!("no panic: {part}"), panics.is_empty(), panics.join("; "));
    }
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    #[test]
    fn the_clock_is_not_compared_and_everything_else_is() {
        let a = RgbaImage::from_pixel(1920, 1080, Rgba([0, 0, 0, 255]));
        let mut b = a.clone();
        b.put_pixel(30, 1050, Rgba([255; 4]));
        assert_eq!(differing(&a, &b, None), 0);
        b.put_pixel(30, 1000, Rgba([255; 4]));
        b.put_pixel(200, 1050, Rgba([255; 4]));
        assert_eq!(differing(&a, &b, None), 2);
        assert_eq!(differing(&a, &RgbaImage::new(1, 1), None), usize::MAX);
    }
}
