//! The key that starts an app, for its tooltip ("Files  Super+E", `DockPeek.dc.html`): read from
//! the binds the desktop really has (`keybinds.json`, written by `modules/desktop/niri/binds.nix`:
//! `{keys, action, …}`, `keys` in display form). An app no bind starts has no key.
//!
//! The cheatsheet has a reader of its own (panels do not depend on each other).

use std::path::PathBuf;

use ashd_tokens::dock_pins::same_pin;
use serde::Deserialize;

use crate::DockItem;

/// What the dock needs of a bind.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Bind {
    pub keys: String,
    /// The niri action: `spawn "ashd" "fm"`.
    #[serde(default)]
    pub action: String,
}

/// `$ASHD_KEYBINDS`, else `<etc>/keybinds.json`.
fn path() -> PathBuf {
    match std::env::var_os("ASHD_KEYBINDS").filter(|p| !p.is_empty()) {
        Some(p) => p.into(),
        None => ashd_tokens::state::etc_dir().join("keybinds.json"),
    }
}

/// The binds as they are now; none when there is no such file. Blocking: call it from a
/// background task.
pub fn load() -> Vec<Bind> {
    let Ok(text) = std::fs::read_to_string(path()) else { return Vec::new() };
    // (a broken file is reported by the cheatsheet, which exists to show it)
    serde_json::from_str(&text).unwrap_or_default()
}

/// The command a bind starts (`spawn "a" "b"` → `["a", "b"]`), if that is all it does.
fn spawned(action: &str) -> Option<Vec<&str>> {
    let args = action.trim().strip_prefix("spawn ")?;
    let argv: Vec<&str> = args.split('"').skip(1).step_by(2).collect();
    (!argv.is_empty()).then_some(argv)
}

/// The keys of the first bind that starts `item` and nothing more.
pub fn key_for(binds: &[Bind], item: &DockItem) -> Option<String> {
    let starts = |b: &&Bind| {
        let Some(argv) = spawned(&b.action) else { return false };
        // `ashd fm` is the app `ashd-fm`
        let name = argv.join("-");
        let same_exec = item.app.as_ref().is_some_and(|a| a.exec.iter().map(String::as_str).eq(argv.iter().copied()));
        same_exec || same_pin(&name, &item.key) || same_pin(&name, &item.app_id)
    };
    binds.iter().find(starts).map(|b| b.keys.replace("Mod+", "Super+"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(key: &str, exec: &[&str]) -> DockItem {
        let app = ashd_svc_apps::App { id: key.into(), name: key.into(), exec: exec.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        DockItem { key: key.into(), app: Some(app), app_id: key.into(), pinned: true, windows: vec![], hidden: vec![], focused: false }
    }

    #[test]
    fn an_app_shows_the_key_that_starts_it() {
        let binds: Vec<Bind> = serde_json::from_str(
            r#"[{"keys":"Super+Return","niri":"Mod+Return","title":"Terminal","group":"Apps","action":"spawn \"kitty\""},
                {"keys":"Super+E","title":"File manager","group":"Apps","action":"spawn \"ashd\" \"fm\""},
                {"keys":"Mod+B","title":"Browser","group":"Apps","action":"spawn \"zen-twilight\""},
                {"keys":"Super+T","title":"Monitor","group":"Apps","action":"spawn \"kitty\" \"-e\" \"btop\""},
                {"keys":"Super+Q","title":"Close","group":"Windows","action":"close-window"}]"#,
        )
        .unwrap();
        let key = |i: &DockItem| key_for(&binds, i);
        assert_eq!(key(&item("kitty", &["kitty"])).as_deref(), Some("Super+Return"));
        assert_eq!(key(&item("ashd-fm", &["ashd-fm"])).as_deref(), Some("Super+E"));
        assert_eq!(key(&item("org.x.Files", &["ashd", "fm"])).as_deref(), Some("Super+E"));
        assert_eq!(key(&item("zen-twilight", &["zen"])).as_deref(), Some("Super+B"));
        // a bind that starts something in the terminal is not the terminal's, nor btop's by name
        assert_eq!(key(&item("btop", &["btop"])), None);
        assert_eq!(key(&item("obsidian", &["obsidian"])), None);
    }
}
