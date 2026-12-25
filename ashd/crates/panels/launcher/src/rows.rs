//! Result rows per mode.

use std::{collections::HashMap, time::SystemTime};

use gpui::App;
use nucleo_matcher::{
    Utf32Str,
    pattern::{CaseMatching, Normalization, Pattern},
};
use ashd_shell_core::{ages, apps::dock_glyph};
use ashd_svc_apps::{App as DesktopApp, find_app_for_window, search};
use ashd_ui::Icon;

use crate::{
    LauncherPanel, calc, emoji, files, history,
    model::{Act, Row, RowIcon, ago, command_reads_like, human_age, human_size, looks_like_command, needs_shell, place_command, substring_indices, web_targets},
};

/// App and window rows in a mixed result list.
const MIXED_LIMIT: usize = 6;
/// Before typing (board Launcher): five applications and three windows.
const EMPTY_APPS: usize = 5;
const EMPTY_WINDOWS: usize = 3;
/// Earlier sums under the answer.
const EARLIER_SUMS: usize = 3;
/// Earlier commands under an output: the block and these fit without scrolling.
const EARLIER_COMMANDS: usize = 5;
/// What a command row says about itself.
const OUTPUT_HERE: &str = "The output shows here";

/// The line glyph the dock draws for the app, or the app's own icon.
fn app_icon(app: Option<&DesktopApp>, app_id: &str) -> RowIcon {
    let key = app.map_or(app_id, |a| a.id.as_str());
    match dock_glyph(app, app_id, key) {
        Some(glyph) => RowIcon::Glyph(glyph),
        None => RowIcon::App(app.and_then(|a| a.icon_path.clone())),
    }
}

fn app_row(app: &DesktopApp, indices: Vec<u32>, open: usize) -> Row {
    let sub = app.generic_name.clone().or_else(|| app.comment.clone()).unwrap_or_default();
    Row::new(app_icon(Some(app), app.window_app_id()), app.name.clone(), sub, Act::LaunchApp(Box::new(app.clone())))
        .matched(indices)
        .place(if open > 0 { format!("{open} open") } else { String::new() })
}

/// The row that runs what was typed.
fn typed_command_row(line: &str) -> Row {
    let short: String = line.chars().take(48).collect();
    let cut = if short.len() < line.len() { "…" } else { "" };
    let sub = if needs_shell(line) { format!("Through your shell. {OUTPUT_HERE}") } else { OUTPUT_HERE.to_string() };
    Row::command(RowIcon::Glyph(Icon::Terminal), format!("Run {short}{cut}"), sub, line).hint("run")
}

struct Win<'a> {
    id: u64,
    title: String,
    app: Option<&'a DesktopApp>,
    app_id: String,
    focus: (u64, u32),
    /// "2 min ago"; empty for a window that never had the focus.
    seen: String,
}

impl LauncherPanel {
    pub(crate) fn app_rows(&mut self, q: &str, cx: &App) -> Vec<Row> {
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
                    focus: w.focus_timestamp.map(|t| (t.secs, t.nanos)).unwrap_or_default(),
                    seen: ages::unfocused_for(w).map(|d| ago(d.as_secs())).unwrap_or_default(),
                }
            })
            .collect();
        wins.sort_by(|a, b| b.focus.cmp(&a.focus).then(a.id.cmp(&b.id)));
        let mut open: HashMap<&str, usize> = HashMap::new();
        for app in wins.iter().filter_map(|w| w.app) {
            *open.entry(app.id.as_str()).or_default() += 1;
        }
        let open_of = |a: &DesktopApp| open.get(a.id.as_str()).copied().unwrap_or(0);
        let window_row = |w: &Win| {
            let app = w.app.map(|a| a.name.clone()).unwrap_or_else(|| w.app_id.clone());
            Row::new(app_icon(w.app, &w.app_id), w.title.clone(), app, Act::FocusWindow(w.id)).place(w.seen.clone())
        };

        if q.trim().is_empty() {
            let hits = search(&apps, "", EMPTY_APPS);
            // launched apps first under "Recent", the rest (a fresh machine) under "Apps"
            let (mut seen_recent, mut seen_apps) = (false, false);
            let mut rows: Vec<Row> = Vec::new();
            for h in &hits {
                let a = &apps[h.index];
                let r = app_row(a, Vec::new(), open_of(a));
                let recent = a.launch_count > 0;
                rows.push(match (recent, seen_recent, seen_apps) {
                    (true, false, _) => {
                        seen_recent = true;
                        r.section("Recent")
                    }
                    (false, _, false) => {
                        seen_apps = true;
                        r.section("Apps")
                    }
                    _ => r,
                });
            }
            for (i, w) in wins.iter().take(EMPTY_WINDOWS).enumerate() {
                let r = window_row(w);
                rows.push(if i == 0 { r.section("Windows") } else { r });
            }
            return rows;
        }

        let pattern = Pattern::parse(q.trim(), CaseMatching::Smart, Normalization::Smart);
        let mut scored: Vec<(u32, Row)> = Vec::new();
        let mut app_hits = 0;
        for h in search(&apps, q, MIXED_LIMIT) {
            app_hits += 1;
            let a = &apps[h.index];
            scored.push((h.score, app_row(a, h.name_indices, open_of(a))));
        }
        let mut buf = Vec::new();
        let mut idx = Vec::new();
        for w in &wins {
            let hay = format!("{} {}", w.title, w.app_id);
            if let Some(score) = pattern.score(Utf32Str::new(&hay, &mut buf), &mut self.matcher).map(|s| s * 7 / 10) {
                idx.clear();
                let mut matched = Vec::new();
                if pattern.indices(Utf32Str::new(&w.title, &mut buf), &mut self.matcher, &mut idx).is_some() {
                    idx.sort_unstable();
                    idx.dedup();
                    matched = idx.clone();
                }
                scored.push((score, window_row(w).matched(matched)));
            }
        }
        scored.sort_by_key(|b| std::cmp::Reverse(b.0));
        let mut rows: Vec<Row> = scored.into_iter().take(MIXED_LIMIT).map(|(_, r)| r).collect();

        // one matching command from the `>` history (the last one that contains the query, else
        // the last one that matches at all), then the jump into file search
        let now = history::now();
        let score = |cmd: &str, m: &mut nucleo_matcher::Matcher, buf: &mut Vec<char>| pattern.score(Utf32Str::new(cmd, buf), m);
        let hits: Vec<&(String, u64)> =
            self.run_history.iter().filter(|(c, _)| score(c, &mut self.matcher, &mut buf).is_some()).collect();
        let mut cmd_hit = hits.iter().find(|(c, _)| command_reads_like(c, q)).or(hits.first()).map(|(cmd, at)| {
            idx.clear();
            pattern.indices(Utf32Str::new(cmd, &mut buf), &mut self.matcher, &mut idx);
            idx.sort_unstable();
            idx.dedup();
            let sub = format!("last run {}", ago(now.saturating_sub(*at)));
            Row::command(RowIcon::Glyph(Icon::Terminal), cmd.clone(), sub, cmd).mono().matched(idx.clone()).hint("run")
        });
        // A query that is no application (or reads as a command line) can be run: output
        // appears right here. Nothing else in the list is for it, so it comes before the
        // jump into the file search.
        let line = q.trim();
        let typed = (app_hits == 0 || looks_like_command(q)).then(|| typed_command_row(line));
        if typed.is_some() && cmd_hit.as_ref().is_some_and(|r| r.title == line) {
            cmd_hit = None;
        }
        if let Some(cmd) = cmd_hit {
            rows = place_command(rows, cmd, q);
        }
        rows.extend(typed);
        rows.push(
            Row::new(
                RowIcon::Glyph(Icon::Folder),
                format!("Search files for {}", q.trim()),
                "",
                Act::Mode(ashd_ipc::LauncherMode::Files, q.trim().to_string()),
            )
            .hint("/"),
        );
        rows
    }

    pub(crate) fn file_rows(&self, _cx: &App) -> Vec<Row> {
        let Some(res) = &self.files.results else { return Vec::new() };
        let home = dirs::home_dir().unwrap_or_default();
        let toks = files::tokens(&res.query);
        let now = SystemTime::now();
        res.hits
            .iter()
            .map(|h| {
                let name = h.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let dir = h.path.parent().map(|p| files::tilde(p, &home)).unwrap_or_default();
                let age = h.mtime.and_then(|m| now.duration_since(m).ok()).map(|d| human_age(d.as_secs()));
                let what = if h.is_dir { "folder".to_string() } else { human_size(h.size) };
                let place = [Some(what), age].into_iter().flatten().collect::<Vec<_>>().join(", ");
                let folder = h.path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| h.path.clone());
                let open = |p: &std::path::Path| Act::Spawn(vec!["xdg-open".into(), p.display().to_string()]);
                Row::new(
                    RowIcon::Glyph(if h.is_dir { Icon::Folder } else { Icon::File }),
                    name.clone(),
                    dir,
                    open(&h.path),
                )
                .place(place)
                .matched(substring_indices(&name, &toks))
                .alt(open(&folder))
            })
            .collect()
    }

    /// The answer, then the last sums: Enter on one puts it back into the field.
    pub(crate) fn calc_rows(&self) -> Vec<Row> {
        let earlier = self.calc.history.iter().take(EARLIER_SUMS).enumerate().map(|(i, (sum, result))| {
            let row = Row::new(RowIcon::Glyph(Icon::Calc), sum.clone(), "", Act::Put(sum.clone()))
                .mono()
                .alt(Act::Copy(result.clone()))
                .place(calc::shown(result));
            if i == 0 { row.section("Earlier") } else { row }
        });
        std::iter::once(Row::answer()).chain(earlier).collect()
    }

    pub(crate) fn run_rows(&mut self, q: &str) -> Vec<Row> {
        let q = q.trim();
        let now = history::now();
        let hist_row = |cmd: &str, at: u64, matched: Vec<u32>| {
            Row::command(RowIcon::Glyph(Icon::Terminal), cmd, "", cmd)
                .mono()
                .matched(matched)
                .place(ago(now.saturating_sub(at)))
        };
        let captioned = |mut rows: Vec<Row>| {
            if let Some(first) = rows.first_mut() {
                first.section = Some("Earlier");
            }
            rows
        };
        // the output, and what was run before it
        if let Some(run) = &self.run {
            let earlier = self.run_history.iter().filter(|(c, _)| *c != run.command).take(EARLIER_COMMANDS);
            let earlier = captioned(earlier.map(|(c, t)| hist_row(c, *t, Vec::new())).collect());
            return std::iter::once(Row::output(&run.command)).chain(earlier).collect();
        }
        if q.is_empty() {
            let all = self.run_history.iter().take(crate::MAX_VISIBLE + 2);
            return captioned(all.map(|(c, t)| hist_row(c, *t, Vec::new())).collect());
        }
        let mut rows = vec![typed_command_row(q).mono()];
        let pattern = Pattern::parse(q, CaseMatching::Smart, Normalization::Smart);
        let (mut buf, mut idx) = (Vec::new(), Vec::new());
        let mut hits: Vec<(u32, usize, Vec<u32>)> = Vec::new();
        for (i, (cmd, _)) in self.run_history.iter().enumerate() {
            if cmd == q {
                continue;
            }
            if let Some(s) = pattern.score(Utf32Str::new(cmd, &mut buf), &mut self.matcher) {
                idx.clear();
                pattern.indices(Utf32Str::new(cmd, &mut buf), &mut self.matcher, &mut idx);
                idx.sort_unstable();
                idx.dedup();
                hits.push((s, i, idx.clone()));
            }
        }
        hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let hits = hits.into_iter().take(crate::MAX_VISIBLE).map(|(_, i, m)| {
            let (c, t) = &self.run_history[i];
            hist_row(c, *t, m)
        });
        rows.extend(captioned(hits.collect()));
        rows
    }

    pub(crate) fn emoji_rows(&mut self, q: &str, cx: &App) -> Vec<Row> {
        let newest = *self.newest_emoji.get_or_insert_with(|| emoji::newest_drawn(cx));
        emoji::search(q, &mut self.matcher, &self.recent_emoji, newest)
            .into_iter()
            .map(|h| Row::new(RowIcon::Text(h.glyph.to_string()), h.name, "", Act::Copy(h.glyph.to_string())).matched(h.indices))
            .collect()
    }

    pub(crate) fn web_rows(&mut self, q: &str) -> Vec<Row> {
        let custom = std::env::var("ASHD_SEARCH_URL").ok();
        web_targets(q, custom.as_deref())
            .into_iter()
            // with nothing to search for only the engines one can name are of use
            .filter(|t| !t.query.is_empty() || t.key.is_some())
            .map(|t| {
                let (title, act) = match t.key {
                    // nothing to open yet: Enter picks the engine
                    Some(key) if t.query.is_empty() => (t.name, Act::Put(format!("{key} "))),
                    _ => (format!("Search {} for {}", t.name, t.query), Act::Spawn(vec!["xdg-open".into(), t.url])),
                };
                let row = Row::new(RowIcon::Glyph(Icon::Globe), title, "", act);
                match t.key {
                    Some(key) => row.hint(key),
                    None => row,
                }
            })
            .collect()
    }
}
