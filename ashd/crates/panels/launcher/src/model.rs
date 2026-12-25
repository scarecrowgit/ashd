//! Result rows and the small pure helpers around them (text, sizes, ages, command lines,
//! web search URLs). No GPUI beyond the icon enum.

use std::{ops::Range, path::PathBuf};

use ashd_ipc::LauncherMode;
use ashd_svc_apps::App;
use ashd_ui::Icon;

/// Rows visible at once; the list scrolls past that (selection keeps itself in view).
pub const MAX_VISIBLE: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub enum RowIcon {
    /// The app's icon file, generic app glyph when `None`.
    App(Option<PathBuf>),
    Glyph(Icon),
    /// A glyph drawn as text (emoji).
    Text(String),
}

/// What Enter does. Executed by the panel (spawns go through niri).
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    LaunchApp(Box<App>),
    FocusWindow(u64),
    /// Spawn this argv through niri.
    Spawn(Vec<String>),
    /// A typed command line, run here: its output is shown in the launcher
    /// (`runner`, `sh -lc`).
    Run(String),
    /// A typed command line, detached and silent: shell-less argv when possible, the user's
    /// shell otherwise, spawned through niri. Shift+Enter.
    RunDetached(String),
    /// A typed command line in the configured terminal, which stays open after the command
    /// exits (`kitty --hold sh -lc …`). Ctrl+Enter.
    RunInTerminal(String),
    /// Copy to the clipboard (`wl-copy`).
    Copy(String),
    /// Switch to a prefix mode with this query.
    Mode(LauncherMode, String),
    /// Put this text into the field and stay (an earlier sum, the key of a search engine).
    Put(String),
}

/// What a row of the list looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RowKind {
    /// 44 px: glyph, title, sub, place, hint.
    #[default]
    Line,
    /// The answer of the calculator.
    Answer,
    /// The output of the command that was run here.
    Output,
}

impl RowKind {
    pub const fn height(self) -> f32 {
        match self {
            Self::Line => 44.0,
            Self::Answer => 96.0,
            Self::Output => 158.0,
        }
    }

    /// Where the node of the thread stands in the row.
    pub const fn mid(self) -> f32 {
        match self {
            Self::Line => 22.0,
            Self::Answer => 66.0,
            Self::Output => 24.0,
        }
    }
}

/// Padding above the first row; height of a group's caption.
pub const LIST_TOP: f32 = 8.0;
pub const CAPTION_H: f32 = 30.0;

/// How far the lit thread reaches from the top of the list: the node of row `at` of the rows
/// on screen (`shown`: kind, has a caption).
pub fn thread_to(shown: impl IntoIterator<Item = (RowKind, bool)>, at: usize) -> f32 {
    let mut y = LIST_TOP;
    for (i, (kind, caption)) in shown.into_iter().enumerate() {
        if caption {
            y += CAPTION_H;
        }
        if i == at {
            return y + kind.mid();
        }
        y += kind.height();
    }
    0.0
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: RowKind,
    pub icon: RowIcon,
    pub title: String,
    /// Matched char indices in `title` (strong and underlined).
    pub matched: Vec<u32>,
    /// The title is a command or a sum: mono.
    pub mono: bool,
    pub subtitle: String,
    /// Right end: "4 open", "2 min ago", "6.8K, 2 min".
    pub place: Option<String>,
    /// Right end, a keycap: "run", "/", "gh".
    pub hint: Option<String>,
    /// Section label drawn above this row.
    pub section: Option<&'static str>,
    pub primary: Act,
    /// Shift+Enter.
    pub alt: Option<Act>,
    /// Ctrl+Enter.
    pub ctrl: Option<Act>,
}

impl Row {
    pub fn new(icon: RowIcon, title: impl Into<String>, subtitle: impl Into<String>, primary: Act) -> Self {
        Self {
            kind: RowKind::Line,
            icon,
            title: title.into(),
            matched: Vec::new(),
            mono: false,
            subtitle: subtitle.into(),
            place: None,
            hint: None,
            section: None,
            primary,
            alt: None,
            ctrl: None,
        }
    }
    pub fn matched(mut self, m: Vec<u32>) -> Self {
        self.matched = m;
        self
    }
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    /// An empty text leaves the place empty.
    pub fn place(mut self, p: impl Into<String>) -> Self {
        self.place = Some(p.into()).filter(|p| !p.is_empty());
        self
    }
    pub fn hint(mut self, h: impl Into<String>) -> Self {
        self.hint = Some(h.into());
        self
    }
    pub fn alt(mut self, a: Act) -> Self {
        self.alt = Some(a);
        self
    }
    pub fn ctrl(mut self, a: Act) -> Self {
        self.ctrl = Some(a);
        self
    }
    /// A command row: Enter runs it here, Ctrl+Enter in a terminal, Shift+Enter detached.
    pub fn command(icon: RowIcon, title: impl Into<String>, subtitle: impl Into<String>, line: &str) -> Self {
        Self::new(icon, title, subtitle, Act::Run(line.to_string()))
            .alt(Act::RunDetached(line.to_string()))
            .ctrl(Act::RunInTerminal(line.to_string()))
    }
    /// The block of the calculator: its text is drawn from the panel's `calc_out`.
    pub fn answer() -> Self {
        Self { kind: RowKind::Answer, ..Self::new(RowIcon::Glyph(Icon::Calc), "", "", Act::Put(String::new())) }
    }
    /// The block of the command that was run: Enter runs it again.
    pub fn output(line: &str) -> Self {
        Self { kind: RowKind::Output, ..Self::command(RowIcon::Glyph(Icon::Terminal), line, "", line) }
    }
    pub fn section(mut self, s: &'static str) -> Self {
        self.section = Some(s);
        self
    }
}

pub fn mode_for_prefix(c: char) -> Option<LauncherMode> {
    [LauncherMode::Calc, LauncherMode::Files, LauncherMode::Run, LauncherMode::Emoji, LauncherMode::Web]
        .into_iter()
        .find(|m| m.prefix() == c)
}

pub fn mode_label(m: LauncherMode) -> &'static str {
    match m {
        LauncherMode::Calc => "calc",
        LauncherMode::Files => "files",
        LauncherMode::Run => "run",
        LauncherMode::Emoji => "emoji",
        LauncherMode::Web => "web",
    }
}

pub fn placeholder(m: Option<LauncherMode>) -> &'static str {
    match m {
        None => "Search apps and windows",
        Some(LauncherMode::Calc) => "Type a sum",
        Some(LauncherMode::Files) => "Search your files",
        Some(LauncherMode::Run) => "Run a command",
        Some(LauncherMode::Emoji) => "Search emoji",
        Some(LauncherMode::Web) => "Search the web",
    }
}

/// Merge matched char indices into byte ranges of `text`.
pub fn highlight_ranges(text: &str, indices: &[u32]) -> Vec<Range<usize>> {
    if indices.is_empty() {
        return Vec::new();
    }
    let mut bounds: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    bounds.push(text.len());
    let mut out: Vec<Range<usize>> = Vec::new();
    for &ix in indices {
        let ix = ix as usize;
        if ix + 1 >= bounds.len() {
            continue;
        }
        let (s, e) = (bounds[ix], bounds[ix + 1]);
        match out.last_mut() {
            Some(last) if last.end == s => last.end = e,
            _ => out.push(s..e),
        }
    }
    out
}

/// Char indices in `text` covered by the first occurrence of every (lower-case) token.
pub fn substring_indices(text: &str, tokens: &[String]) -> Vec<u32> {
    let hay: Vec<char> = text.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect();
    let mut out = Vec::new();
    for t in tokens {
        let needle: Vec<char> = t.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect();
        if needle.is_empty() || needle.len() > hay.len() {
            continue;
        }
        if let Some(start) = hay.windows(needle.len()).position(|w| w == needle.as_slice()) {
            out.extend((start..start + needle.len()).map(|i| i as u32));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// `6.8K`, `512B`, `1.2M`.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "K", "M", "G", "T"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes}B")
    } else if v < 10.0 {
        format!("{v:.1}{}", UNITS[u])
    } else {
        format!("{:.0}{}", v, UNITS[u])
    }
}

/// `now`, `15 min`, `1 h`, `4 d`, `3 mo`, `2 y`.
pub fn human_age(secs: u64) -> String {
    let (n, unit) = match secs {
        0..=59 => return "now".to_string(),
        60..=3599 => (secs / 60, "min"),
        3600..=86_399 => (secs / 3600, "h"),
        86_400..=2_591_999 => (secs / 86_400, "d"),
        2_592_000..=31_535_999 => (secs / 2_592_000, "mo"),
        _ => (secs / 31_536_000, "y"),
    };
    format!("{n} {unit}")
}

/// `now`, `2 h ago`.
pub fn ago(secs: u64) -> String {
    let age = human_age(secs);
    if age == "now" { age } else { format!("{age} ago") }
}

/// Does this command line need a shell (pipes, globs, expansion, `VAR=x cmd`, …)?
pub fn needs_shell(line: &str) -> bool {
    if line.chars().any(|c| "|&;<>()$`*?[]{}~#\n".contains(c)) {
        return true;
    }
    match shlex::split(line) {
        None => true,
        Some(argv) => argv.first().is_some_and(|a| {
            a.split_once('=').is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        }),
    }
}

/// argv to spawn for a typed command line: split without a shell when possible,
/// `<shell> -c <line>` when the line needs one.
pub fn plan_run(line: &str, shell: &str) -> Option<Vec<String>> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    if needs_shell(line) {
        return Some(vec![shell.to_string(), "-c".into(), line.to_string()]);
    }
    shlex::split(line).filter(|a| !a.is_empty())
}

/// argv that runs `line` in the terminal `prefix` and keeps its window open afterwards:
/// `kitty --hold sh -lc <line>`. The line is one argv element (no quoting involved).
pub fn terminal_run_argv(prefix: &[String], line: &str) -> Option<Vec<String>> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    Some(ashd_svc_apps::in_terminal_hold(prefix, &crate::runner::sh_argv(line)))
}

/// Does a query read as a command line rather than an application name: arguments, or
/// shell syntax?
pub fn looks_like_command(q: &str) -> bool {
    let q = q.trim();
    q.split_whitespace().nth(1).is_some() || needs_shell(q)
}

/// Does every word of the query stand in what the row shows, letter for letter?
fn reads_like(row: &Row, words: &[String]) -> bool {
    let text = format!("{} {}", row.title, row.subtitle).to_lowercase();
    words.iter().all(|w| text.contains(w.as_str()))
}

/// Does a command from the history contain every word of the query?
pub fn command_reads_like(command: &str, q: &str) -> bool {
    let command = command.to_lowercase();
    q.split_whitespace().all(|w| command.contains(&w.to_lowercase()))
}

/// Where the matching command from the history stands among the applications and windows found
/// (`rows`, best first). A command that contains the query stands right after the rows that show
/// it too, above everything that only has its letters scattered about or matches in what is not
/// shown; those keep their order. A command that matches loosely itself comes last, and so does
/// any command for one or two letters: they stand in nearly every line of the history.
pub fn place_command(rows: Vec<Row>, command: Row, q: &str) -> Vec<Row> {
    let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
    if q.trim().chars().count() < 3 || !command_reads_like(&command.title, q) {
        return rows.into_iter().chain([command]).collect();
    }
    let (alike, loose): (Vec<Row>, Vec<Row>) = rows.into_iter().partition(|r| reads_like(r, &words));
    alike.into_iter().chain([command]).chain(loose).collect()
}

/// Percent-encode a query for a URL component.
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub struct Engine {
    pub name: &'static str,
    /// `{}` is replaced with the encoded query.
    pub url: &'static str,
    /// `!g query` style key.
    pub key: &'static str,
}

pub const ENGINES: [Engine; 7] = [
    Engine { name: "DuckDuckGo", url: "https://duckduckgo.com/?q={}", key: "ddg" },
    Engine { name: "GitHub", url: "https://github.com/search?q={}", key: "gh" },
    Engine { name: "YouTube", url: "https://www.youtube.com/results?search_query={}", key: "yt" },
    Engine { name: "Wikipedia", url: "https://en.wikipedia.org/w/index.php?search={}", key: "w" },
    Engine { name: "crates.io", url: "https://crates.io/search?q={}", key: "cr" },
    Engine { name: "NixOS packages", url: "https://search.nixos.org/packages?query={}", key: "nix" },
    Engine { name: "Google", url: "https://www.google.com/search?q={}", key: "g" },
];

/// Where a web query can go.
#[derive(Clone, Debug, PartialEq)]
pub struct WebTarget {
    pub name: String,
    /// The key that picks the engine; none for the extra one of `$ASHD_SEARCH_URL`.
    pub key: Option<&'static str>,
    pub url: String,
    /// What is searched for: the query without the engine key.
    pub query: String,
}

/// Engines for a web query, with a leading engine key (`gh rust async`) moving that engine
/// to the front and stripped from the query. `custom` is an extra URL template (`$ASHD_SEARCH_URL`).
/// A key and a space with nothing after them (`gh `) name the engine for a query to come.
pub fn web_targets(query: &str, custom: Option<&str>) -> Vec<WebTarget> {
    let query = query.trim_start();
    let (key, rest) = match query.split_once(char::is_whitespace) {
        Some((k, r)) => (Some(k), r.trim()),
        None => (None, query),
    };
    let keyed = key.and_then(|k| ENGINES.iter().position(|e| e.key == k));
    let (q, first) = match keyed {
        Some(ix) => (rest, Some(ix)),
        None => (query.trim_end(), None),
    };
    let target = |name: &str, key, url: &str| WebTarget {
        name: name.to_string(),
        key,
        url: url.replace("{}", &url_encode(q)),
        query: q.to_string(),
    };
    let engine = |ix: usize| target(ENGINES[ix].name, Some(ENGINES[ix].key), ENGINES[ix].url);
    let mut out = Vec::with_capacity(ENGINES.len() + 1);
    // an engine named in the query comes before everything
    out.extend(first.map(engine));
    out.extend(custom.filter(|t| t.contains("{}")).map(|tpl| target("the web", None, tpl)));
    out.extend((0..ENGINES.len()).filter(|i| Some(*i) != first).map(engine));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_map_to_modes() {
        assert_eq!(mode_for_prefix('='), Some(LauncherMode::Calc));
        assert_eq!(mode_for_prefix('/'), Some(LauncherMode::Files));
        assert_eq!(mode_for_prefix('>'), Some(LauncherMode::Run));
        assert_eq!(mode_for_prefix(':'), Some(LauncherMode::Emoji));
        assert_eq!(mode_for_prefix('!'), Some(LauncherMode::Web));
        assert_eq!(mode_for_prefix('f'), None);
    }

    #[test]
    fn highlight_ranges_merge_and_respect_utf8() {
        assert_eq!(highlight_ranges("Firefox", &[0, 1, 2]), vec![0..3]);
        assert_eq!(highlight_ranges("Firefox", &[0, 2, 3]), vec![0..1, 2..4]);
        assert_eq!(highlight_ranges("é-fox", &[0, 1]), vec![0..3]);
        assert!(highlight_ranges("abc", &[7]).is_empty());
    }

    #[test]
    fn substring_indices_are_case_insensitive() {
        let t = |s: &str| s.to_string();
        assert_eq!(substring_indices("Config.KDL", &[t("conf"), t("kdl")]), vec![0, 1, 2, 3, 7, 8, 9]);
        assert!(substring_indices("a", &[t("zz")]).is_empty());
    }

    #[test]
    fn sizes_and_ages() {
        assert_eq!(human_size(512), "512B");
        assert_eq!(human_size(6_963), "6.8K");
        assert_eq!(human_size(1_468_006), "1.4M");
        assert_eq!(human_size(52_428_800), "50M");
        assert_eq!(human_age(5), "now");
        assert_eq!(human_age(900), "15 min");
        assert_eq!(human_age(3_700), "1 h");
        assert_eq!(human_age(4 * 86_400), "4 d");
        assert_eq!(ago(2 * 3_600), "2 h ago");
        assert_eq!(ago(3), "now");
        assert_eq!(human_age(40 * 86_400), "1 mo");
    }

    #[test]
    fn run_lines_split_or_use_the_shell() {
        assert_eq!(plan_run("firejail --list", "zsh"), Some(vec!["firejail".into(), "--list".into()]));
        assert_eq!(plan_run("echo 'a b' c", "zsh"), Some(vec!["echo".into(), "a b".into(), "c".into()]));
        assert_eq!(plan_run("ls | wc -l", "zsh"), Some(vec!["zsh".into(), "-c".into(), "ls | wc -l".into()]));
        assert_eq!(plan_run("FOO=1 env", "zsh"), Some(vec!["zsh".into(), "-c".into(), "FOO=1 env".into()]));
        assert_eq!(plan_run("echo \"open", "sh"), Some(vec!["sh".into(), "-c".into(), "echo \"open".into()]));
        assert_eq!(plan_run("  ", "sh"), None);
        assert!(!needs_shell("kitty --title=a=b"));
    }

    #[test]
    fn terminal_lines_stay_one_argument() {
        let kitty = vec!["kitty".to_string()];
        let nasty = "echo 'a b' \"c\" $HOME | wc -l";
        assert_eq!(
            terminal_run_argv(&kitty, &format!("  {nasty} \n")),
            Some(["kitty", "--hold", "sh", "-lc", nasty].map(String::from).to_vec())
        );
        assert_eq!(terminal_run_argv(&kitty, "   "), None);
    }

    #[test]
    fn commands_are_told_from_app_names() {
        assert!(looks_like_command("ls -la"));
        assert!(looks_like_command("ls|wc"));
        assert!(looks_like_command("FOO=1 env"));
        assert!(!looks_like_command("firefox"));
        assert!(!looks_like_command("  gparted "));
    }

    /// Tester T2: "echo" listed Discord, Xarchiver and Flameshot above `echo cargo-history`.
    #[test]
    fn a_command_with_the_query_in_it_beats_scattered_letters() {
        let app = |name: &str, sub: &str| Row::new(RowIcon::App(None), name, sub, Act::FocusWindow(0));
        let command = |line: &str| Row::command(RowIcon::Glyph(Icon::Terminal), line, "last run 2 h ago", line);
        let order = |rows: Vec<Row>, cmd: &str, q: &str| {
            place_command(rows, command(cmd), q).into_iter().map(|r| r.title).collect::<Vec<_>>()
        };
        let found = || vec![app("Discord", "All-in-one voice and text chat"), app("Xarchiver", "Archive manager"), app("Flameshot", "Screenshot tool")];
        assert_eq!(order(found(), "echo cargo-history", "echo"), ["echo cargo-history", "Discord", "Xarchiver", "Flameshot"]);
        // an application or a window that shows the query stays above it, also one that was
        // behind a loose match (board LauncherStates, "Results")
        let mut rows = found();
        rows.push(app("Echo Studio", "Audio editor"));
        rows.push(app("Terminal", "an echo of the past"));
        assert_eq!(order(rows, "echo cargo-history", "ECHO")[..3], ["Echo Studio", "Terminal", "echo cargo-history"]);
        // two letters say too little (board LauncherStates, "Results": "ca")
        assert_eq!(order(found(), "cargo nextest run", "ca").last().unwrap(), "cargo nextest run");
        // a command that only has the letters stays last; every word counts
        assert_eq!(order(found(), "cargo test --echo", "eco").last().unwrap(), "cargo test --echo");
        assert_eq!(order(found(), "echo cargo-history", "echo his")[0], "echo cargo-history");
        assert_eq!(order(found(), "echo cargo-history", "echo zz").last().unwrap(), "echo cargo-history");
    }

    #[test]
    fn command_rows_carry_three_actions() {
        let r = Row::command(RowIcon::Glyph(Icon::Terminal), "ls", "", "ls");
        assert_eq!(
            (r.primary, r.alt, r.ctrl),
            (Act::Run("ls".into()), Some(Act::RunDetached("ls".into())), Some(Act::RunInTerminal("ls".into())))
        );
    }

    #[test]
    fn web_targets_encode_and_honour_engine_keys() {
        let t = web_targets("rust async & await", None);
        assert_eq!(t[0].name, "DuckDuckGo");
        assert_eq!(t[0].url, "https://duckduckgo.com/?q=rust+async+%26+await");
        let t = web_targets("gh niri ipc", None);
        assert_eq!((t[0].name.as_str(), t[0].key, t[0].query.as_str()), ("GitHub", Some("gh"), "niri ipc"));
        assert_eq!(t.len(), ENGINES.len());
        // a lone word that happens to be a key is a query
        assert_eq!(web_targets("g", None)[0].name, "DuckDuckGo");
        let t = web_targets("x", Some("https://s.example/?q={}"));
        assert_eq!((t[0].url.as_str(), t[0].key), ("https://s.example/?q=x", None));
        // a key and a space: that engine, waiting for the query
        let t = web_targets("gh ", None);
        assert_eq!((t[0].name.as_str(), t[0].query.as_str()), ("GitHub", ""));
        assert_eq!(web_targets("rust ", None)[0].query, "rust");
        // a named engine wins over the custom one
        assert_eq!(web_targets("w prism", Some("https://s.example/?q={}"))[0].name, "Wikipedia");
    }

    /// Board LauncherStates: the order of the engines, with the real default first.
    #[test]
    fn engines_stand_in_the_order_of_the_board() {
        let keys: Vec<_> = ENGINES.iter().map(|e| e.key).collect();
        assert_eq!(keys, ["ddg", "gh", "yt", "w", "cr", "nix", "g"]);
    }

    /// Boards Launcher and LauncherStates: where the node stands under the field.
    #[test]
    fn the_thread_ends_on_the_selected_row() {
        use RowKind::*;
        let start: Vec<_> = (0..8).map(|i| (Line, i == 0 || i == 5)).collect();
        assert_eq!(thread_to(start.clone(), 0), 60.0);
        assert_eq!(thread_to(start.clone(), 4), 60.0 + 4.0 * 44.0);
        assert_eq!(thread_to(start.clone(), 5), 60.0 + 5.0 * 44.0 + 30.0, "under the second caption");
        assert_eq!(thread_to([(Line, false), (Line, false)], 0), 30.0);
        assert_eq!(thread_to([(Answer, false), (Line, true)], 0), 74.0);
        assert_eq!(thread_to([(Answer, false), (Line, true)], 1), 8.0 + 96.0 + 30.0 + 22.0);
        assert_eq!(thread_to([(Output, false), (Line, true)], 0), 32.0);
        assert_eq!(thread_to(start, 8), 0.0, "nothing selected on screen, no light");
    }
}
