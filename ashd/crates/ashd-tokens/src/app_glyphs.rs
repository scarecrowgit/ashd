//! The apps that are drawn with a line glyph instead of their own icon: one table for the dock, the
//! launcher and the notifications (`ashd_shell_core::apps::dock_glyph`) and for niri's switcher and
//! overview (`render`, which writes [`AppGlyph::pattern`] and the drawing into `niri.kdl`).
//!
//! The glyphs are the Lumen boards' (`I.app_*`), but for six apps: Zen, Obsidian, Discord, Spotify,
//! Claude and AyuGram / Telegram have the marks of the owner's `rice-icons` pack, which he wanted
//! back. An app without a row keeps its own icon in the shell and has a plain window in niri.

/// One glyph and every app id it stands for: desktop-file ids and window app ids, lower case,
/// compared without regard to case. An id belongs to one row.
#[derive(Clone, Copy, Debug)]
pub struct AppGlyph {
    /// The file in `assets/icons`, without `.svg`.
    pub icon: &'static str,
    /// Its contents at each level of [`crate::metrics::strict`].
    pub(crate) drawings: [&'static str; 3],
    pub ids: &'static [&'static str],
}

/// An icon file at the three levels; `own`: one of the owner's marks, the same file at all of them.
macro_rules! drawings {
    ($icon:literal own) => {
        [include_str!(concat!("../../../assets/icons/", $icon, ".svg")); 3]
    };
    ($icon:literal) => {
        [
            include_str!(concat!("../../../assets/icons/level-0/", $icon, ".svg")),
            include_str!(concat!("../../../assets/icons/level-1/", $icon, ".svg")),
            include_str!(concat!("../../../assets/icons/", $icon, ".svg")),
        ]
    };
}

/// The glyph of every other app.
const OTHER_APP: [&str; 3] = drawings!("window");

pub(crate) fn other_app_svg(level: usize) -> &'static str {
    OTHER_APP[level]
}

macro_rules! rows {
    ($($icon:literal $($own:ident)?: [$($id:literal),* $(,)?]),* $(,)?) => {
        &[$(AppGlyph {
            icon: $icon,
            drawings: drawings!($icon $($own)?),
            ids: &[$($id),*],
        }),*]
    };
}

pub const APP_GLYPHS: &[AppGlyph] = rows! {
    "folder": ["fm", "ashd-fm", "ashd-fm-picker"],
    "app_kitty": ["kitty"],
    "app_zen" own: ["zen-browser", "zen", "app.zen_browser.zen", "zen-twilight", "zen-beta"],
    "app_obsidian" own: ["obsidian", "md.obsidian.obsidian"],
    "app_mail": ["mail", "thunderbird", "org.mozilla.thunderbird"],
    "app_discord" own: [
        "discord", "com.discordapp.discord",
        "discord-ptb", "discordptb", "com.discordapp.discordptb",
        "discord-canary", "discordcanary", "com.discordapp.discordcanary",
        "discord-development", "discorddevelopment",
        // other clients
        "vesktop", "dev.vencord.vesktop",
        "equibop", "io.github.equicord.equibop",
        "legcord", "app.legcord.legcord",
        "webcord", "io.github.spacingbat3.webcord",
    ],
    "app_spotify" own: ["spotify", "spotify-client", "com.spotify.client"],
    "app_claude" own: ["claude", "claude-desktop", "com.anthropic.claude"],
    "app_ayugram" own: [
        "ayugram", "ayugram-desktop", "com.ayugram.desktop", "telegram", "telegram-desktop", "org.telegram.desktop",
    ],
    "app_player": ["mpv", "io.mpv.mpv", "vlc", "org.videolan.vlc"],
    "app_task_monitor": [
        "ashd-am",
        "btop",
        "htop",
        "gnome-system-monitor",
        "org.gnome.systemmonitor",
        "io.missioncenter.missioncenter",
        "net.nokyan.resources",
        "plasma-systemmonitor",
        "org.kde.plasma-systemmonitor",
    ],
};

impl AppGlyph {
    /// The row of an app id as it is written, in any case.
    pub fn of(id: &str) -> Option<&'static AppGlyph> {
        APP_GLYPHS.iter().find(|g| g.ids.iter().any(|x| x.eq_ignore_ascii_case(id)))
    }

    /// All ids as one regular expression, for niri's `app-id`.
    pub fn pattern(&self) -> String {
        // `[.]`, not an escaped dot: no backslashes in a KDL string
        format!("(?i)^({})$", self.ids.join("|").replace('.', "[.]"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_belongs_to_one_row() {
        let mut seen = std::collections::HashSet::new();
        for g in APP_GLYPHS {
            for id in g.ids {
                assert_eq!(*id, id.to_ascii_lowercase(), "ids are lower case");
                assert!(id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)), "{id} in a regular expression");
                assert!(seen.insert(*id), "{id} appears twice");
            }
        }
        assert_eq!(AppGlyph::of("Com.Anthropic.Claude").map(|g| g.icon), Some("app_claude"));
        // the mark does not depend on the client
        for id in ["discord", "com.discordapp.Discord", "discord-canary", "vesktop", "dev.vencord.Vesktop", "equibop"] {
            assert_eq!(AppGlyph::of(id).map(|g| g.icon), Some("app_discord"), "{id}");
        }
        assert!(AppGlyph::of("gimp").is_none() && AppGlyph::of("").is_none());
    }

    /// niri gets the paths of a file joined to one: a later one must start at an absolute point, or
    /// it is drawn from where the one before ended.
    #[test]
    fn every_path_starts_where_it_says() {
        for g in APP_GLYPHS {
            for d in g.drawings.iter().flat_map(|svg| svg.split(" d=\"").skip(2)) {
                assert!(d.starts_with('M'), "{}: {}", g.icon, &d[..d.len().min(20)]);
            }
        }
    }

    /// Everything the hosts pin to the dock or start by a key (`hosts/*/desktop.nix`,
    /// `hosts/*/vars.nix` of the configuration at `$ASHD_SETUP_DIR`) has a glyph, read from those files.
    /// Skipped without the variable; the configuration's flake runs it (tests/setup-check.nix).
    #[test]
    fn the_apps_of_the_hosts_have_a_glyph() {
        let Some(setup) = std::env::var_os("ASHD_SETUP_DIR") else {
            eprintln!("ASHD_SETUP_DIR is not set, skipping");
            return;
        };
        let dir = std::fs::read_dir(std::path::Path::new(&setup).join("hosts")).expect("hosts/ in ASHD_SETUP_DIR");
        let mut apps = Vec::new();
        for host in dir.map(|d| d.unwrap().path()) {
            let read = |f: &str| std::fs::read_to_string(host.join(f)).unwrap_or_default();
            let desktop = read("desktop.nix");
            if let Some((_, pins)) = desktop.split_once("dock.pinned = [") {
                let pins = pins.split_once(']').unwrap().0;
                apps.extend(pins.split('"').skip(1).step_by(2).map(|p| p.trim_end_matches(".desktop").to_string()));
            }
            for line in read("vars.nix").lines() {
                if let Some((key, value)) = line.split_once('=')
                    && ["terminal", "browser", "fileManager"].contains(&key.trim())
                {
                    apps.push(value.trim().trim_matches([';', '"']).to_string());
                }
            }
        }
        assert!(apps.len() >= 14, "two hosts, four pins and three apps each: {apps:?}");
        for app in apps {
            assert!(AppGlyph::of(&app).is_some(), "{app}");
        }
    }
}
