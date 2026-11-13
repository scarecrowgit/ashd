//! `rice theme …`: persist, write the generated files, reload consumers.

use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use anyhow::Context as _;
use nix::{
    sys::signal::{Signal, kill},
    unistd::{Pid, Uid},
};
use rice_ipc::{IpcError, Request, Response, ThemeRequest};
use rice_tokens::{ThemeName, state};

/// `comm` names kitty runs under (`.kitty-wrapped` is the nixpkgs wrapper's real binary).
const KITTY_COMMS: [&str; 2] = ["kitty", ".kitty-wrapped"];

/// What a reload did.
#[derive(Debug, Default, PartialEq)]
pub struct ReloadReport {
    /// kitty processes that got SIGUSR1.
    pub kitty: usize,
    /// `Some(err)` if niri could not be asked to reload its config.
    pub niri_error: Option<String>,
    /// niri was asked (false when `$NIRI_SOCKET` is not set).
    pub niri_reloaded: bool,
}

/// PIDs of running kitty processes under `proc_root` (normally `/proc`) owned by `uid`,
/// excluding `skip_pid`.
pub fn kitty_pids(proc_root: &Path, uid: u32, skip_pid: i32) -> Vec<i32> {
    let Ok(dir) = fs::read_dir(proc_root) else { return Vec::new() };
    let mut pids: Vec<i32> = dir
        .flatten()
        .filter_map(|e| {
            let pid: i32 = e.file_name().to_str()?.parse().ok()?;
            if pid <= 1 || pid == skip_pid {
                return None;
            }
            let path = e.path();
            if fs::metadata(&path).ok()?.uid() != uid {
                return None;
            }
            let comm = fs::read_to_string(path.join("comm")).ok()?;
            KITTY_COMMS.contains(&comm.trim()).then_some(pid)
        })
        .collect();
    pids.sort_unstable();
    pids
}

/// Ask programs that watch the generated files to re-read them: kitty (SIGUSR1 to the
/// user's kitty processes) and niri (`LoadConfigFile`, its `include` may lag).
pub fn reload_consumers() -> ReloadReport {
    let mut report = ReloadReport::default();
    for pid in kitty_pids(Path::new("/proc"), Uid::current().as_raw(), std::process::id() as i32) {
        if kill(Pid::from_raw(pid), Signal::SIGUSR1).is_ok() {
            report.kitty += 1;
        }
    }
    if std::env::var_os(rice_niri::SOCKET_ENV).is_some_and(|s| !s.is_empty()) {
        match rice_niri::blocking::action(rice_niri::niri_ipc::Action::LoadConfigFile { path: None }) {
            Ok(()) => report.niri_reloaded = true,
            Err(e) => report.niri_error = Some(e.to_string()),
        }
    }
    report
}

/// `rice theme set`: persist → write files → reload → tell the shell. Returns the theme the
/// user should see plus the shell's complaint, if any (the files are written regardless).
pub struct SetOutcome {
    pub theme: ThemeName,
    pub reload: Option<ReloadReport>,
    pub shell_error: Option<String>,
}

pub fn set(name: ThemeName, reload: bool) -> anyhow::Result<SetOutcome> {
    state::set_current_theme(name).context("persisting the theme")?;
    state::apply(name).context("writing the theme files")?;
    let reload = reload.then(reload_consumers);
    // A shell that is not running is fine: it reads the persisted theme when it starts.
    let shell_error = match rice_ipc::request(&Request::Theme(ThemeRequest::Set(name))) {
        Ok(Response::Error(e)) => Some(e),
        Ok(_) | Err(IpcError::NotRunning(_)) => None,
        Err(e) => Some(crate::ui::friendly_ipc_error(&e)),
    };
    Ok(SetOutcome { theme: name, reload, shell_error })
}

/// The theme `rice theme get` / `cycle` start from: the shell's if it answers, else the
/// persisted one.
pub fn current() -> ThemeName {
    match rice_ipc::request(&Request::Theme(ThemeRequest::Get)) {
        Ok(Response::Theme(t)) => t,
        _ => state::current_theme(),
    }
}

/// `rice theme apply`: rewrite the files of the persisted theme.
pub fn apply(reload: bool) -> anyhow::Result<(ThemeName, Vec<PathBuf>, Option<ReloadReport>)> {
    let name = state::current_theme();
    let written = state::apply(name).context("writing the theme files")?;
    Ok((name, written, reload.then(reload_consumers)))
}

/// Human-readable warnings for a reload that did not fully work.
pub fn reload_warnings(report: &ReloadReport) -> Vec<String> {
    report.niri_error.iter().map(|e| format!("niri did not reload its config: {e}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_proc(dir: &Path, entries: &[(&str, Option<&str>)]) {
        for (name, comm) in entries {
            let p = dir.join(name);
            fs::create_dir_all(&p).unwrap();
            if let Some(comm) = comm {
                fs::write(p.join("comm"), format!("{comm}\n")).unwrap();
            }
        }
    }

    #[test]
    fn finds_only_kitty_processes() {
        let dir = tempfile::tempdir().unwrap();
        fake_proc(
            dir.path(),
            &[
                ("100", Some("kitty")),
                ("101", Some(".kitty-wrapped")),
                ("102", Some("zsh")),
                ("103", Some("kitten")),
                ("104", Some("kitty-extra")),
                ("105", None),          // vanished between readdir and read
                ("self", Some("kitty")), // not a pid
                ("1", Some("kitty")),   // never signal init
                ("300", Some("kitty")), // ourselves
            ],
        );
        fs::write(dir.path().join("stat"), "x").unwrap();
        let me = Uid::current().as_raw();
        assert_eq!(kitty_pids(dir.path(), me, 300), vec![100, 101]);
        // Different owner: nothing.
        assert!(kitty_pids(dir.path(), me.wrapping_add(1), 300).is_empty());
        assert!(kitty_pids(&dir.path().join("missing"), me, 0).is_empty());
    }

    #[test]
    fn warnings() {
        assert!(reload_warnings(&ReloadReport::default()).is_empty());
        let w = reload_warnings(&ReloadReport { niri_error: Some("boom".into()), ..Default::default() });
        assert_eq!(w, vec!["niri did not reload its config: boom"]);
    }
}
