//! `ashd dock list | pin <app> | unpin <app> | reset`: the dock's pinned apps. Runs locally
//! on `<state>/dock.json` ([`ashd_tokens::dock_pins`]); the running shell watches that file
//! and updates its dock at once, so nothing is sent to it (and it need not be running).

use std::{io::Write, path::Path};

use anyhow::Context as _;
use ashd_tokens::dock_pins::{self, Edit};

use crate::{
    cli::DockCmd,
    ui::{EXIT_ERROR, EXIT_OK},
};

pub fn run(cmd: DockCmd, json: bool) -> anyhow::Result<u8> {
    let default = dock_pins::config_pins(&dock_pins::config_paths());
    run_in(cmd, json, &dock_pins::path(), &default, &mut std::io::stdout().lock())
}

/// [`run`] on explicit files; `default` is the Nix list.
fn run_in(cmd: DockCmd, json: bool, state: &Path, default: &[String], out: &mut impl Write) -> anyhow::Result<u8> {
    match cmd {
        DockCmd::List => {
            let (user, err) = dock_pins::read_lenient(state);
            if let Some(e) = err {
                eprintln!("ashd: warning: {e}; showing the default list");
            }
            let pins = dock_pins::effective(user.as_deref(), default);
            if json {
                let source = if user.is_some() { "user" } else { "default" };
                writeln!(out, "{}", serde_json::json!({ "pins": pins, "source": source }))?;
            } else {
                for pin in pins {
                    writeln!(out, "{pin}")?;
                }
            }
            Ok(EXIT_OK)
        }
        DockCmd::Pin { app } => change(true, &app, json, state, default, out),
        DockCmd::Unpin { app } => change(false, &app, json, state, default, out),
        DockCmd::Reset => {
            let removed = dock_pins::reset(state).with_context(|| format!("removing {}", state.display()))?;
            if json {
                writeln!(out, "{}", serde_json::json!({ "reset": removed }))?;
            } else if removed {
                writeln!(out, "dock: back to the default list")?;
            } else {
                writeln!(out, "dock: already the default list")?;
            }
            Ok(EXIT_OK)
        }
    }
}

fn change(pin: bool, app: &str, json: bool, state: &Path, default: &[String], out: &mut impl Write) -> anyhow::Result<u8> {
    let id = dock_pins::clean_id(app);
    if id.is_empty() {
        eprintln!("ashd: `{app}` is not an app id (a desktop id such as `kitty` or `kitty.desktop`)");
        return Ok(EXIT_ERROR);
    }
    let edit = if pin { dock_pins::pin(state, default, &id) } else { dock_pins::unpin(state, default, &id) }
        .with_context(|| format!("writing {}", state.display()))?;
    let changed = edit == Edit::Changed;
    if json {
        writeln!(out, "{}", serde_json::json!({ "app": id, "pinned": pin, "changed": changed }))?;
    } else {
        let line = match (pin, changed) {
            (true, true) => format!("pinned {id}"),
            (true, false) => format!("{id} is already pinned"),
            (false, true) => format!("unpinned {id}"),
            (false, false) => format!("{id} is not pinned"),
        };
        writeln!(out, "{line}")?;
    }
    Ok(EXIT_OK)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn go(cmd: DockCmd, json: bool, state: &Path, default: &[String]) -> (u8, String) {
        let mut out = Vec::new();
        let code = run_in(cmd, json, state, default, &mut out).unwrap();
        (code, String::from_utf8(out).unwrap())
    }

    fn pin(app: &str) -> DockCmd {
        DockCmd::Pin { app: app.into() }
    }

    fn unpin(app: &str) -> DockCmd {
        DockCmd::Unpin { app: app.into() }
    }

    #[test]
    fn list_pin_unpin_reset() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("dock.json");
        let nix = v(&["kitty.desktop", "firefox"]);

        // the stored form is printed: the Nix list is shown as written
        assert_eq!(go(DockCmd::List, false, &state, &nix), (0, "kitty.desktop\nfirefox\n".into()));
        assert_eq!(go(pin("zen.desktop"), false, &state, &nix), (0, "pinned zen.desktop\n".into()));
        assert_eq!(go(DockCmd::List, false, &state, &nix), (0, "kitty.desktop\nfirefox\nzen.desktop\n".into()));
        // `X` and `X.desktop` are the same pin
        assert_eq!(go(pin("zen"), false, &state, &nix), (0, "zen is already pinned\n".into()));
        assert_eq!(go(pin("kitty"), false, &state, &nix), (0, "kitty is already pinned\n".into()));
        assert_eq!(go(unpin("kitty"), false, &state, &nix), (0, "unpinned kitty\n".into()));
        assert_eq!(go(unpin("kitty.desktop"), false, &state, &nix), (0, "kitty.desktop is not pinned\n".into()));
        assert_eq!(go(DockCmd::List, false, &state, &nix).1, "firefox\nzen.desktop\n");
        // the Nix list changing later does not matter once the user has a list
        assert_eq!(go(DockCmd::List, false, &state, &v(&["other"])).1, "firefox\nzen.desktop\n");

        assert_eq!(go(DockCmd::Reset, false, &state, &nix), (0, "dock: back to the default list\n".into()));
        assert_eq!(go(DockCmd::Reset, false, &state, &nix), (0, "dock: already the default list\n".into()));
        assert_eq!(go(DockCmd::List, false, &state, &nix).1, "kitty.desktop\nfirefox\n");
    }

    #[test]
    fn an_id_that_ends_in_dot_desktop_is_kept_whole() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("dock.json");
        let nix = v(&["kitty"]);
        assert_eq!(go(pin("com.ayugram.desktop"), false, &state, &nix), (0, "pinned com.ayugram.desktop\n".into()));
        assert_eq!(go(DockCmd::List, false, &state, &nix).1, "kitty\ncom.ayugram.desktop\n");
        assert_eq!(go(pin("com.ayugram.desktop.desktop"), false, &state, &nix).1, "com.ayugram.desktop.desktop is already pinned\n");
        // both spellings remove it
        assert_eq!(go(unpin("com.ayugram.desktop"), false, &state, &nix).1, "unpinned com.ayugram.desktop\n");
        assert_eq!(go(pin("com.ayugram.desktop"), false, &state, &nix).0, 0);
        assert_eq!(go(unpin("com.ayugram.desktop.desktop"), false, &state, &nix).1, "unpinned com.ayugram.desktop.desktop\n");
        assert_eq!(go(DockCmd::List, false, &state, &nix).1, "kitty\n");
    }

    #[test]
    fn json_output_says_where_the_list_comes_from() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("dock.json");
        let nix = v(&["kitty"]);
        let list = |json: &str| serde_json::from_str::<serde_json::Value>(json).unwrap();
        assert_eq!(list(&go(DockCmd::List, true, &state, &nix).1), serde_json::json!({"pins": ["kitty"], "source": "default"}));
        assert_eq!(
            list(&go(pin("zen"), true, &state, &nix).1),
            serde_json::json!({"app": "zen", "pinned": true, "changed": true})
        );
        assert_eq!(
            list(&go(DockCmd::List, true, &state, &nix).1),
            serde_json::json!({"pins": ["kitty", "zen"], "source": "user"})
        );
        assert_eq!(list(&go(DockCmd::Reset, true, &state, &nix).1), serde_json::json!({"reset": true}));
    }

    #[test]
    fn an_empty_id_is_an_error_and_a_corrupt_file_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("dock.json");
        assert_eq!(go(pin(".desktop"), false, &state, &[]).0, 1);
        assert_eq!(go(unpin("  "), false, &state, &[]).0, 1);
        assert!(!state.exists());
        std::fs::write(&state, "{ nope").unwrap();
        assert_eq!(go(DockCmd::List, false, &state, &v(&["kitty"])), (0, "kitty\n".into()));
        assert_eq!(go(pin("zen"), false, &state, &v(&["kitty"])).0, 0);
        assert_eq!(go(DockCmd::List, false, &state, &v(&["kitty"])).1, "kitty\nzen\n");
    }
}
