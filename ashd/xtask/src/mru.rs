//! `cargo xtask mru`: the recent-windows switcher (Super+Tab) of the ashd niri fork, driven with
//! real key presses through a virtual keyboard ([`crate::keys`]) in a nested session with
//! `assets/nested-niri-mru.kdl` (the generated config's switcher binds, `fullscreen-workspaces`,
//! `create-workspaces-by-index`, a hidden `scratch` workspace, `Mod` = Super also when nested).
//! Set `NIRI=` the fork's binary. Every case checks the focused window and the active workspace
//! over niri IPC after Super is released:
//!
//! 1. from a window fullscreen on its fullscreen workspace to a window on a normal workspace and
//!    back, quick tap (released before the switcher shows) and held (released while it shows);
//! 2. between two normal workspaces;
//! 3. `Mod+grave` (same app only) across workspaces;
//! 4. a window on the hidden `scratch` workspace is never offered;
//! 5. from a fullscreen window to a canvas workspace and back;
//! 6. with `ELECTRON=<electron binary>`: the same from an Electron window that made itself
//!    fullscreen (`setFullScreen`), like the Claude desktop app, also with Super+Ctrl+Down: a
//!    plain one, one that re-activates itself (xdg-activation) when it gets the keyboard (what
//!    Claude Desktop does: the switch bounced back) and one that does so when it loses it.
//!
//! The session gets the shell's theme fragment (`ashd-state/generated/niri.kdl`), like the
//! desktop. Lumen's has the switcher's band (`ashd_tokens::render::NIRI_FOCUS_LIGHT`, a niri
//! fork that knows it): the held cases then also look for the band in the picture, and
//! 7. `Delete` closes the chosen window.
//! Ash has niri's own switcher: the held cases see that it is up and is not the band.
//!
//! Screenshots of the open switcher land in `target-notes/mru-<theme>-<n>-<name>.png`.

use std::{
    fs,
    path::PathBuf,
    process::{Child, ExitCode, Stdio},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use ashd_tokens::{Design, ThemeName, render, tokens};
use clap::Args;

use crate::{
    check::each_theme,
    keys::Keyboard,
    nested::{Session, StartOpts, parse_size},
    shot::{self, Via},
    util,
};

#[derive(Args)]
pub struct MruArgs {
    /// Theme to run in: ash, lumen, or `all` (one after the other, a session each).
    #[arg(long, default_value = "all")]
    pub theme: String,
    #[arg(long, default_value = "1920x1080")]
    pub size: String,
    #[arg(long, value_enum, default_value = "grim")]
    pub via: Via,
    /// A niri config to use instead of `assets/nested-niri-mru.kdl`.
    #[arg(long)]
    pub niri_config: Option<PathBuf>,
}

pub fn dispatch(args: MruArgs) -> Result<ExitCode> {
    Ok(if run(&args)? { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

struct Run {
    session: Session,
    theme: ThemeName,
    via: Via,
    notes: PathBuf,
    n: usize,
    kb: Keyboard,
    children: Vec<Child>,
    rows: Vec<(String, bool)>,
}

/// Height of the switcher's band, `recent-windows { band { height } }` of the fragment.
const BAND_H: u32 = 400;

/// (focused window id, active workspace id, its fullscreen window id)
type Focus = (Option<u64>, Option<u64>, Option<u64>);

impl Run {
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        println!("  {} {name}: {}", if ok { "PASS" } else { "FAIL" }, detail.into());
        self.rows.push((name.to_string(), ok));
    }

    fn niri(&self, args: &[&str]) -> Result<String> {
        let mut cmd = self.session.command(util::resolve_tool("NIRI", "niri", "niri")?);
        cmd.arg("msg").args(args);
        let c = util::run_captured(cmd, Duration::from_secs(10))?;
        if c.code != Some(0) {
            bail!("niri msg {}: exit {:?}: {}", args.join(" "), c.code, c.stderr.trim());
        }
        Ok(c.stdout)
    }

    fn json(&self, what: &str) -> Result<serde_json::Value> {
        let out = self.niri(&["--json", what])?;
        serde_json::from_str(out.trim()).with_context(|| format!("niri msg --json {what}: {out}"))
    }

    fn action(&self, args: &[&str]) -> Result<()> {
        let mut a = vec!["action"];
        a.extend_from_slice(args);
        self.niri(&a).map(|_| ())
    }

    fn windows(&self) -> Result<Vec<serde_json::Value>> {
        Ok(self.json("windows")?.as_array().cloned().unwrap_or_default())
    }

    fn id_of(&self, app_id: &str) -> Result<u64> {
        self.windows()?
            .iter()
            .find(|w| w["app_id"].as_str() == Some(app_id))
            .and_then(|w| w["id"].as_u64())
            .with_context(|| format!("no window with app id {app_id}"))
    }

    fn workspace_of(&self, id: u64) -> Result<u64> {
        self.windows()?
            .iter()
            .find(|w| w["id"].as_u64() == Some(id))
            .and_then(|w| w["workspace_id"].as_u64())
            .with_context(|| format!("no window {id}"))
    }

    fn focus(&self) -> Result<Focus> {
        let win = self.windows()?.iter().find(|w| w["is_focused"].as_bool() == Some(true)).and_then(|w| w["id"].as_u64());
        let ws = self.json("workspaces")?;
        let active = ws.as_array().and_then(|a| a.iter().find(|w| w["is_active"].as_bool() == Some(true)).cloned());
        Ok((win, active.as_ref().and_then(|w| w["id"].as_u64()), active.as_ref().and_then(|w| w["fullscreen_window_id"].as_u64())))
    }

    /// Open a kitty window with `class`; returns its id.
    fn kitty(&mut self, class: &str) -> Result<u64> {
        let kitty = util::find_in_path("kitty").context("kitty is not on PATH")?;
        let mut cmd = self.session.command(kitty);
        cmd.args(["--class", class, "-o", "confirm_os_window_close=0"]).args(util::STAND_IN).stdout(Stdio::null()).stderr(Stdio::null());
        self.children.push(cmd.spawn().context("starting kitty")?);
        self.wait_window(class)
    }

    fn wait_window(&self, app_id: &str) -> Result<u64> {
        util::wait_until(Duration::from_secs(30), Duration::from_millis(200), || self.id_of(app_id).ok())
            .with_context(|| format!("window {app_id} did not open"))
    }

    /// Focus `id` and let the switcher's focus lock-in (debounce) pass.
    fn focus_window(&self, id: u64) -> Result<()> {
        self.action(&["focus-window", "--id", &id.to_string()])?;
        util::sleep_ms(1200);
        Ok(())
    }

    /// The workspace `id` is on is shown and `id` has the focus.
    fn expect(&mut self, name: &str, id: u64) -> Result<()> {
        util::sleep_ms(400);
        let ws = self.workspace_of(id)?;
        let got = self.focus()?;
        self.check(name, got.0 == Some(id) && got.1 == Some(ws), format!("want window {id} on workspace {ws}, got {got:?}"));
        Ok(())
    }

    fn tap(&mut self, key: &str) -> Result<()> {
        self.kb.run(&format!("+super {key} -super"))
    }

    /// Whether this theme's switcher is the fork's band.
    fn has_band(&self) -> bool {
        render::NIRI_FOCUS_LIGHT && self.theme.design() == Design::Lumen
    }

    /// Super held, `key` tapped, the open switcher shot, then Super released.
    fn hold(&mut self, key: &str, shot: &str) -> Result<()> {
        let before = self.notes.join(format!("mru-{}-before.png", self.theme));
        shot::capture(&self.session, &before, self.via)?;
        self.kb.run(&format!("+super {key} @700"))?;
        self.n += 1;
        let p = self.notes.join(format!("mru-{}-{:02}-{shot}.png", self.theme, self.n));
        shot::capture(&self.session, &p, self.via)?;
        self.kb.run("-super")?;
        self.check_switcher(shot, &shot::load(&before)?, &shot::load(&p)?);
        Ok(())
    }

    /// Lumen (board `Switcher`): a band [`BAND_H`] high in the middle of the screen, its edges in it,
    /// read in the first pixel column, left of the previews. Ash: something else is up.
    fn check_switcher(&mut self, name: &str, before: &image::RgbaImage, img: &image::RgbaImage) {
        let c = &tokens(self.theme).colors;
        let top = (img.height() - BAND_H) / 2;
        let at = |y: u32| img.get_pixel(0, y).0;
        let rgb = |c: ashd_tokens::Rgba| [c.r, c.g, c.b, 255];
        let (edges, fill) = ([at(top), at(top + BAND_H - 1)], [at(top + 1), at(top + BAND_H / 2), at(top + BAND_H - 2)]);
        let band = edges == [rgb(c.frame); 2] && fill == [rgb(c.bg); 3];
        if self.has_band() {
            let what = format!("{name}: the switcher is a band of {BAND_H} px across the screen");
            self.check(&what, band, format!("edges {edges:?}, inside {fill:?}"));
        } else {
            let changed = before.pixels().zip(img.pixels()).filter(|(a, b)| a != b).count();
            let what = format!("{name}: niri's own switcher is up");
            self.check(&what, !band && changed > 10_000, format!("{changed} px differ from the desktop, edges {edges:?}"));
        }
    }

    /// Write the theme fragment that the config includes, and see that niri takes it: after an
    /// error it would go on with the old config.
    fn apply_fragment(&mut self) -> Result<()> {
        let dir = self.session.root.join("ashd-state/generated");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("niri.kdl"), render::niri_kdl(tokens(self.theme)))?;
        let mut cmd = self.session.command(util::resolve_tool("NIRI", "niri", "niri")?);
        cmd.args(["validate", "-c"]).arg(self.session.root.join("niri.kdl"));
        let c = util::run_captured(cmd, Duration::from_secs(10))?;
        self.check("niri takes the theme fragment", c.code == Some(0), c.stderr.lines().last().unwrap_or_default());
        self.action(&["load-config-file"])?;
        util::sleep_ms(500);
        Ok(())
    }
}

pub fn run(args: &MruArgs) -> Result<bool> {
    each_theme(&args.theme, |theme| run_in(args, theme))
}

fn run_in(args: &MruArgs, theme: ThemeName) -> Result<bool> {
    let (w, h) = parse_size(&args.size)?;
    let config = args.niri_config.clone().unwrap_or_else(|| util::workspace_root().join("xtask/assets/nested-niri-mru.kdl"));
    let opts = StartOpts { size: (w, h), die_with_parent: true, niri_config: Some(config), theme, ..Default::default() };
    let session = Session::start(&opts)?;
    println!("mru: nested niri in {}", session.root.display());
    let kb = Keyboard::connect(&session)?;
    let notes = util::notes_dir();
    fs::create_dir_all(&notes)?;
    let mut r = Run { session, theme, via: args.via, notes, n: 0, kb, children: Vec::new(), rows: Vec::new() };
    let res = r.apply_fragment().and_then(|()| scenarios(&mut r));
    for c in &mut r.children {
        let _ = c.kill();
        let _ = c.wait();
    }
    if let Err(e) = res {
        r.check("scenarios ran to the end", false, format!("{e:#}"));
    }
    let failed = r.rows.iter().filter(|x| !x.1).count();
    println!("\nmru: {} checks, {failed} failed", r.rows.len());
    let log = r.session.root.join("niri.log");
    let _ = fs::copy(&log, r.notes.join(format!("mru-{theme}-niri.log")));
    Ok(failed == 0)
}

fn scenarios(r: &mut Run) -> Result<()> {
    // `fs` alone on workspace 1 (it becomes its fullscreen workspace's origin), `a` and `b` on 2.
    println!("== set-up: like the live desktop ==");
    let fs = r.kitty("mru-fs")?;
    let a = r.kitty("mru-a")?;
    let b = r.kitty("mru-b")?;
    for id in [b, a] {
        r.action(&["focus-window", "--id", &id.to_string()])?;
        r.action(&["move-column-to-workspace", "2"])?;
    }
    r.focus_window(b)?;
    r.focus_window(a)?;
    r.focus_window(fs)?;
    r.action(&["fullscreen-window"])?;
    util::sleep_ms(1200);
    let got = r.focus()?;
    r.check("the fullscreen window has a fullscreen workspace", got.2 == Some(fs), format!("{got:?}"));

    println!("== fullscreen workspace <-> normal workspace ==");
    r.tap("tab")?;
    r.expect("tap from the fullscreen window goes to the last used other window", a)?;
    util::sleep_ms(800);
    r.tap("tab")?;
    r.expect("tap back to the fullscreen window", fs)?;
    util::sleep_ms(800);
    r.hold("tab", "open-over-fullscreen")?;
    r.expect("held switcher from the fullscreen window, released", a)?;
    util::sleep_ms(800);
    r.hold("tab", "open-back-to-fullscreen")?;
    r.expect("held switcher back to the fullscreen window", fs)?;
    util::sleep_ms(800);
    r.kb.run("+super tab tab -super")?;
    r.expect("two taps of Tab from the fullscreen window: the second most recent other window", b)?;

    println!("== two normal workspaces ==");
    let c = r.kitty("mru-c")?;
    r.action(&["move-column-to-workspace", "3"])?;
    r.focus_window(c)?;
    r.focus_window(a)?;
    r.tap("tab")?;
    r.expect("tap between two normal workspaces", c)?;
    util::sleep_ms(800);
    r.tap("tab")?;
    r.expect("and back", a)?;

    println!("== same app only (Mod+grave) ==");
    let k1 = r.kitty("mru-same")?;
    r.action(&["move-column-to-workspace", "3"])?;
    let k2 = {
        let before: Vec<u64> = r.windows()?.iter().filter_map(|w| w["id"].as_u64()).collect();
        let kitty = util::find_in_path("kitty").context("kitty is not on PATH")?;
        let mut cmd = r.session.command(kitty);
        cmd.args(["--class", "mru-same", "-o", "confirm_os_window_close=0"]).args(util::STAND_IN).stdout(Stdio::null()).stderr(Stdio::null());
        r.children.push(cmd.spawn()?);
        util::wait_until(Duration::from_secs(30), Duration::from_millis(200), || {
            r.windows().ok()?.iter().filter_map(|w| w["id"].as_u64()).find(|id| !before.contains(id))
        })
        .context("second mru-same window")?
    };
    r.focus_window(k1)?;
    r.focus_window(a)?;
    r.focus_window(k2)?;
    r.tap("grave")?;
    r.expect("Mod+grave goes to the same app's window on another workspace (not to the more recent other app)", k1)?;

    println!("== the hidden scratch workspace ==");
    r.action(&["move-window-to-workspace", "--window-id", &k2.to_string(), "--focus", "false", "scratch"])?;
    util::sleep_ms(500);
    let offered = (1..=6)
        .map(|n| -> Result<Option<u64>> {
            r.focus_window(fs)?;
            r.kb.run(&format!("+super {} -super", vec!["tab"; n].join(" ")))?;
            util::sleep_ms(400);
            Ok(r.focus()?.0)
        })
        .collect::<Result<Vec<_>>>()?;
    r.check("a window on the scratch workspace is never offered", !offered.contains(&Some(k2)), format!("focus after 1..6 Tabs: {offered:?}, scratch window {k2}"));

    println!("== canvas workspace ==");
    r.focus_window(a)?;
    r.action(&["toggle-workspace-mode"])?;
    util::sleep_ms(800);
    r.focus_window(fs)?;
    r.tap("tab")?;
    r.expect("tap from the fullscreen window to a canvas window", a)?;
    util::sleep_ms(800);
    r.hold("tab", "open-over-canvas")?;
    r.expect("held switcher from the canvas back to the fullscreen window", fs)?;

    if r.has_band() {
        println!("== Delete in the open switcher ==");
        let gone = r.kitty("mru-gone")?;
        r.focus_window(gone)?;
        r.focus_window(a)?;
        let before = r.windows()?.len();
        r.kb.run("+super tab @700")?;
        r.kb.run("delete @700")?;
        let closed = r.id_of("mru-gone").is_err();
        r.kb.run("-super")?;
        util::sleep_ms(400);
        let left = r.windows()?.len();
        let got = r.focus()?;
        r.check("Delete closes the chosen window, and only it", closed && left + 1 == before, format!("{before} windows before, {left} after, focus {got:?}"));
    }

    if let Some(electron) = std::env::var_os("ELECTRON") {
        r.focus_window(a)?;
        r.action(&["toggle-workspace-mode"])?;
        // A plain Electron window, then two that re-activate themselves (xdg-activation) when
        // they get the keyboard (like Claude Desktop: Super+Tab away from it bounced back 12-20
        // ms later, focus-workspace-down did not) or when they lose it.
        for (react, what) in [("", "plain"), ("focus:focus", "re-activates itself on getting the keyboard"), ("blur:focus", "re-activates itself on losing the keyboard")] {
            println!("== an Electron window fullscreen by its own request: {what} ==");
            r.action(&["focus-workspace", "1"])?;
            let app = util::workspace_root().join("xtask/assets/eprobe");
            let mut cmd = r.session.command(&electron);
            cmd.args(["--no-sandbox", "--ozone-platform=wayland"])
                .arg(&app)
                .env("EPROBE_FULLSCREEN", "1500")
                .env("EPROBE_REACT", react)
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let mut child = cmd.spawn().context("starting electron")?;
            let res = electron_case(r, a, what);
            let _ = child.kill();
            let _ = child.wait();
            util::wait_until(Duration::from_secs(10), Duration::from_millis(200), || r.id_of("eprobe").is_err().then_some(()));
            res?;
        }
    } else {
        println!("== (no ELECTRON=: Electron case skipped) ==");
    }
    Ok(())
}

/// From the fullscreen Electron window to `a` (the last used other window) and back, by quick
/// tap, held switcher and focus-workspace-down; the switch must stay.
fn electron_case(r: &mut Run, a: u64, what: &str) -> Result<()> {
    let e = r.wait_window("eprobe")?;
    let full = util::wait_until(Duration::from_secs(20), Duration::from_millis(200), || r.focus().ok().filter(|f| f.2 == Some(e)));
    r.check(&format!("{what}: the Electron window made itself fullscreen"), full.is_some(), format!("{:?}", r.focus()?));
    r.focus_window(a)?;
    r.focus_window(e)?;
    r.tap("tab")?;
    r.expect(&format!("{what}: tap from the fullscreen Electron window"), a)?;
    util::sleep_ms(800);
    r.tap("tab")?;
    r.expect(&format!("{what}: tap back to the Electron window"), e)?;
    util::sleep_ms(800);
    r.hold("tab", "open-over-electron")?;
    r.expect(&format!("{what}: held switcher from the fullscreen Electron window"), a)?;
    r.focus_window(e)?;
    let ws = r.workspace_of(e)?;
    r.kb.run("+super +ctrl down -ctrl -super")?;
    util::sleep_ms(600);
    let got = r.focus()?;
    r.check(
        &format!("{what}: Super+Ctrl+Down from the fullscreen Electron window"),
        got.0 != Some(e) && got.1 != Some(ws),
        format!("left window {e} on workspace {ws}, got {got:?}"),
    );
    Ok(())
}
