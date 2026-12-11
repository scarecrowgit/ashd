//! Matching niri windows to desktop apps, and a monochrome glyph per app (rail flyout,
//! dock fallback, later alt-tab). Plain functions over the apps service state.
//!
//! The dock draws a monochrome glyph instead of the application's own icon for the apps in
//! [`DOCK_GLYPHS`] (one table: glyph, ids it stands for). The glyphs are those of
//! det-15-app-icons.html, except that the six logo marks (Zen, Obsidian, Discord, Spotify,
//! Claude, Telegram/AyuGram) and the task monitor come from the user's `rice-icons` pack and
//! supersede the det-15 functional glyphs for those apps.

use ashd_svc_apps::App;
use ashd_ui::Icon;

/// The installed app a window with `app_id` belongs to: `StartupWMClass`/id match
/// (case-insensitive), then reverse-DNS suffix (`org.gnome.Nautilus` ↔ `nautilus`), then
/// the exec basename.
pub fn app_for_app_id<'a>(apps: &'a [App], app_id: &str) -> Option<&'a App> {
    let want = app_id.to_ascii_lowercase();
    let exact = |a: &&App| a.window_app_id().eq_ignore_ascii_case(app_id) || a.id.eq_ignore_ascii_case(app_id);
    let suffix = |a: &&App| {
        let id = a.id.to_ascii_lowercase();
        id.rsplit('.').next() == Some(want.as_str()) || want.rsplit('.').next() == Some(id.as_str())
    };
    let exec = |a: &&App| {
        a.exec.first().and_then(|e| e.rsplit('/').next()).is_some_and(|b| b.eq_ignore_ascii_case(app_id))
    };
    apps.iter().find(exact).or_else(|| apps.iter().find(suffix)).or_else(|| apps.iter().find(exec))
}

/// The installed app a dock pin / CLI argument / `apps` value names: the app whose desktop id is
/// the string as written, else the one with one `.desktop` removed from the string, else the
/// one with `.desktop` added (`ashd_tokens::dock_pins::resolve`). Never rewrites the string:
/// `com.ayugram.desktop` is a whole id.
pub fn pin_app<'a>(apps: &'a [App], pin: &str) -> Option<&'a App> {
    ashd_tokens::dock_pins::resolve(pin, apps, |a| a.id.as_str())
}

/// One row of the dock glyph table: the glyph and every app id it stands for. Ids are
/// lower-case; they are compared case-insensitively with the desktop-file id, the window
/// app id (`StartupWMClass`) and the dock pin (`.desktop` suffix ignored).
#[derive(Clone, Copy, Debug)]
pub struct GlyphRow {
    pub glyph: Icon,
    pub ids: &'static [&'static str],
}

/// App ids -> glyph for the dock (det-15-app-icons.html: the ids listed under each glyph,
/// plus the variants of this machine: `zen-twilight`, `com.anthropic.Claude`). Zen, Obsidian,
/// Discord, Spotify, Claude and AyuGram (with the Telegram ids) draw the logo marks of the
/// `rice-icons` pack instead of the det-15 functional glyphs, and the task monitors (`btop`,
/// `htop`, GNOME / KDE / Mission Center / Resources) its task-monitor glyph; kitty, mail and
/// the media player keep their det-15 glyph. The file manager is not an app glyph but the
/// board's dock row draws it with its own stroke folder (det-03), so it follows the same
/// states. An app matching no row keeps its colour icon. Each id belongs to one row (tested).
pub const DOCK_GLYPHS: &[GlyphRow] = &[
    GlyphRow { glyph: Icon::Folder, ids: &["fm", "ashd-fm"] },
    GlyphRow { glyph: Icon::AppKitty, ids: &["kitty"] },
    GlyphRow { glyph: Icon::AppZen, ids: &["zen-browser", "zen", "app.zen_browser.zen", "zen-twilight", "zen-beta"] },
    GlyphRow { glyph: Icon::AppObsidian, ids: &["obsidian", "md.obsidian.obsidian"] },
    GlyphRow { glyph: Icon::AppMail, ids: &["mail", "thunderbird", "org.mozilla.thunderbird"] },
    GlyphRow { glyph: Icon::AppDiscord, ids: &["discord", "com.discordapp.discord", "vesktop", "dev.vencord.vesktop"] },
    GlyphRow { glyph: Icon::AppSpotify, ids: &["spotify", "spotify-client", "com.spotify.client"] },
    GlyphRow { glyph: Icon::AppClaude, ids: &["claude", "claude-desktop", "com.anthropic.claude"] },
    GlyphRow { glyph: Icon::AppAyugram, ids: &["ayugram", "ayugram-desktop", "com.ayugram.desktop", "telegram", "telegram-desktop", "org.telegram.desktop"] },
    GlyphRow { glyph: Icon::AppPlayer, ids: &["mpv", "io.mpv.mpv", "vlc", "org.videolan.vlc"] },
    GlyphRow {
        glyph: Icon::AppTaskMonitor,
        ids: &[
            "btop",
            "htop",
            "gnome-system-monitor",
            "org.gnome.systemmonitor",
            "io.missioncenter.missioncenter",
            "net.nokyan.resources",
            "plasma-systemmonitor",
            "org.kde.plasma-systemmonitor",
        ],
    },
];

/// The dock glyph of a pinned / running app, if its ids match a row of [`DOCK_GLYPHS`]:
/// `key` is the dock item key (desktop id or pin), `app_id` the window app id, `app` the
/// installed app (its desktop id and `StartupWMClass` count too).
pub fn dock_glyph(app: Option<&App>, app_id: &str, key: &str) -> Option<Icon> {
    let ids = [Some(key), Some(app_id), app.map(|a| a.id.as_str()), app.and_then(|a| a.startup_wm_class.as_deref())];
    // `com.ayugram.desktop` is a whole id that ends in `.desktop`: try it as written first.
    let row = |id: &str| DOCK_GLYPHS.iter().find(|r| r.ids.iter().any(|x| x.eq_ignore_ascii_case(id))).map(|r| r.glyph);
    ids.into_iter().flatten().find_map(|id| row(id).or_else(|| id.strip_suffix(".desktop").and_then(row)))
}

/// A stroke glyph for an app (by id / categories), [`Icon::Grid`] when nothing fits.
pub fn app_glyph(app: Option<&App>, app_id: &str) -> Icon {
    let id = app.map(|a| a.id.as_str()).unwrap_or(app_id).to_ascii_lowercase();
    let cats: Vec<String> = app.map(|a| a.categories.iter().map(|c| c.to_ascii_lowercase()).collect()).unwrap_or_default();
    let has = |c: &str| cats.iter().any(|x| x == c);
    let any = |keys: &[&str]| keys.iter().any(|k| id.contains(k));
    if has("terminalemulator") || any(&["kitty", "foot", "alacritty", "wezterm", "ghostty", "terminal", "konsole"]) {
        Icon::Term
    } else if has("webbrowser") || any(&["firefox", "zen", "chrom", "brave", "browser", "librewolf"]) {
        Icon::Globe
    } else if has("texteditor") || has("development") || has("ide") || any(&["nvim", "vim", "code", "zed", "emacs", "helix"]) {
        Icon::Code
    } else if has("filemanager") || any(&["nautilus", "thunar", "dolphin", "yazi", "nemo", "files"]) {
        Icon::Folder
    } else if has("instantmessaging") || has("chat") || any(&["telegram", "discord", "matrix", "element", "signal", "slack"]) {
        Icon::Chat
    } else if has("audio") || has("music") || has("player") || any(&["spotify", "music", "mpv", "player"]) {
        Icon::Music
    } else if has("graphics") || has("viewer") || any(&["imv", "image", "gimp", "krita", "loupe"]) {
        Icon::Image
    } else if has("monitor") || any(&["btop", "htop", "monitor"]) {
        Icon::Activity
    } else {
        Icon::Grid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, wm: Option<&str>, exec: &str, cats: &[&str]) -> App {
        App {
            id: id.into(),
            name: id.into(),
            exec: vec![exec.into()],
            startup_wm_class: wm.map(Into::into),
            categories: cats.iter().map(|c| c.to_string()).collect(),
            ..Default::default()
        }
    }

    /// One test per row of [`DOCK_GLYPHS`]: every id the board lists matches in any case, as a
    /// window app id, as a desktop id and as a pin with the `.desktop` suffix; the ids of this
    /// machine are named explicitly.
    macro_rules! row_test {
        ($name:ident, $glyph:expr, [$($mine:literal),*], [$($other:literal),*]) => {
            #[test]
            fn $name() {
                let row = DOCK_GLYPHS.iter().find(|r| r.glyph == $glyph).expect("row");
                for id in row.ids {
                    let upper = id.to_ascii_uppercase();
                    assert_eq!(dock_glyph(None, id, id), Some($glyph), "{id}");
                    assert_eq!(dock_glyph(None, &upper, "x-unrelated"), Some($glyph), "{upper} as window app id");
                    assert_eq!(dock_glyph(None, "x-unrelated", &format!("{id}.desktop")), Some($glyph), "{id}.desktop as pin");
                    let installed = app(id, None, "x-unrelated-exec", &[]);
                    assert_eq!(dock_glyph(Some(&installed), "x-unrelated", "x-unrelated"), Some($glyph), "{id} as desktop id");
                }
                for id in [$($mine),*] {
                    assert_eq!(dock_glyph(None, id, id), Some($glyph), "this machine: {id}");
                }
                // the window class of the installed app counts too
                let wm = app("x-unrelated", Some(row.ids[0]), "x-unrelated-exec", &[]);
                assert_eq!(dock_glyph(Some(&wm), "x-unrelated", "x-unrelated"), Some($glyph));
                for id in [$($other),*] {
                    assert_eq!(dock_glyph(None, id, id), None, "{id} must not match {:?}", $glyph);
                }
            }
        };
    }

    row_test!(glyph_fm, Icon::Folder, ["fm", "ashd-fm"], ["fm-extra", "ashd-fm-extra", "nautilus"]);
    row_test!(glyph_kitty, Icon::AppKitty, ["kitty"], ["foot", "kitty-extra"]);
    row_test!(glyph_zen, Icon::AppZen, ["zen-twilight", "zen-browser", "app.zen_browser.zen"], ["firefox", "zen-twilight-extra"]);
    row_test!(glyph_obsidian, Icon::AppObsidian, ["obsidian", "md.obsidian.Obsidian"], ["obsidian-extra"]);
    row_test!(glyph_mail, Icon::AppMail, ["thunderbird", "org.mozilla.Thunderbird"], ["evolution"]);
    row_test!(glyph_discord, Icon::AppDiscord, ["discord", "com.discordapp.Discord", "vesktop"], ["element"]);
    row_test!(glyph_spotify, Icon::AppSpotify, ["spotify", "com.spotify.Client"], ["spotube"]);
    row_test!(glyph_claude, Icon::AppClaude, ["com.anthropic.Claude", "claude-desktop"], ["claude-code"]);
    row_test!(glyph_ayugram, Icon::AppAyugram, ["ayugram-desktop", "com.ayugram.desktop", "telegram-desktop", "org.telegram.desktop"], ["telegram-extra", "signal"]);
    row_test!(glyph_player, Icon::AppPlayer, ["mpv", "io.mpv.Mpv", "vlc"], ["imv"]);
    row_test!(
        glyph_task_monitor,
        Icon::AppTaskMonitor,
        ["btop", "htop", "org.gnome.SystemMonitor", "io.missioncenter.MissionCenter", "net.nokyan.Resources", "org.kde.plasma-systemmonitor"],
        ["btop-extra", "bottom", "nvtop"]
    );

    #[test]
    fn glyph_table_is_unambiguous_and_matches_the_machine() {
        let mut seen = std::collections::HashSet::new();
        for row in DOCK_GLYPHS {
            for id in row.ids {
                assert_eq!(*id, id.to_ascii_lowercase(), "ids are lower-case");
                assert!(seen.insert(*id), "{id} appears twice");
            }
        }
        // the dock of /etc/ashd/shell.json and the windows it reports, matched as the dock does
        for (key, app_id, glyph) in [
            ("kitty", "kitty", Icon::AppKitty),
            ("zen-twilight", "zen-twilight", Icon::AppZen),
            ("fm", "fm", Icon::Folder),
            ("ashd-fm.desktop", "ashd-fm", Icon::Folder),
            ("obsidian", "obsidian", Icon::AppObsidian),
            ("thunderbird", "thunderbird", Icon::AppMail),
            ("discord", "discord", Icon::AppDiscord),
            ("spotify", "spotify", Icon::AppSpotify),
            ("com.anthropic.Claude", "com.anthropic.Claude", Icon::AppClaude),
            ("btop.desktop", "btop", Icon::AppTaskMonitor),
        ] {
            assert_eq!(dock_glyph(None, app_id, key), Some(glyph), "{key}");
        }
        assert_eq!(DOCK_GLYPHS.len(), 11);
        // unmatched apps keep their own icon
        assert_eq!(dock_glyph(None, "gimp", "gimp"), None);
        assert_eq!(dock_glyph(None, "", ""), None);
    }

    #[test]
    fn matching_and_glyphs() {
        let apps = vec![
            app("org.gnome.Nautilus", None, "nautilus", &["FileManager"]),
            app("firefox", None, "/usr/bin/firefox", &["WebBrowser"]),
            app("kitty", Some("kitty"), "kitty", &["TerminalEmulator"]),
        ];
        assert_eq!(app_for_app_id(&apps, "org.gnome.Nautilus").map(|a| a.id.as_str()), Some("org.gnome.Nautilus"));
        assert_eq!(app_for_app_id(&apps, "nautilus").map(|a| a.id.as_str()), Some("org.gnome.Nautilus"));
        assert_eq!(app_for_app_id(&apps, "Firefox").map(|a| a.id.as_str()), Some("firefox"));
        assert!(app_for_app_id(&apps, "foot").is_none());
        assert_eq!(app_glyph(app_for_app_id(&apps, "kitty"), "kitty"), Icon::Term);
        assert_eq!(app_glyph(None, "foot"), Icon::Term);
        assert_eq!(app_glyph(None, "weird"), Icon::Grid);
    }
}
