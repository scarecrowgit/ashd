//! The persisted current theme and the `rice theme apply` file writer.
//!
//! Layout (contract with the NixOS config, see ARCHITECTURE.md "Theme files"):
//!
//! ```text
//! $XDG_STATE_HOME/rice/theme                    current theme name, e.g. `ash\n`
//! $XDG_STATE_HOME/rice/generated/kitty.conf     render::Target::Kitty
//! $XDG_STATE_HOME/rice/generated/starship-palette.toml
//! $XDG_STATE_HOME/rice/generated/nvim.lua
//! $XDG_STATE_HOME/rice/generated/gtk.css
//! $XDG_STATE_HOME/rice/generated/niri.kdl
//! ```
//! (`$XDG_STATE_HOME` defaults to `~/.local/state`; `$RICE_STATE_DIR` overrides the whole
//! `…/rice` directory, used by tests and the nested test session.)

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{ThemeName, TokenSet, render::Target};

/// `$RICE_STATE_DIR` or `$XDG_STATE_HOME/rice` or `~/.local/state/rice`.
pub fn state_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("RICE_STATE_DIR") {
        return PathBuf::from(dir);
    }
    dirs::state_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join(".local/state")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("rice")
}

pub fn theme_file() -> PathBuf {
    state_dir().join("theme")
}

pub fn generated_dir() -> PathBuf {
    state_dir().join("generated")
}

pub fn generated_path(target: Target) -> PathBuf {
    generated_dir().join(target.file_name())
}

/// The persisted theme, or the tokens.json default if none is stored or it is invalid.
pub fn current_theme() -> ThemeName {
    read_theme(&theme_file()).unwrap_or(TokenSet::builtin().default)
}

fn read_theme(path: &Path) -> Option<ThemeName> {
    fs::read_to_string(path).ok().and_then(|s| ThemeName::from_label(&s))
}

/// Persist `name` as the current theme (atomic write).
pub fn set_current_theme(name: ThemeName) -> io::Result<()> {
    write_atomic(&theme_file(), format!("{name}\n").as_bytes())
}

/// Render every [`Target`] for `name` into [`generated_dir`]. Returns the written paths.
/// Does not reload anything: the CLI signals kitty / niri / GTK afterwards.
pub fn apply(name: ThemeName) -> io::Result<Vec<PathBuf>> {
    apply_to(name, &generated_dir())
}

pub fn apply_to(name: ThemeName, dir: &Path) -> io::Result<Vec<PathBuf>> {
    let tokens = TokenSet::builtin().get(name);
    Target::ALL
        .into_iter()
        .map(|target| {
            let path = dir.join(target.file_name());
            write_atomic(&path, target.render(tokens).as_bytes())?;
            Ok(path)
        })
        .collect()
}

/// Write via a temp file + rename so readers (niri's config watcher) never see a
/// half-written file.
pub fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!(
        "{}.tmp{}",
        path.extension().and_then(|e| e.to_str()).unwrap_or(""),
        std::process::id()
    ));
    fs::write(&tmp, contents)?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_writes_all_targets() {
        let dir = tempfile::tempdir().unwrap();
        let written = apply_to(ThemeName::Moss, dir.path()).unwrap();
        assert_eq!(written.len(), Target::ALL.len());
        let niri = fs::read_to_string(dir.path().join("niri.kdl")).unwrap();
        assert!(niri.contains("#A6D1A4"));
        assert!(read_theme(&dir.path().join("missing")).is_none());
    }
}
