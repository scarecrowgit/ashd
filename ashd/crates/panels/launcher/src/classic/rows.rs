//! What the rows of the old launcher say. Which rows there are and in what order is today's:
//! `rank.rs`, `emoji.rs`, `model.rs`.

use std::{collections::HashMap, time::SystemTime};

use gpui::App;
use ashd_ipc::LauncherMode;
use ashd_svc_apps::{App as DesktopApp, find_app_for_window, search};
use ashd_ui::Icon;

use crate::{
    LauncherPanel, emoji, files, history,
    model::{Act, Row, RowIcon, human_age, human_size, looks_like_command, needs_shell, substring_indices, web_targets},
    rank::{self, What, WindowName},
};

/// App and window rows in a mixed result list.
const MIXED_LIMIT: usize = 6;
const EMPTY_APPS: usize = 6;
const EMPTY_WINDOWS: usize = 4;

fn ws_label(idx: u8) -> String {
    format!("ws {idx:02}")
}

fn app_row(app: &DesktopApp, indices: Vec<u32>, ws: Option<u8>) -> Row {
    let base = app.generic_name.clone().or_else(|| app.comment.clone()).unwrap_or_else(|| "Application".to_string());
    let subtitle = match ws {
        Some(ws) => format!("{base} · {}", ws_label(ws)),
        None => base,
    };
    Row::new(RowIcon::App(app.icon_path.clone()), app.name.clone(), subtitle, Act::LaunchApp(Box::new(app.clone())))
        .matched(indices)
}

/// The command row of what was typed.
fn typed_row(line: &str) -> Row {
    let short: String = line.chars().take(48).collect();
    let cut = if short.len() < line.len() { "…" } else { "" };
    let note = if needs_shell(line) { " · through your shell" } else { "" };
    let sub = format!("command{note} · output shown here");
    Row::command(RowIcon::Glyph(Icon::Terminal), format!("Run “{short}{cut}”"), sub, line).hint("run")
}

fn last_run(now: u64, at: u64) -> String {
    format!("command · last run {}", tight_age(now.saturating_sub(at)))
}

/// `now`, `15 min`, `1h`, `4d`, `3mo`, `2y`.
fn tight_age(secs: u64) -> String {
    let age = human_age(secs);
    if age.ends_with("min") { age } else { age.replace(' ', "") }
}

/// `TravelAndPlaces` → `Travel & places`.
fn humanize(debug_name: &str) -> String {
    let mut out = String::new();
    for (i, c) in debug_name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out.replace(" and ", " & ")
}

/// `:rocket: · Travel & places`.
fn emoji_subtitle(glyph: &str) -> String {
    let Some(e) = emojis::get(glyph) else { return String::new() };
    let group = humanize(&format!("{:?}", e.group()));
    match e.shortcode() {
        Some(code) => format!(":{code}: · {group}"),
        None => group,
    }
}

/// The engines in the order the old list had them; one named in the query stays in front.
const ENGINE_ORDER: [&str; 7] = ["ddg", "g", "w", "gh", "yt", "cr", "nix"];

struct Win<'a> {
    id: u64,
    title: String,
    app: Option<&'a DesktopApp>,
    app_id: String,
    ws: Option<u8>,
    focus: (u64, u32),
}

impl LauncherPanel {
    /// The rows of the old list. An output or an answer takes the place of the whole list, so
    /// there is one row then, for the keys that act on it.
    pub(crate) fn classic_rows(&mut self, q: &str, cx: &App) -> Vec<Row> {
        if let Some(run) = &self.run {
            return vec![Row::output(&run.command)];
        }
        match self.mode {
            None => self.classic_app_rows(q, cx),
            Some(LauncherMode::Calc) => vec![Row::answer()],
            Some(LauncherMode::Files) => self.classic_file_rows(),
            Some(LauncherMode::Run) => self.classic_run_rows(q),
            Some(LauncherMode::Emoji) => self.classic_emoji_rows(q, cx),
            Some(LauncherMode::Web) => self.classic_web_rows(q),
        }
    }

    fn classic_app_rows(&mut self, q: &str, cx: &App) -> Vec<Row> {
        let apps = self.ctx.services.apps.state.read(cx).apps.clone();
        let niri = self.ctx.niri.read(cx);
        let mut wins: Vec<Win> = niri
            .windows
            .values()
            .map(|w| {
                let app_id = w.app_id.clone().unwrap_or_default();
                Win {
                    id: w.id,
                    title: w.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| app_id.clone()),
                    app: find_app_for_window(&apps, &app_id),
                    app_id,
                    // the number the user sees (hidden scratch workspaces skipped), not niri's idx
                    ws: w.workspace_id.and_then(|id| niri.desk_number(id)).map(|n| n.min(u8::MAX as usize) as u8),
                    focus: w.focus_timestamp.map(|t| (t.secs, t.nanos)).unwrap_or_default(),
                }
            })
            .collect();
        wins.sort_by(|a, b| b.focus.cmp(&a.focus).then(a.id.cmp(&b.id)));
        // workspace of the most recently used window of each app (the subtitle "· ws 01")
        let mut running: HashMap<&str, u8> = HashMap::new();
        for w in &wins {
            if let (Some(app), Some(ws)) = (w.app, w.ws) {
                running.entry(app.id.as_str()).or_insert(ws);
            }
        }
        let window_row = |w: &Win| {
            let sub_app = w.app.map(|a| a.name.clone()).unwrap_or_else(|| w.app_id.clone());
            let subtitle = match w.ws {
                Some(ws) => format!("{sub_app} · {}", ws_label(ws)),
                None => sub_app,
            };
            Row::new(RowIcon::App(w.app.and_then(|a| a.icon_path.clone())), w.title.clone(), subtitle, Act::FocusWindow(w.id))
                .hint("window")
        };

        if q.trim().is_empty() {
            let hits = search(&apps, "", EMPTY_APPS);
            // launched apps first under "recent", the rest under "apps"
            let (mut seen_recent, mut seen_apps) = (false, false);
            let mut rows: Vec<Row> = Vec::new();
            for h in &hits {
                let a = &apps[h.index];
                let r = app_row(a, Vec::new(), running.get(a.id.as_str()).copied());
                let recent = a.launch_count > 0;
                rows.push(match (recent, seen_recent, seen_apps) {
                    (true, false, _) => {
                        seen_recent = true;
                        r.section("recent")
                    }
                    (false, _, false) => {
                        seen_apps = true;
                        r.section("apps")
                    }
                    _ => r,
                });
            }
            for (i, w) in wins.iter().take(EMPTY_WINDOWS).enumerate() {
                let r = window_row(w);
                rows.push(if i == 0 { r.section("windows") } else { r });
            }
            return rows;
        }

        let names: Vec<WindowName> = wins
            .iter()
            .map(|w| WindowName { title: &w.title, app_name: w.app.map_or("", |a| &a.name), app_id: &w.app_id })
            .collect();
        let found = rank::find(&apps, &names, q, &mut self.matcher);
        let app_hits = found.iter().filter(|f| matches!(f.what, What::App(_))).count();
        let mut rows: Vec<Row> = found
            .into_iter()
            .take(MIXED_LIMIT)
            .map(|f| {
                let row = match f.what {
                    What::App(i) => app_row(&apps[i], f.matched, running.get(apps[i].id.as_str()).copied()),
                    What::Window(i) => window_row(&wins[i]).matched(f.matched),
                };
                row.named(f.rank.named())
            })
            .collect();

        // one matching command from the `>` history, then the jump into file search
        let now = history::now();
        let pattern = rank::pattern(q);
        let best = rank::best_command(&self.run_history, q, &mut self.matcher);
        let mut cmd_hit = best.map(|(cmd, at)| {
            let matched = rank::matched(&pattern, cmd, &mut self.matcher);
            Row::command(RowIcon::Glyph(Icon::Terminal), cmd.clone(), last_run(now, *at), cmd).matched(matched).hint("run")
        });
        // A query that is no application (or reads as a command line) can be run: output
        // appears right here. Nothing else in the list is for it, so it comes before the
        // jump into the file search.
        let line = q.trim();
        let typed = (app_hits == 0 || looks_like_command(q)).then(|| typed_row(line));
        if typed.is_some() && cmd_hit.as_ref().is_some_and(|r| r.title == line) {
            cmd_hit = None;
        }
        if let Some(cmd) = cmd_hit {
            rows = rank::place_command(rows, cmd, q);
        }
        rows.extend(typed);
        let short: String = q.trim().chars().take(24).collect();
        rows.push(
            Row::new(
                RowIcon::Glyph(Icon::Folder),
                format!("Files — {short}…"),
                format!("search your files for “{}”", q.trim()),
                Act::Mode(ashd_ipc::LauncherMode::Files, q.trim().to_string()),
            )
            .hint("/"),
        );
        rows
    }

    fn classic_file_rows(&self) -> Vec<Row> {
        let Some(res) = &self.files.results else { return Vec::new() };
        let home = dirs::home_dir().unwrap_or_default();
        let toks = files::tokens(&res.query);
        let now = SystemTime::now();
        res.hits
            .iter()
            .map(|h| {
                let name = h.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let dir = h.path.parent().map(|p| files::tilde(p, &home)).unwrap_or_default();
                let age = h
                    .mtime
                    .and_then(|m| now.duration_since(m).ok())
                    .map(|d| human_age(d.as_secs()))
                    .unwrap_or_default();
                let subtitle = if h.is_dir {
                    format!("{dir} · folder · {age}")
                } else {
                    format!("{dir} · {} · {age}", human_size(h.size))
                };
                let folder = h.path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| h.path.clone());
                let open = |p: &std::path::Path| Act::Spawn(vec!["xdg-open".into(), p.display().to_string()]);
                Row::new(
                    RowIcon::Glyph(if h.is_dir { Icon::Folder } else { Icon::File }),
                    name.clone(),
                    subtitle,
                    open(&h.path),
                )
                .matched(substring_indices(&name, &toks))
                .alt(open(&folder))
            })
            .collect()
    }

    /// Today's rows of the `>` mode under their old names.
    fn classic_run_rows(&mut self, q: &str) -> Vec<Row> {
        let line = q.trim();
        let now = history::now();
        let mut rows = self.run_rows(q);
        for row in &mut rows {
            row.section = None;
            let Act::Run(cmd) = &row.primary else { continue };
            match self.run_history.iter().find(|(c, _)| c == cmd && c != line) {
                Some((_, at)) => row.subtitle = last_run(now, *at),
                None => {
                    let note = if needs_shell(line) { " · through your shell" } else { "" };
                    row.title = line.to_string();
                    row.subtitle = format!("run command{note} · output shown here");
                    row.hint = None;
                }
            }
        }
        rows
    }

    fn classic_emoji_rows(&mut self, q: &str, cx: &App) -> Vec<Row> {
        let newest = *self.newest_emoji.get_or_insert_with(|| emoji::newest_drawn(cx));
        emoji::search(q, &mut self.matcher, &self.recent_emoji, newest)
            .into_iter()
            .map(|h| {
                let glyph = h.glyph.to_string();
                Row::new(RowIcon::Text(glyph.clone()), h.name, emoji_subtitle(h.glyph), Act::Copy(glyph)).matched(h.indices)
            })
            .collect()
    }

    fn classic_web_rows(&mut self, q: &str) -> Vec<Row> {
        let custom = std::env::var("ASHD_SEARCH_URL").ok();
        let mut targets = web_targets(q, custom.as_deref());
        targets.retain(|t| !t.query.is_empty());
        // the first one is the default or the one named in the query
        if let Some((_, rest)) = targets.split_first_mut() {
            rest.sort_by_key(|t| t.key.map_or(0, |k| 1 + ENGINE_ORDER.iter().position(|o| *o == k).unwrap_or(ENGINE_ORDER.len())));
        }
        targets
            .into_iter()
            .map(|t| {
                let title = if t.key.is_some() { format!("Search {}", t.name) } else { "Default search".into() };
                let open = Act::Spawn(vec!["xdg-open".into(), t.url]);
                Row::new(RowIcon::Glyph(Icon::Globe), title, format!("“{}”", t.query), open)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_words() {
        assert_eq!([30, 900, 7_300, 2 * 86_400].map(tight_age), ["now", "15 min", "2h", "2d"]);
        assert_eq!(emoji_subtitle("🚀"), ":rocket: · Travel & places");
        let row = typed_row("echo $HOME");
        assert_eq!((row.title.as_str(), row.subtitle.as_str()), ("Run “echo $HOME”", "command · through your shell · output shown here"));
        assert_eq!(app_row(&DesktopApp::default(), Vec::new(), Some(2)).subtitle, "Application · ws 02");
    }
}
