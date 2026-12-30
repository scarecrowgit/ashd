//! Neovim, headless and isolated: `:colorscheme ashd-<theme>` for every theme against the
//! board (docs/design/pages/det-14), the 16 terminal colours, the lualine theme, the group
//! counts, and the live switch of a running instance. The checks are
//! `modules/apps/neovim/tests/check_themes.lua` of the configuration at `$ASHD_SETUP_DIR`; this test renders the palette the CLI would
//! (`state::apply_to`), runs `nvim --headless` with HOME / XDG_* / ASHD_STATE_DIR in a temp
//! directory (never the user's), and fails on any failed check. Skipped without
//! `ASHD_SETUP_DIR` (tests/setup-check.nix sets it); with it, a missing `nvim` (set `NVIM` to
//! pick one) or file is a failure.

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
    let Some(setup) = std::env::var_os("ASHD_SETUP_DIR").map(PathBuf::from) else {
        eprintln!("ASHD_SETUP_DIR is not set, skipping");
        return;
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let config = setup.join("modules/apps/neovim/config");
    let script = setup.join("modules/apps/neovim/tests/check_themes.lua");
    let board = root.join("docs/design/pages/det-14-terminal-and-lazyvim-themes-interactive.html");
    let nvim = find_nvim().expect("nvim in PATH or $NVIM");
    for file in [&config, &script, &board] {
        assert!(file.exists(), "{} not found", file.display());
    }

    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let state_dir = home.join(".local/state/ashd");
    for dir in [".config", ".local/share", ".cache"] {
        std::fs::create_dir_all(home.join(dir)).unwrap();
    }
    let generated = state_dir.join("generated");
    state::apply_to(ThemeName::Lumen, &generated).unwrap();
    // what `ashd theme set ash` would write next, put in place by the script
    std::fs::write(
        generated.join("nvim-alt.lua"),
        render::nvim_lua_for(ashd_tokens::TokenSet::builtin(), ThemeName::Ash),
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
    assert!(text.contains("LIVE lumen -> ashd-ash"), "live switch not exercised:\n{text}");
    assert!(text.contains("STALE current -> ash"), "removed theme not exercised:\n{text}");
    // two themes x (key groups + 16 terminal colours + lualine) is about 340
    let checked: usize = text.lines().find_map(|l| l.strip_prefix("CHECKED ")?.split(',').next()?.parse().ok()).unwrap();
    assert!(checked > 320, "only {checked} checks");
}
