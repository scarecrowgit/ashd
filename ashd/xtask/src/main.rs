//! `cargo xtask <task>` — the project's test harness (owner: verification). All Rust, no
//! shell scripts. See `xtask/README.md`.
//!
//! - `nested start|stop|env|run|list|gc`: the headless sway → niri session
//! - `shot`: screenshot of a nested session
//! - `shot-check`: ashd-shell frame geometry and token colours, by pixel probes
//! - `smoke`: every IPC request, shell liveness, a screenshot per step
//! - `motion`: slow-motion bursts: frames exist between the end states, reversal settles, idle draws nothing
//! - `fullscreen`: fullscreen workspaces and edge reveal against the ashd niri fork
//! - `mru`: the recent-windows switcher (Super+Tab) against the ashd niri fork, keys through a virtual keyboard
//! - `keys`: press / release keys in a nested session
//! - `keyboard`: Escape works in every popup after each of its controls was pressed, real keys
//! - `dock-menu`: pin / unpin dock apps by right click and by `ashd dock`, real pointer events
//! - `dock-preview`: the dock's window groups (indicator, hover preview, cards, list), real pointer and keys
//! - `scratch-dnd`: drag and drop into and out of the scratchpad panel (ashd niri fork, dragon-drop)
//! - `design-switch`: the theme switches a running shell between the two designs and leaves nothing of the old one
//! - `ci`: check, clippy, test, shot-check, smoke, fullscreen

mod check;
mod ci;
mod design_switch;
mod dock;
mod dockmenu;
mod dockpreview;
mod fullscreen;
mod harness;
mod keyboard;
mod keys;
mod motion;
mod mru;
mod nested;
mod pointer;
mod probes;
mod scratchdnd;
mod shot;
mod smoke;
mod util;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "xtask", about = "ashd verification harness")]
struct Args {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Headless nested niri session (sway headless → niri winit).
    Nested {
        #[command(subcommand)]
        cmd: nested::Cmd,
    },
    /// Screenshot of a nested session's output.
    Shot(shot::ShotArgs),
    /// Start ashd-shell in a nested session and check frame geometry / token colours.
    ShotCheck(check::CheckArgs),
    /// Drive every IPC request against ashd-shell in a nested session.
    Smoke(smoke::SmokeArgs),
    /// Slow-motion burst screenshots of every surface's open / close, reversal and idle frames.
    Motion(motion::MotionArgs),
    /// Fullscreen window: the rail's app entry, edge reveal of the rail and bar, overlays over it (ashd niri fork).
    Fullscreen(fullscreen::FullscreenArgs),
    /// The recent-windows switcher (Super+Tab) across fullscreen, normal, canvas and hidden workspaces (ashd niri fork).
    Mru(mru::MruArgs),
    /// Press / release keys in a nested session through a virtual keyboard.
    Keys(keys::KeysArgs),
    /// Pin and unpin dock apps: the right-click menu (real pointer events) and `ashd dock`.
    DockMenu(dockmenu::DockMenuArgs),
    /// Escape works in every popup after each of its controls was pressed.
    Keyboard(keyboard::KeyboardArgs),
    /// The dock's window groups: indicator, hover preview (cards, list), cycling, real pointer and keys.
    DockPreview(dockpreview::DockPreviewArgs),
    /// Drag and drop into and out of the scratchpad (real pointer, dragon-drop, ashd niri fork).
    ScratchDnd(scratchdnd::ScratchDndArgs),
    /// Switch a running shell between the two designs: frame, open panels, idle, against fresh shells.
    DesignSwitch(design_switch::DesignSwitchArgs),
    /// check + clippy + test + shot-check + smoke + fullscreen.
    Ci(ci::CiArgs),
}

fn main() -> ExitCode {
    let result = match Args::parse().task {
        Task::Nested { cmd } => nested::dispatch(cmd),
        Task::Shot(a) => shot::dispatch(a),
        Task::ShotCheck(a) => check::dispatch(a),
        Task::Smoke(a) => smoke::dispatch(a),
        Task::Motion(a) => motion::dispatch(a),
        Task::Fullscreen(a) => fullscreen::dispatch(a),
        Task::Mru(a) => mru::dispatch(a),
        Task::Keys(a) => keys::dispatch(a),
        Task::DockMenu(a) => dockmenu::dispatch(a),
        Task::Keyboard(a) => keyboard::dispatch(a),
        Task::DockPreview(a) => dockpreview::dispatch(a),
        Task::ScratchDnd(a) => scratchdnd::dispatch(a),
        Task::DesignSwitch(a) => design_switch::dispatch(a),
        Task::Ci(a) => ci::dispatch(a),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("xtask: {e:#}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn cli_definition_is_valid() {
        use clap::CommandFactory;
        super::Args::command().debug_assert();
    }
}
