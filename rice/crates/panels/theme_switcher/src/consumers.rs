//! The "apply to" side of the theme switcher: which consumers follow a theme change, which
//! generated files that means, the persisted checkbox state and the reload plan. No GPUI.
//!
//! | consumer | generated files (`rice_tokens::render::Target`) | reload |
//! |---|---|---|
//! | Shell (always) | `niri.kdl` (+ the `theme` file the shell reads at startup) | niri `LoadConfigFile` |
//! | kitty | `kitty.conf`, `starship-palette.toml`, `starship.toml` (the prompt in the terminal) | `SIGUSR1` to kitty |
//! | nvim | `nvim.lua` | none (picked up on the next `:colorscheme` / start) |
//! | fm | none today: fm has no generated file | none |
//! | GTK apps | `gtk.css` | none (GTK re-reads on restart) |
//!
//! Files of unchecked consumers keep their previous content.

use std::{
    io,
    path::{Path, PathBuf},
};

use rice_tokens::{ThemeName, render::Target, state};
use serde::{Deserialize, Serialize};

/// A row of the "apply to" strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consumer {
    Shell,
    Kitty,
    Nvim,
    Fm,
    Gtk,
}

impl Consumer {
    pub const ALL: [Consumer; 5] = [Self::Shell, Self::Kitty, Self::Nvim, Self::Fm, Self::Gtk];

    pub fn label(self) -> &'static str {
        match self {
            Self::Shell => "Shell",
            Self::Kitty => "kitty",
            Self::Nvim => "nvim",
            Self::Fm => "fm",
            Self::Gtk => "GTK apps",
        }
    }

    /// The shell cannot be switched off: it is what the switcher is part of.
    pub fn always_on(self) -> bool {
        self == Self::Shell
    }

    /// Generated files this consumer reads.
    pub fn targets(self) -> &'static [Target] {
        match self {
            Self::Shell => &[Target::Niri],
            Self::Kitty => &[Target::Kitty, Target::Starship, Target::StarshipConfig],
            Self::Nvim => &[Target::Nvim],
            Self::Fm => &[],
            Self::Gtk => &[Target::Gtk],
        }
    }
}

/// The persisted checkboxes (`<state dir>/apply-to.json`). Everything defaults to on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApplyTo {
    pub kitty: bool,
    pub nvim: bool,
    pub fm: bool,
    pub gtk: bool,
}

impl Default for ApplyTo {
    fn default() -> Self {
        Self { kitty: true, nvim: true, fm: true, gtk: true }
    }
}

impl ApplyTo {
    pub fn get(&self, c: Consumer) -> bool {
        match c {
            Consumer::Shell => true,
            Consumer::Kitty => self.kitty,
            Consumer::Nvim => self.nvim,
            Consumer::Fm => self.fm,
            Consumer::Gtk => self.gtk,
        }
    }

    /// Setting the shell is a no-op.
    pub fn set(&mut self, c: Consumer, on: bool) {
        match c {
            Consumer::Shell => {}
            Consumer::Kitty => self.kitty = on,
            Consumer::Nvim => self.nvim = on,
            Consumer::Fm => self.fm = on,
            Consumer::Gtk => self.gtk = on,
        }
    }

    /// The generated files to rewrite, in [`Consumer::ALL`] order.
    pub fn targets(&self) -> Vec<Target> {
        Consumer::ALL.into_iter().filter(|c| self.get(*c)).flat_map(|c| c.targets().iter().copied()).collect()
    }

    /// Stored selection, or the defaults when the file is missing or unreadable.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let json = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        state::write_atomic(path, format!("{json}\n").as_bytes())
    }
}

/// `<state dir>/apply-to.json`.
pub fn apply_to_path() -> PathBuf {
    state::state_dir().join("apply-to.json")
}

/// Persist `name` as the current theme (always) and rewrite the files of the checked
/// consumers. Blocking: background only.
pub fn write_files(name: ThemeName, sel: &ApplyTo) -> io::Result<Vec<PathBuf>> {
    state::apply_selected(name, &sel.targets())
}

/// [`write_files`] with explicit directories (tests): `<state_dir>/theme` and
/// `<state_dir>/generated/*`.
pub fn write_files_in(name: ThemeName, state_dir: &Path, etc: &Path, sel: &ApplyTo) -> io::Result<Vec<PathBuf>> {
    state::write_atomic(&state_dir.join("theme"), format!("{name}\n").as_bytes())?;
    state::apply_selected_to_in(name, &state_dir.join("generated"), etc, &sel.targets())
}

// ── reload ────────────────────────────────────────────────────────────────────

/// Consumers are signalled unless a test / nested session switched it off: `RICE_NO_RELOAD`
/// (set and not `0`) or `RICE_FAKE_POWER` (the nested session sets both).
pub fn reload_enabled() -> bool {
    let on = |var: &str| std::env::var_os(var).is_some_and(|v| !v.is_empty() && v != "0");
    !on("RICE_NO_RELOAD") && !on("RICE_FAKE_POWER")
}

/// What to poke after the files are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReloadPlan {
    /// niri re-reads its config (`include`s the generated `niri.kdl`).
    pub niri: bool,
    /// kitty gets `SIGUSR1`.
    pub kitty: bool,
}

pub fn reload_plan(enabled: bool, sel: &ApplyTo) -> ReloadPlan {
    ReloadPlan { niri: enabled, kitty: enabled && sel.kitty }
}

/// `pkill` argv that signals the user's kitty processes (the nixpkgs wrapper's real binary
/// is `.kitty-wrapped`). Spawned through niri, like every app.
pub const KITTY_SIGNAL: [&str; 4] = ["pkill", "-USR1", "-x", "kitty|\\.kitty-wrapped"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_apply_everywhere() {
        let all = ApplyTo::default().targets();
        for target in Target::ALL {
            assert!(all.contains(&target), "{target:?} is written when everything is checked");
        }
        assert!(Consumer::Shell.always_on() && !Consumer::Kitty.always_on());
    }

    #[test]
    fn shell_is_always_on_and_unchecked_consumers_drop_their_files() {
        let mut sel = ApplyTo::default();
        sel.set(Consumer::Shell, false);
        assert!(sel.get(Consumer::Shell), "the shell cannot be unchecked");
        sel.set(Consumer::Kitty, false);
        sel.set(Consumer::Gtk, false);
        assert_eq!(sel.targets(), vec![Target::Niri, Target::Nvim]);
        sel.set(Consumer::Nvim, false);
        sel.set(Consumer::Fm, false);
        assert_eq!(sel.targets(), vec![Target::Niri], "only the shell's file is left");
    }

    #[test]
    fn selection_roundtrips_and_tolerates_junk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rice").join("apply-to.json");
        assert_eq!(ApplyTo::load(&path), ApplyTo::default(), "missing file");
        let sel = ApplyTo { kitty: false, nvim: true, fm: false, gtk: true };
        sel.save(&path).unwrap();
        assert_eq!(ApplyTo::load(&path), sel);
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(ApplyTo::load(&path), ApplyTo::default(), "garbage");
        std::fs::write(&path, r#"{"gtk": false}"#).unwrap();
        assert_eq!(ApplyTo::load(&path), ApplyTo { gtk: false, ..Default::default() }, "partial file keeps defaults");
    }

    #[test]
    fn unchecked_consumers_keep_their_previous_files() {
        let (state_dir, etc) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let gen_dir = state_dir.path().join("generated");
        // Ash everywhere first.
        write_files_in(ThemeName::Ash, state_dir.path(), etc.path(), &ApplyTo::default()).unwrap();
        let read = |t: Target| std::fs::read_to_string(gen_dir.join(t.file_name())).unwrap();
        let (kitty_ash, nvim_ash, gtk_ash) = (read(Target::Kitty), read(Target::Nvim), read(Target::Gtk));
        // Moss with kitty and nvim unchecked.
        let sel = ApplyTo { kitty: false, nvim: false, fm: true, gtk: true };
        let written = write_files_in(ThemeName::Moss, state_dir.path(), etc.path(), &sel).unwrap();
        assert_eq!(written, vec![gen_dir.join("niri.kdl"), gen_dir.join("gtk.css")]);
        assert_eq!(std::fs::read_to_string(state_dir.path().join("theme")).unwrap(), "moss\n", "shell: persisted");
        assert!(read(Target::Niri).contains("#A6D1A4"));
        assert_ne!(read(Target::Gtk), gtk_ash, "gtk followed");
        assert_eq!(read(Target::Kitty), kitty_ash, "kitty kept Ash");
        assert_eq!(read(Target::Nvim), nvim_ash, "nvim kept Ash");
        // and back to Ash for everything
        write_files_in(ThemeName::Ash, state_dir.path(), etc.path(), &ApplyTo::default()).unwrap();
        assert_eq!(read(Target::Kitty), kitty_ash);
        assert_eq!(std::fs::read_to_string(state_dir.path().join("theme")).unwrap(), "ash\n");
    }

    #[test]
    fn reload_plan_follows_the_switches() {
        let sel = ApplyTo::default();
        assert_eq!(reload_plan(true, &sel), ReloadPlan { niri: true, kitty: true });
        assert_eq!(reload_plan(true, &ApplyTo { kitty: false, ..sel }), ReloadPlan { niri: true, kitty: false });
        assert_eq!(reload_plan(false, &sel), ReloadPlan { niri: false, kitty: false }, "RICE_NO_RELOAD wins");
    }

    /// Env vars are process-global: this is the only test that touches them.
    #[test]
    fn reload_is_off_under_no_reload_and_fake_power() {
        // SAFETY: single-threaded access to these variables within this one test.
        unsafe {
            std::env::remove_var("RICE_NO_RELOAD");
            std::env::remove_var("RICE_FAKE_POWER");
            assert!(reload_enabled());
            std::env::set_var("RICE_NO_RELOAD", "1");
            assert!(!reload_enabled());
            std::env::set_var("RICE_NO_RELOAD", "0");
            assert!(reload_enabled(), "0 means reload");
            std::env::remove_var("RICE_NO_RELOAD");
            std::env::set_var("RICE_FAKE_POWER", "1");
            assert!(!reload_enabled());
            std::env::remove_var("RICE_FAKE_POWER");
        }
    }
}
