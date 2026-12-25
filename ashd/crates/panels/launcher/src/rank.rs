//! The order of the results: applications and windows, and where a command from the history
//! stands among them. No GPUI.
//!
//! Enter on a query that names an application opens it: what the query *names* comes before
//! everything it merely resembles, however often that is launched and however well a command
//! matches.

use nucleo_matcher::{
    Matcher, Utf32Str,
    pattern::{CaseMatching, Normalization, Pattern},
};
use ashd_svc_apps::{App, search};

use crate::model::Row;

/// How the query stands to an application or a window, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    /// The whole name of an application.
    WholeName,
    /// The beginning of its name or of a word in it (also of its id or its program: `nvim`).
    AppName,
    /// The same of a window: its title, or the name of its application.
    WindowName,
    /// The letters are there, in order.
    Letters,
}

impl Rank {
    pub fn named(self) -> bool {
        self != Self::Letters
    }
}

/// Letters and digits, lower case: `Proton VPN` and `proton-vpn` are `protonvpn`.
fn squash(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The rest of `name` from every beginning of a word in it, squashed. A capital after a small
/// letter begins a word too (`YouTube`).
fn from_word_starts(name: &str) -> Vec<String> {
    let mut before = None::<char>;
    let mut starts = Vec::new();
    for (at, c) in name.char_indices() {
        let begins = match before {
            Some(b) if b.is_alphanumeric() => b.is_lowercase() && c.is_uppercase(),
            _ => true,
        };
        if begins && c.is_alphanumeric() {
            starts.push(squash(&name[at..]));
        }
        before = Some(c);
    }
    starts
}

/// Is the query the beginning of `name` or of a word in it, case, spaces and punctuation aside,
/// or is every word of the query one, in any order?
pub fn names(q: &str, name: &str) -> bool {
    let starts = from_word_starts(name);
    let begins = |part: &str| starts.iter().any(|s| s.starts_with(part));
    let whole = squash(q);
    if whole.is_empty() {
        return false;
    }
    begins(&whole) || q.split_whitespace().map(squash).filter(|w| !w.is_empty()).all(|w| begins(&w))
}

pub fn rank_app(q: &str, app: &App) -> Rank {
    let program = app.exec.first().and_then(|e| e.rsplit('/').next()).unwrap_or_default();
    if !squash(q).is_empty() && squash(q) == squash(&app.name) {
        Rank::WholeName
    } else if [app.name.as_str(), &app.id, program].iter().any(|n| names(q, n)) {
        Rank::AppName
    } else {
        Rank::Letters
    }
}

fn rank_window(q: &str, w: &WindowName) -> Rank {
    if [w.title, w.app_name, w.app_id].iter().any(|n| names(q, n)) { Rank::WindowName } else { Rank::Letters }
}

/// What a window is called.
#[derive(Clone, Copy, Debug)]
pub struct WindowName<'a> {
    pub title: &'a str,
    /// Empty when no application is known for it.
    pub app_name: &'a str,
    pub app_id: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Index into the applications.
    App(usize),
    /// Index into the windows.
    Window(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub what: What,
    pub rank: Rank,
    score: u32,
    /// Matched characters of the application's name or the window's title.
    pub matched: Vec<u32>,
}

/// Matched characters of `text`, in order.
pub fn matched(pattern: &Pattern, text: &str, matcher: &mut Matcher) -> Vec<u32> {
    let (mut buf, mut idx) = (Vec::new(), Vec::new());
    if pattern.indices(Utf32Str::new(text, &mut buf), matcher, &mut idx).is_none() {
        return Vec::new();
    }
    idx.sort_unstable();
    idx.dedup();
    idx
}

pub fn pattern(q: &str) -> Pattern {
    Pattern::parse(q.trim(), CaseMatching::Ignore, Normalization::Smart)
}

/// The applications and windows a query finds, best first. Every application is looked at, so
/// that one the query names is not crowded out by the ones launched every day.
pub fn find(apps: &[App], windows: &[WindowName], q: &str, matcher: &mut Matcher) -> Vec<Found> {
    // lower case: the search would take a capital in the query literally ("Zenbrowser")
    let mut found: Vec<Found> = search(apps, &q.to_lowercase(), apps.len())
        .into_iter()
        .map(|m| Found { what: What::App(m.index), rank: rank_app(q, &apps[m.index]), score: m.score, matched: m.name_indices })
        .collect();
    let pattern = pattern(q);
    let mut buf = Vec::new();
    for (i, w) in windows.iter().enumerate() {
        let hay = format!("{} {}", w.title, w.app_id);
        if let Some(score) = pattern.score(Utf32Str::new(&hay, &mut buf), matcher) {
            let matched = matched(&pattern, w.title, matcher);
            found.push(Found { what: What::Window(i), rank: rank_window(q, w), score: score * 7 / 10, matched });
        }
    }
    found.sort_by_key(|f| (f.rank, std::cmp::Reverse(f.score)));
    found
}

/// Does a command contain every word of the query?
pub fn command_reads_like(command: &str, q: &str) -> bool {
    let command = command.to_lowercase();
    q.split_whitespace().all(|w| command.contains(&w.to_lowercase()))
}

/// The command of the history (newest first) that matches the query best: one that contains it
/// before one that only has its letters, then by how well it matches, then the last one run.
pub fn best_command<'a>(history: &'a [(String, u64)], q: &str, matcher: &mut Matcher) -> Option<&'a (String, u64)> {
    let pattern = pattern(q);
    let mut buf = Vec::new();
    history
        .iter()
        // of equals `max_by_key` takes the last, which is the newest here
        .rev()
        .filter_map(|c| Some((c, pattern.score(Utf32Str::new(&c.0, &mut buf), matcher)?)))
        .max_by_key(|(c, score)| (command_reads_like(&c.0, q), *score))
        .map(|(c, _)| c)
}

/// Put the matching command from the history among the applications and windows found (`rows`,
/// best first). It never stands above one the query names, nor above one that shows the query in
/// its line. Above the rest, which only has the letters, it stands when it contains the query
/// itself; for one or two letters it does not, they are in nearly every line of the history.
pub fn place_command(rows: Vec<Row>, command: Row, q: &str) -> Vec<Row> {
    if q.trim().chars().count() < 3 || !command_reads_like(&command.title, q) {
        return rows.into_iter().chain([command]).collect();
    }
    let shows = |r: &Row| command_reads_like(&format!("{} {}", r.title, r.subtitle), q);
    let (above, below): (Vec<Row>, Vec<Row>) = rows.into_iter().partition(|r| r.named || shows(r));
    above.into_iter().chain([command]).chain(below).collect()
}

#[cfg(test)]
mod tests {
    use ashd_ui::Icon;

    use super::*;
    use crate::model::{Act, RowIcon};

    fn app(name: &str, generic: &str, id: &str, exec: &str, launches: u32) -> App {
        App {
            id: id.into(),
            name: name.into(),
            generic_name: Some(generic.into()),
            exec: vec![exec.into()],
            launch_count: launches as _,
            ..Default::default()
        }
    }

    /// The applications of the testers' desktop, with junk that is launched every day.
    fn apps() -> Vec<App> {
        vec![
            app("Discord", "All-in-one cross-platform voice and text chat for gamers", "discord", "Discord", 150),
            app("Volume Control", "Volume Control", "pavucontrol", "pavucontrol", 200),
            app("Xarchiver", "Archive manager", "xarchiver", "xarchiver", 90),
            app("Flameshot", "Screenshot tool", "org.flameshot.Flameshot", "flameshot", 90),
            app("Proton VPN", "Proton VPN GUI client", "proton.vpn.app.gtk", "protonvpn-app", 0),
            app("Zen Browser", "Web Browser", "zen-twilight", "zen-twilight", 0),
            app("Neovim wrapper", "Text Editor", "nvim", "nvim", 0),
        ]
    }

    /// The titles of the list for `q`, with `history` as the command found.
    fn list(apps: &[App], windows: &[WindowName], q: &str, history: &str) -> Vec<String> {
        let mut m = crate::emoji::matcher();
        let row = |f: Found| {
            let (title, sub) = match f.what {
                What::App(i) => (apps[i].name.clone(), apps[i].generic_name.clone().unwrap_or_default()),
                What::Window(i) => (windows[i].title.to_string(), windows[i].app_name.to_string()),
            };
            Row::new(RowIcon::App(None), title, sub, Act::FocusWindow(0)).named(f.rank.named())
        };
        let rows = find(apps, windows, q, &mut m).into_iter().map(row).collect();
        let command = Row::command(RowIcon::Glyph(Icon::Terminal), history, "last run 2 h ago", history);
        place_command(rows, command, q).into_iter().map(|r| r.title).collect()
    }

    /// Re-test of T2: Enter ran the command instead of opening the application.
    #[test]
    fn a_query_that_names_an_application_opens_it() {
        for (q, history, first) in [
            ("protonvpn", "echo protonvpn status", "Proton VPN"),
            ("zenbrowser", "echo zenbrowser", "Zen Browser"),
            ("nvim", "echo nvim notes", "Neovim wrapper"),
            // case, spaces, the start of a word, words in another order
            ("PROTONVPN", "echo protonvpn status", "Proton VPN"),
            ("Zenbrowser", "zenbrowser", "Zen Browser"),
            ("proton vpn", "proton vpn up", "Proton VPN"),
            ("vpn", "vpn up", "Proton VPN"),
            ("control volume", "control volume", "Volume Control"),
            ("ze", "ze", "Zen Browser"),
        ] {
            let list = list(&apps(), &[], q, history);
            assert_eq!(list[0], first, "{q}: {list:?}");
            assert!(list.contains(&history.to_string()));
        }
    }

    /// Tester T2, item 19: "echo" listed Discord and others above `echo cargo-history`.
    #[test]
    fn a_command_beats_scattered_letters_when_nothing_has_the_name() {
        let found = list(&apps(), &[], "echo", "echo cargo-history");
        assert_eq!(found[0], "echo cargo-history", "{found:?}");
        // nothing but the command matches
        assert_eq!(list(&apps(), &[], "qwzx", "qwzx --all"), ["qwzx --all"]);
        // only its letters match too: it does not go up
        let loose = list(&apps(), &[], "dscrd", "docker-scan --core --d");
        assert_eq!(loose[0], "Discord");
        // one or two letters say too little (board LauncherStates, "Results")
        assert_eq!(list(&apps(), &[], "ec", "echo cargo-history").last().unwrap(), "echo cargo-history");
    }

    #[test]
    fn the_better_of_two_commands_wins_then_the_newer() {
        let history: Vec<(String, u64)> =
            [("env check on hosts", 9), ("cat old-echoes", 8), ("echo two", 7), ("echo one", 6)].map(|(c, t)| (c.to_string(), t)).into();
        let mut m = crate::emoji::matcher();
        let mut best = |q: &str| best_command(&history, q, &mut m).map(|c| c.0.as_str());
        assert_eq!(best("echo"), Some("echo two"));
        assert_eq!(best("one"), Some("echo one"));
        assert_eq!(best("zzz"), None);
    }

    #[test]
    fn a_window_with_the_name_stays_above_the_command() {
        let win = |title| WindowName { title, app_name: "kitty", app_id: "kitty" };
        let windows = [win("notes"), win("echo chamber")];
        assert_eq!(list(&apps(), &windows, "echo", "echo cargo-history")[..2], ["echo chamber", "echo cargo-history"]);
        // the application before its windows
        let zen = [WindowName { title: "Zen Browser", app_name: "Zen Browser", app_id: "zen-twilight" }];
        let mut m = crate::emoji::matcher();
        let found = find(&apps(), &zen, "zen", &mut m);
        assert_eq!(found[..2].iter().map(|f| f.what.clone()).collect::<Vec<_>>(), [What::App(5), What::Window(0)]);
    }

    #[test]
    fn the_whole_name_beats_a_longer_one_launched_more() {
        let mail = [app("Mailspring", "", "mailspring", "mailspring", 200), app("Mail", "", "mail", "mail", 0)];
        assert_eq!(list(&mail, &[], "mail", "mail x")[..2], ["Mail", "Mailspring"]);
    }

    #[test]
    fn names_are_compared_by_their_words() {
        assert!(names("tube", "YouTube") && names("youtube", "YouTube") && names("you tube", "YouTube"));
        assert!(names("flame", "org.flameshot.Flameshot"));
        assert!(!names("roton", "Proton VPN"), "the middle of a word is not a name");
        assert!(!names("prtn", "Proton VPN"));
        assert!(!names("", "Proton VPN") && !names("--", "Proton VPN"));
    }
}
