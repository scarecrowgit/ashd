//! `cargo xtask keyboard`: Escape works in every popup, whatever its controls did a moment ago.
//!
//! A control that takes itself off the screen ("Disconnect", "Remove", "Clear all", "Cancel") takes
//! the keyboard focus with it. GPUI then sends keys to the window's root, past the panel and past
//! the overlay host's Escape, and the popup still holds the keyboard: nothing answers any more. The
//! host takes the focus back (`ashd-shell-core/src/keyboard.rs`); this checks it panel by panel with
//! real keys: open, Tab to the n-th control, Return, then Escape until it is closed.
//!
//! Return is not pressed where it starts a program or ends the session. What a panel may start
//! (`kitty`, `pavucontrol`, `xdg-open` …) are empty stand-ins in the PATH of the session.

use std::{
    fs,
    io::Write as _,
    os::unix::fs::PermissionsExt as _,
    path::PathBuf,
    process::{ExitCode, Stdio},
    time::Duration,
};

use anyhow::{Context, Result};
use ashd_tokens::ThemeName;
use clap::Args;

use crate::{
    check::each_theme,
    harness::{self, Harness},
    keys::Keyboard,
    nested::{StartOpts, parse_size},
    probes,
    shot::Via,
    util,
};

#[derive(Args)]
pub struct KeyboardArgs {
    /// Theme to run in: ash, lumen, or `all` (one after the other, a session each).
    #[arg(long, default_value = "all")]
    pub theme: String,
    #[arg(long, default_value = "1920x1080")]
    pub size: String,
    /// A niri config to use instead of the built-in one.
    #[arg(long)]
    pub niri_config: Option<PathBuf>,
    /// Do not `cargo build` the shell and the CLI first.
    #[arg(long)]
    pub no_build: bool,
}

pub fn dispatch(args: KeyboardArgs) -> Result<ExitCode> {
    Ok(if run(&args)? { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

/// Programs the panels offer to start.
const STAND_INS: [&str; 7] = ["kitty", "pavucontrol", "xdg-open", "blueman-manager", "nm-connection-editor", "spotify", "ashd-fm"];

struct Run {
    theme: ThemeName,
    hs: Harness,
    kb: Keyboard,
    rows: Vec<bool>,
}

impl Run {
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        println!("  {} {name}: {}", if ok { "PASS" } else { "FAIL" }, detail.into());
        self.rows.push(ok);
    }

    fn modal(&self) -> Option<String> {
        self.hs.status().ok().and_then(|s| s.modal)
    }

    /// Escape, at most `most` times (a page back, a menu, a search closed first). How many it took.
    fn escape(&mut self, most: usize) -> Result<Option<usize>> {
        for n in 0..=most {
            if util::wait_until(Duration::from_millis(500), Duration::from_millis(50), || self.modal().is_none().then_some(())).is_some() {
                return Ok(Some(n));
            }
            if n < most {
                self.kb.run("esc")?;
            }
        }
        Ok(None)
    }

    /// Open with `ashd ARGS`, press `keys`, and leave with Escape.
    fn leaves(&mut self, what: &str, open: &[&str], keys: &str) -> Result<()> {
        self.hs.ashd(open)?;
        let up = util::wait_until(Duration::from_secs(5), Duration::from_millis(50), || self.modal());
        if up.is_none() {
            self.check(what, false, "did not open");
            return Ok(());
        }
        util::sleep_ms(350);
        self.kb.run(keys)?;
        util::sleep_ms(350);
        let took = self.escape(4)?;
        self.check(what, took.is_some(), took.map_or("Escape is dead".into(), |n| format!("closed after {n} × Escape")));
        if took.is_none() {
            self.hs.ashd(&["dismiss"])?;
            util::sleep_ms(400);
        }
        Ok(())
    }

    /// [`Self::leaves`] for each of the first `controls` stops of the Tab key, pressed.
    fn each(&mut self, panel: &str, open: &[&str], controls: usize) -> Result<()> {
        for n in 1..=controls {
            self.leaves(&format!("{panel}, control {n} pressed"), open, &format!("{}return", "tab @40 ".repeat(n)))?;
        }
        Ok(())
    }

    /// A pick in a row of quick settings: with the keyboard on it Right or Left changes what `ashd ASK`
    /// says, and the other arrow changes it back. The popup stays open all the while.
    fn pick(&mut self, what: &str, ask: &[&str]) -> Result<()> {
        let says = |r: &Self| r.hs.ashd(ask).map(|o| o.stdout.trim().to_string());
        let before = says(self)?;
        self.hs.ashd(&["quick-settings", "--open"])?;
        util::sleep_ms(500);
        let mut found = None;
        'stops: for stop in 1..=16 {
            self.kb.run("tab")?;
            // the frame that shows the focus
            util::sleep_ms(150);
            for (there, back) in [("right", "left"), ("left", "right")] {
                self.kb.run(there)?;
                util::sleep_ms(400);
                let now = says(self)?;
                if now != before {
                    util::sleep_ms(400);
                    let open = self.modal().is_some();
                    self.check(&format!("{what} leaves the popup open"), open, if open { "open" } else { "closed" });
                    self.kb.run(back)?;
                    util::sleep_ms(400);
                    found = Some((stop, there, now, says(self)?));
                    break 'stops;
                }
            }
        }
        let ok = found.as_ref().is_some_and(|f| f.3 == before);
        self.check(what, ok, found.map_or("no stop of the Tab key changes it".into(), |(stop, there, now, after)| format!("stop {stop}, {there}: {before} -> {now} -> {after}")));
        let took = self.escape(4)?;
        self.check(&format!("{what}, then Escape"), took.is_some(), took.map_or("Escape is dead".into(), |n| format!("closed after {n} × Escape")));
        Ok(())
    }

    /// The swatches of the old theme row: a press changes the theme and leaves the popup open, a press on
    /// the one beside it goes back.
    fn swatches(&mut self) -> Result<()> {
        let says = |r: &Self| r.hs.ashd(&["theme", "get"]).map(|o| o.stdout.trim().to_string());
        let before = says(self)?;
        self.hs.ashd(&["quick-settings", "--open"])?;
        util::sleep_ms(500);
        let mut found = None;
        for stop in 1..=8 {
            self.kb.run("tab @200 return")?;
            util::sleep_ms(800);
            let now = says(self)?;
            if now != before {
                let open = self.modal().is_some();
                self.check("a pressed swatch leaves the popup open", open, if open { "open" } else { "closed" });
                let back = if self.theme == ThemeName::ALL[0] { "+shift tab -shift" } else { "tab" };
                self.kb.run(&format!("{back} @200 return"))?;
                util::sleep_ms(800);
                found = Some((stop, now, says(self)?));
                break;
            }
        }
        let ok = found.as_ref().is_some_and(|f| f.2 == before);
        self.check("the theme swatches", ok, found.map_or("no stop of the Tab key changes the theme".into(), |(stop, now, after)| format!("stop {stop}: {before} -> {now} -> {after}")));
        let took = self.escape(4)?;
        self.check("the theme swatches, then Escape", took.is_some(), took.map_or("Escape is dead".into(), |n| format!("closed after {n} × Escape")));
        Ok(())
    }

    /// The theme pick in quick settings, and with it the design. The popup stays, in the design it was
    /// opened in (`Panel::KEEPS_DESIGN`): closed by the switch it would leave no way to pick back.
    fn theme_pick(&mut self, arrows: bool) -> Result<()> {
        if arrows {
            self.pick("the theme pick", &["theme", "get"])?;
        } else {
            self.swatches()?;
        }
        let other = if self.theme == ThemeName::Ash { ThemeName::Lumen } else { ThemeName::Ash };
        self.set_theme(other)?;
        self.leaves("quick settings in the other design, after Tab", &["quick-settings", "--open"], "tab tab")?;
        self.set_theme(self.theme)
    }

    fn set_theme(&self, theme: ThemeName) -> Result<()> {
        self.hs.ashd(&["theme", "set", &theme.to_string(), "--no-reload"])?;
        util::sleep_ms(800);
        Ok(())
    }

    fn shell(&mut self, env: &[(&str, &str)]) -> Result<()> {
        self.hs.stop_shell();
        self.hs.start_shell_env(&[], env)?;
        self.hs.wait_ping(Duration::from_secs(90))
    }

    fn in_session(&self, program: &str, args: &[&str]) -> Result<()> {
        let mut c = self.hs.session.command(program);
        c.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        c.status().with_context(|| program.to_string())?;
        Ok(())
    }
}

pub fn run(args: &KeyboardArgs) -> Result<bool> {
    if !args.no_build {
        harness::build_bins()?;
        harness::build_examples()?;
    }
    let bin = tempfile::tempdir()?;
    for name in STAND_INS {
        let p = bin.path().join(name);
        fs::write(&p, "#!/bin/sh\n")?;
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755))?;
    }
    let path = format!("{}:{}", bin.path().display(), std::env::var("PATH").unwrap_or_default());
    // SAFETY: xtask has started no thread yet. The session (niri, the shell) inherits it.
    unsafe { std::env::set_var("PATH", path) };
    each_theme(&args.theme, |theme| run_in(args, theme))
}

fn run_in(args: &KeyboardArgs, theme: ThemeName) -> Result<bool> {
    let opts = StartOpts { size: parse_size(&args.size)?, niri_config: args.niri_config.clone(), with_bus: true, theme, ..Default::default() };
    let hs = Harness::new(&opts, Via::Grim)?;
    let kb = Keyboard::connect(&hs.session)?;
    let mut r = Run { theme, hs, kb, rows: Vec::new() };
    if let Err(e) = panels(&mut r, &probes::of(theme).keyboard) {
        r.check("ran to the end", false, format!("{e:#}"));
    }
    let panics = r.hs.panics();
    r.check("the shell logged no panic", panics.is_empty(), panics.join("; "));
    let failed = r.rows.iter().filter(|ok| !**ok).count();
    if failed > 0 {
        r.hs.save_log(&format!("keyboard-{theme}-shell.log"));
    }
    println!("\nkeyboard: {} checks, {failed} failed", r.rows.len());
    Ok(failed == 0)
}

fn panels(r: &mut Run, p: &probes::Keyboard) -> Result<()> {
    const QS: [&str; 2] = ["quick-settings", "--open"];
    println!("== quick settings ==");
    for &(view, controls) in p.settings {
        let net = if view == "wifi" { "wifi" } else { "nm" };
        r.shell(&[("ASHD_NET_MOCK", net), ("ASHD_BT_MOCK", "devices"), ("ASHD_QS_VIEW", view)])?;
        r.each(&format!("quick settings, {view}"), &QS, controls)?;
        // a pressed theme swatch is a pick like any other
        r.set_theme(r.theme)?;
    }

    println!("== picks in the rows ==");
    r.shell(&[("ASHD_NET_MOCK", "nm"), ("ASHD_AWAKE_MOCK", "lid")])?;
    r.pick("the Stay awake pick", &["caffeine", "status"])?;
    r.theme_pick(p.theme_arrows)?;

    println!("== the others ==");
    r.shell(&[("ASHD_NET_MOCK", "nm")])?;
    for k in 0..4 {
        r.in_session("notify-send", &["-a", "Chat", &format!("Message {k}"), "text"])?;
    }
    r.each("notifications", &["notifications", "--open"], 6)?;
    for text in ["one", "two", "three", "four", "five", "six"] {
        let mut c = r.hs.session.command("wl-copy").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().context("wl-copy")?;
        c.stdin.take().context("wl-copy")?.write_all(text.as_bytes())?;
        c.wait()?;
        util::sleep_ms(250);
    }
    r.each("clipboard", &["clipboard", "--open"], 7)?;
    r.each("calendar", &["calendar", "--open"], 4)?;
    r.each("theme switcher", &["theme", "pick", "--open"], 6)?;
    r.leaves("cheatsheet, after Tab", &["cheatsheet", "--open"], "tab tab tab")?;
    r.leaves("launcher, after Tab", &["launcher", "--open"], "tab tab tab")?;
    r.leaves("overview's map, after Tab", &["overview", "--map"], "tab tab")?;
    // The second Return is on "Cancel", which goes with the countdown. (Never on "Now".)
    r.leaves("session, a countdown cancelled by its button", &["session", "--open"], "up return @300 tab tab return")?;

    // The player's buttons go when the player quits.
    let mock = r.hs.bins.ashd.parent().map(|d| d.join("examples/mock_player")).filter(|p| p.exists());
    if let Some(mock) = mock {
        let mut child = r.hs.session.command(mock).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        util::sleep_ms(1200);
        r.hs.ashd(&["media", "--open"])?;
        util::sleep_ms(500);
        r.kb.run("tab @40 tab @40 tab")?;
        writeln!(child.stdin.as_mut().context("the mock has no stdin")?, "quit")?;
        child.wait()?;
        util::sleep_ms(600);
        let took = r.escape(4)?;
        r.check("media, the player quits under the focus", took.is_some(), took.map_or("Escape is dead".into(), |n| format!("closed after {n} × Escape")));
    } else {
        println!("  (media skipped: the mock_player example is not built)");
    }
    Ok(())
}
