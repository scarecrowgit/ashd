//! Neovim, headless and isolated: `:colorscheme ashd-<theme>` for all five themes against the
//! board (docs/design/pages/det-14), the 16 terminal colours, the lualine theme, the group
//! counts, and the live switch of a running instance. The checks are
//! `modules/apps/neovim/tests/check_themes.lua`; this test renders the palette the CLI would
//! (`state::apply_to`), runs `nvim --headless` with HOME / XDG_* / ASHD_STATE_DIR in a temp
//! directory (never the user's), and fails on any failed check. Skipped when there is no
//! `nvim` (set `NVIM` to pick one) or when the repository files are not next to the crate.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use ashd_tokens::{ThemeName, render, state};

fn find_nvim() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("NVIM").map(PathBuf::from) {
        return p.exists().then_some(p);
    }
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join("nvim")).find(|p| p.is_file())
}

#[test]
fn colourschemes_match_the_board_in_headless_nvim() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let config = root.join("modules/apps/neovim/config");
    let script = root.join("modules/apps/neovim/tests/check_themes.lua");
    let board = root.join("docs/design/pages/det-14-terminal-and-lazyvim-themes-interactive.html");
    let Some(nvim) = find_nvim() else {
        eprintln!("no nvim, skipping");
        return;
    };
    if !(config.exists() && script.exists() && board.exists()) {
        eprintln!("repository files not found, skipping");
        return;
    }

    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let state_dir = home.join(".local/state/ashd");
    for dir in [".config", ".local/share", ".cache"] {
        std::fs::create_dir_all(home.join(dir)).unwrap();
    }
    let generated = state_dir.join("generated");
    state::apply_to(ThemeName::Ash, &generated).unwrap();
    // what `ashd theme set ink` would write next, put in place by the script
    std::fs::write(
        generated.join("nvim-alt.lua"),
        render::nvim_lua_for(ashd_tokens::TokenSet::builtin(), ThemeName::Ink),
    )
    .unwrap();

    let out = Command::new(&nvim)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("ASHD_STATE_DIR", &state_dir)
        .args(["--headless", "-u", "NONE", "-i", "NONE", "-n", "-l"])
        .arg(&script)
        .arg(&config)
        .arg(&board)
        .arg(generated.join("nvim-alt.lua"))
        .output()
        .expect("run nvim");
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    println!("{text}");
    assert!(out.status.success(), "nvim check failed:\n{text}");
    assert!(text.contains("FAILED 0"), "{text}");
    assert!(text.contains("LIVE ashd-ash -> ashd-ink"), "live switch not exercised:\n{text}");
    // five themes x (key groups + 16 terminal colours + lualine) is about 860
    let checked: usize = text.lines().find_map(|l| l.strip_prefix("CHECKED ")?.split(',').next()?.parse().ok()).unwrap();
    assert!(checked > 800, "only {checked} checks");
}
