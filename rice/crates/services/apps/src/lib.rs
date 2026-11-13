//! Applications: desktop entries (XDG data dirs), icon lookup, fuzzy search and launch
//! history. No GPUI.
//!
//! Contract (ARCHITECTURE.md "Services"): `start() -> (Handle, Receiver<AppsState>)`.
//! Search is a pure function ([`search`]) the launcher calls synchronously (nucleo is
//! fast enough for a few hundred entries per keystroke); launching is the shell's job:
//! `ctx.shell.spawn(app.launch_argv(None), cx)` (niri `Action::Spawn`), followed by
//! `handle.record_launch(&app.id)`. Owner: launcher.

use std::{path::PathBuf, sync::Arc};

use async_channel::{Receiver, Sender};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    /// Desktop file id (`org.gnome.Nautilus`, `kitty`).
    pub id: String,
    pub name: String,
    pub generic_name: Option<String>,
    pub comment: Option<String>,
    /// `Exec` split into argv, field codes (%u %F …) removed.
    pub exec: Vec<String>,
    /// `Icon=` value (name or absolute path).
    pub icon_name: Option<String>,
    /// Resolved icon file (svg/png) for the current icon theme, if found.
    pub icon_path: Option<PathBuf>,
    pub terminal: bool,
    pub keywords: Vec<String>,
    pub categories: Vec<String>,
    /// Matches niri's `app_id` of the running windows (dock running indicators).
    pub startup_wm_class: Option<String>,
    pub desktop_file: PathBuf,
    /// Launches recorded through [`Handle::record_launch`] (frecency ranking).
    pub launch_count: u32,
}

impl App {
    /// argv to spawn. `terminal`: the terminal command used for `Terminal=true` apps
    /// (e.g. `["kitty", "-e"]`); `None` runs `exec` directly.
    pub fn launch_argv(&self, terminal: Option<&[String]>) -> Vec<String> {
        match (self.terminal, terminal) {
            (true, Some(term)) => term.iter().cloned().chain(self.exec.iter().cloned()).collect(),
            _ => self.exec.clone(),
        }
    }

    /// The niri `app_id` this app's windows are expected to have.
    pub fn window_app_id(&self) -> &str {
        self.startup_wm_class.as_deref().unwrap_or(&self.id)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppsState {
    /// Desktop entries have been scanned at least once.
    pub loaded: bool,
    /// Visible apps (NoDisplay/Hidden filtered out), sorted by name.
    pub apps: Arc<Vec<App>>,
}

/// One search hit.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    /// Index into `AppsState::apps`.
    pub index: usize,
    pub score: u32,
    /// Matched char indices in `App::name` (for highlighting).
    pub name_indices: Vec<u32>,
}

/// Fuzzy-search `apps` (name, then generic name / keywords), best first, at most
/// `limit` hits. Empty query: most-launched first, then by name.
pub fn search(apps: &[App], query: &str, limit: usize) -> Vec<Match> {
    // M0 stub (owner: launcher): implement with nucleo-matcher. Until then a
    // case-insensitive substring match keeps the launcher usable.
    let q = query.trim().to_lowercase();
    let mut hits: Vec<Match> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| q.is_empty() || a.name.to_lowercase().contains(&q))
        .map(|(index, a)| Match { index, score: a.launch_count, name_indices: Vec::new() })
        .collect();
    hits.sort_by(|a, b| b.score.cmp(&a.score).then(a.index.cmp(&b.index)));
    hits.truncate(limit);
    hits
}

pub enum Command {
    /// Rescan desktop entries (also done on XDG data dir changes).
    Reload,
    /// Count a launch of the app with this desktop id.
    RecordLaunch(String),
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Command>,
}

impl Handle {
    pub fn reload(&self) {
        let _ = self.tx.try_send(Command::Reload);
    }
    pub fn record_launch(&self, id: &str) {
        let _ = self.tx.try_send(Command::RecordLaunch(id.to_string()));
    }
    pub fn disconnected() -> Self {
        Self { tx: async_channel::bounded(1).0 }
    }
}

/// Spawn the `rice-svc-apps` thread.
pub fn start() -> (Handle, Receiver<AppsState>) {
    let (tx, rx) = async_channel::unbounded();
    let (state_tx, state_rx) = async_channel::bounded(1);
    std::thread::Builder::new()
        .name("rice-svc-apps".into())
        .spawn(move || smol::block_on(run(rx, state_tx)))
        .expect("spawn rice-svc-apps");
    (Handle { tx }, state_rx)
}

async fn run(_commands: Receiver<Command>, state: Sender<AppsState>) {
    // M0 stub (owner: launcher): scan with freedesktop-desktop-entry, resolve icons with
    // freedesktop-icons, keep launch counts in redb at $XDG_STATE_HOME/rice/apps.redb.
    let _ = state.force_send(AppsState { loaded: true, apps: Arc::new(Vec::new()) });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_apps_get_the_terminal_prefix() {
        let app = App { exec: vec!["htop".into()], terminal: true, ..Default::default() };
        let term = vec!["kitty".to_string(), "-e".to_string()];
        assert_eq!(app.launch_argv(Some(&term)), vec!["kitty", "-e", "htop"]);
        assert_eq!(app.launch_argv(None), vec!["htop"]);
    }
}
