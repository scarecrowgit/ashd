//! `rice` — the CLI every keybind calls. Shell features go over rice-ipc
//! (`$XDG_RUNTIME_DIR/rice/shell.sock`); theme files, niri helpers and `sys` tasks run
//! locally. Exit status: 0 ok, 1 error, 2 rice-shell not running.
//!
//! Owner: plumbing.

use std::process::ExitCode;

use anyhow::{Context as _, bail};
use clap::{Parser, Subcommand, ValueEnum};
use rice_ipc::{
    CanvasOp, IpcError, LauncherMode, OsdRequest, PanelOp, Request, Response, ScratchOp, ThemeRequest, VolumeChange,
};
use rice_tokens::{ThemeName, state};

#[derive(Parser)]
#[command(name = "rice", version, about = "Control the rice desktop shell")]
struct Cli {
    /// Print the raw JSON response.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Clone, Copy, ValueEnum)]
enum Mode {
    Calc,
    Files,
    Run,
    Emoji,
    Web,
}

#[derive(clap::Args, Clone, Copy)]
struct PanelArgs {
    /// Open instead of toggling.
    #[arg(long, conflicts_with = "close")]
    open: bool,
    /// Close instead of toggling.
    #[arg(long)]
    close: bool,
}

impl PanelArgs {
    fn op(self) -> PanelOp {
        if self.open {
            PanelOp::Open
        } else if self.close {
            PanelOp::Close
        } else {
            PanelOp::Toggle
        }
    }
}

#[derive(Subcommand)]
enum Cmd {
    /// Toggle the launcher.
    Launcher {
        #[arg(long, value_enum)]
        mode: Option<Mode>,
        #[command(flatten)]
        panel: PanelArgs,
    },
    /// Toggle the clipboard picker.
    Clipboard(PanelArgs),
    /// Toggle the notification centre.
    Notifications(PanelArgs),
    /// Toggle quick settings.
    QuickSettings(PanelArgs),
    /// Toggle the session / power menu.
    Session(PanelArgs),
    /// Toggle the keybinding cheatsheet.
    Cheatsheet(PanelArgs),
    /// Change a value and show the OSD.
    Osd {
        #[command(subcommand)]
        what: OsdCmd,
    },
    /// Scratchpad visibility.
    Scratch {
        #[arg(value_enum)]
        op: ScratchArg,
    },
    /// Application helpers.
    App {
        #[command(subcommand)]
        cmd: AppCmd,
    },
    /// Canvas mode.
    Canvas {
        #[arg(value_enum)]
        op: CanvasArg,
    },
    /// Lock the session.
    Lock,
    /// Themes (5: ash ink midnight moss dusk).
    Theme {
        #[command(subcommand)]
        cmd: ThemeCmd,
    },
    /// NixOS helpers.
    Sys {
        #[command(subcommand)]
        cmd: SysCmd,
    },
    /// Start (or reuse) a tmux session running `claude remote-control` for the cwd.
    ClaudeRc,
    /// Shell status (surfaces, theme, modal) as JSON.
    Status,
    /// Check that rice-shell answers.
    Ping,
    /// Close the open modal / popup.
    Dismiss,
    /// Quit rice-shell.
    QuitShell,
    /// Print shell completions.
    Completions { shell: clap_complete::Shell },
}

#[derive(Subcommand)]
enum OsdCmd {
    /// `+N` / `-N` percent points, or `mute` (toggle).
    Volume {
        #[arg(allow_hyphen_values = true)]
        change: String,
    },
    /// Toggle microphone mute.
    MicMute,
    /// `+N` / `-N` percent points.
    Brightness {
        #[arg(allow_hyphen_values = true)]
        change: String,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum ScratchArg {
    Hide,
    Show,
    Toggle,
}

#[derive(Subcommand)]
enum AppCmd {
    /// Close every window of the focused window's app id (niri).
    Quit,
}

#[derive(Clone, Copy, ValueEnum)]
enum CanvasArg {
    Toggle,
    ZoomIn,
    ZoomOut,
    Fit,
    Home,
}

#[derive(Subcommand)]
enum ThemeCmd {
    /// Print the current theme.
    Get,
    /// Persist, write the theme files, reload consumers, switch the shell (crossfade).
    Set {
        name: ThemeName,
        /// Do not signal kitty / niri (tests: the nested session must not touch live apps).
        #[arg(long)]
        no_reload: bool,
    },
    /// `set` the next theme.
    Cycle {
        #[arg(long)]
        no_reload: bool,
    },
    /// (Re)write the theme files of the persisted theme and reload consumers.
    Apply {
        #[arg(long)]
        quiet: bool,
        #[arg(long)]
        no_reload: bool,
    },
}

#[derive(Subcommand)]
enum SysCmd {
    /// Write hosts/<host>/hardware-configuration.nix from nixos-generate-config.
    GenerateHardwareConfig { host: String },
    /// Sync FlClashX profiles.
    FlclashxSync,
}

fn signed(s: &str) -> anyhow::Result<i32> {
    s.trim().trim_start_matches('+').parse::<i32>().with_context(|| format!("expected +N or -N, got `{s}`"))
}

fn to_request(cmd: &Cmd) -> anyhow::Result<Option<Request>> {
    Ok(Some(match cmd {
        Cmd::Launcher { mode, panel } => Request::Launcher {
            op: panel.op(),
            mode: mode.map(|m| match m {
                Mode::Calc => LauncherMode::Calc,
                Mode::Files => LauncherMode::Files,
                Mode::Run => LauncherMode::Run,
                Mode::Emoji => LauncherMode::Emoji,
                Mode::Web => LauncherMode::Web,
            }),
        },
        Cmd::Clipboard(p) => Request::Clipboard { op: p.op() },
        Cmd::Notifications(p) => Request::Notifications { op: p.op() },
        Cmd::QuickSettings(p) => Request::QuickSettings { op: p.op() },
        Cmd::Session(p) => Request::Session { op: p.op() },
        Cmd::Cheatsheet(p) => Request::Cheatsheet { op: p.op() },
        Cmd::Osd { what } => Request::Osd(match what {
            OsdCmd::Volume { change } if change == "mute" => OsdRequest::Volume(VolumeChange::Mute),
            OsdCmd::Volume { change } => OsdRequest::Volume(VolumeChange::Step(signed(change)?)),
            OsdCmd::MicMute => OsdRequest::MicMute,
            OsdCmd::Brightness { change } => OsdRequest::Brightness(signed(change)?),
        }),
        Cmd::Scratch { op } => Request::Scratch(match op {
            ScratchArg::Hide => ScratchOp::Hide,
            ScratchArg::Show => ScratchOp::Show,
            ScratchArg::Toggle => ScratchOp::Toggle,
        }),
        Cmd::Canvas { op } => Request::Canvas(match op {
            CanvasArg::Toggle => CanvasOp::Toggle,
            CanvasArg::ZoomIn => CanvasOp::ZoomIn,
            CanvasArg::ZoomOut => CanvasOp::ZoomOut,
            CanvasArg::Fit => CanvasOp::Fit,
            CanvasArg::Home => CanvasOp::Home,
        }),
        Cmd::Status => Request::Status,
        Cmd::Ping => Request::Ping,
        Cmd::Dismiss => Request::Dismiss,
        Cmd::QuitShell => Request::Quit,
        _ => return Ok(None),
    }))
}

fn print(resp: &Response, json: bool) {
    if json {
        println!("{}", serde_json::to_string(resp).unwrap_or_default());
        return;
    }
    match resp {
        Response::Ok => {}
        Response::Pong { version, protocol, pid } => println!("rice-shell {version} (protocol {protocol}, pid {pid})"),
        Response::Theme(t) => println!("{t}"),
        Response::Status(s) => println!("{}", serde_json::to_string_pretty(s).unwrap_or_default()),
        Response::Error(e) => eprintln!("rice-shell: {e}"),
    }
}

/// Send to the shell. `Ok(None)` when the shell is not running.
fn shell(req: &Request) -> anyhow::Result<Option<Response>> {
    match rice_ipc::request(req) {
        Ok(r) => Ok(Some(r)),
        Err(IpcError::NotRunning(_)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Signal programs that re-read their theme files.
fn reload_consumers() {
    use nix::{sys::signal, unistd::Pid};
    // kitty re-reads its config on SIGUSR1.
    if let Ok(dir) = std::fs::read_dir("/proc") {
        for e in dir.flatten() {
            let Ok(pid) = e.file_name().to_string_lossy().parse::<i32>() else { continue };
            let comm = std::fs::read_to_string(e.path().join("comm")).unwrap_or_default();
            if comm.trim() == "kitty" {
                let _ = signal::kill(Pid::from_raw(pid), signal::Signal::SIGUSR1);
            }
        }
    }
    // niri watches its config, but includes may lag: ask it to reload now.
    let _ = rice_niri::blocking::action(rice_niri::niri_ipc::Action::LoadConfigFile { path: None });
}

fn theme_set(name: ThemeName, reload: bool, json: bool) -> anyhow::Result<()> {
    state::set_current_theme(name).context("persisting the theme")?;
    state::apply(name).context("writing theme files")?;
    if reload {
        reload_consumers();
    }
    match shell(&Request::Theme(ThemeRequest::Set(name)))? {
        Some(r) => print(&r.into_result()?, json),
        None => print(&Response::Theme(name), json),
    }
    Ok(())
}

fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    let json = cli.json;
    if let Some(req) = to_request(&cli.cmd)? {
        return match shell(&req)? {
            Some(resp) => {
                let failed = matches!(resp, Response::Error(_));
                print(&resp, json);
                Ok(if failed { ExitCode::from(1) } else { ExitCode::SUCCESS })
            }
            None => {
                eprintln!("rice: rice-shell is not running ({})", rice_ipc::socket_path().display());
                Ok(ExitCode::from(2))
            }
        };
    }
    match cli.cmd {
        Cmd::Theme { cmd: ThemeCmd::Get } => {
            let name = match shell(&Request::Theme(ThemeRequest::Get))? {
                Some(Response::Theme(t)) => t,
                _ => state::current_theme(),
            };
            print(&Response::Theme(name), json);
        }
        Cmd::Theme { cmd: ThemeCmd::Set { name, no_reload } } => theme_set(name, !no_reload, json)?,
        Cmd::Theme { cmd: ThemeCmd::Cycle { no_reload } } => theme_set(state::current_theme().next(), !no_reload, json)?,
        Cmd::Theme { cmd: ThemeCmd::Apply { quiet, no_reload } } => {
            let name = state::current_theme();
            let written = state::apply(name)?;
            if !no_reload {
                reload_consumers();
            }
            if !quiet {
                for p in written {
                    println!("{}", p.display());
                }
            }
        }
        Cmd::App { cmd: AppCmd::Quit } => {
            let n = rice_niri::blocking::close_focused_app_windows()?;
            if json {
                println!("{{\"closed\":{n}}}");
            }
        }
        Cmd::Lock => {
            if shell(&Request::Lock)?.is_none() {
                // No shell: lock directly.
                let err = std::process::Command::new("rice-lock").status();
                if let Err(e) = err {
                    bail!("cannot run rice-lock: {e}");
                }
            }
        }
        Cmd::Sys { cmd: SysCmd::GenerateHardwareConfig { host } } => {
            bail!("`rice sys generate-hardware-config {host}`: not implemented yet (owner: plumbing)")
        }
        Cmd::Sys { cmd: SysCmd::FlclashxSync } => bail!("`rice sys flclashx-sync`: not implemented yet (owner: plumbing)"),
        Cmd::ClaudeRc => bail!("`rice claude-rc`: not implemented yet (owner: plumbing; see modules/base/tmux.nix)"),
        Cmd::Completions { shell } => {
            use clap::CommandFactory;
            clap_complete::generate(shell, &mut Cli::command(), "rice", &mut std::io::stdout());
        }
        _ => unreachable!("handled by to_request"),
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("rice: {e:#}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    fn req(args: &[&str]) -> Request {
        let cli = Cli::try_parse_from(std::iter::once("rice").chain(args.iter().copied())).unwrap();
        to_request(&cli.cmd).unwrap().unwrap()
    }

    #[test]
    fn keybind_commands_map_to_requests() {
        assert_eq!(req(&["osd", "volume", "-5"]), Request::Osd(OsdRequest::Volume(VolumeChange::Step(-5))));
        assert_eq!(req(&["osd", "volume", "+5"]), Request::Osd(OsdRequest::Volume(VolumeChange::Step(5))));
        assert_eq!(req(&["osd", "volume", "mute"]), Request::Osd(OsdRequest::Volume(VolumeChange::Mute)));
        assert_eq!(
            req(&["launcher", "--mode", "calc"]),
            Request::Launcher { op: PanelOp::Toggle, mode: Some(LauncherMode::Calc) }
        );
        assert_eq!(req(&["quick-settings", "--open"]), Request::QuickSettings { op: PanelOp::Open });
        assert_eq!(req(&["scratch", "toggle"]), Request::Scratch(ScratchOp::Toggle));
        assert_eq!(req(&["canvas", "zoom-in"]), Request::Canvas(CanvasOp::ZoomIn));
    }

    #[test]
    fn cli_definition_is_valid() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}
