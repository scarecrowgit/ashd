//! The data side of the cheatsheet: `keybinds.json` → sections of rows, keycaps, the instant
//! filter and the column distribution. No GPUI.
//!
//! The file is what `modules/desktop/niri/binds.nix` renders to `/etc/ashd/keybinds.json`:
//! a list of `{keys, niri, title, group, action}`. `keys` is already in display form
//! (`Super+Shift+3`); `Mod` is mapped to `Super` anyway for hand-written files.

use std::{
    ops::Range,
    path::{Path, PathBuf},
};

use serde::Deserialize;

/// One entry of `keybinds.json`.
#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Bind {
    pub keys: String,
    pub title: String,
    pub group: String,
    /// The niri bind spelling (`Mod+Shift+3`); unused by the view, kept for the filter.
    #[serde(default)]
    pub niri: String,
    #[serde(default)]
    pub action: String,
}

/// Why the file could not be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// No file at the path (the NixOS option `ashd.shell.enable` is off, or a dev machine).
    Missing,
    /// Unreadable or not the expected JSON.
    Invalid(String),
}

/// `$ASHD_KEYBINDS`, else `<etc>/keybinds.json` (`/etc/ashd`, or `$ASHD_ETC_DIR`).
pub fn keybinds_path() -> PathBuf {
    match std::env::var_os("ASHD_KEYBINDS").filter(|p| !p.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => ashd_tokens::state::etc_dir().join("keybinds.json"),
    }
}

pub fn parse(json: &str) -> Result<Vec<Bind>, serde_json::Error> {
    serde_json::from_str(json)
}

/// Read and parse `path`. Blocking: call it from a background task.
pub fn load(path: &Path) -> Result<Vec<Bind>, LoadError> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text).map_err(|e| LoadError::Invalid(e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(LoadError::Missing),
        Err(e) => Err(LoadError::Invalid(e.to_string())),
    }
}

// ── keycaps ─────────────────────────────────────────────────────────────────

/// The keycap text of one key name of a niri bind (`Left` → `←`, `Mod` → `Super`).
pub fn key_label(key: &str) -> String {
    let lower = key.to_ascii_lowercase();
    let fixed = match lower.as_str() {
        "mod" | "super" | "win" | "logo" | "meta" | "mod4" => "Super",
        "ctrl" | "control" => "Ctrl",
        "shift" => "Shift",
        "alt" | "mod1" => "Alt",
        "iso_level3_shift" | "mod5" => "AltGr",
        "left" => "←",
        "right" => "→",
        "up" => "↑",
        "down" => "↓",
        "return" | "enter" => "Return",
        "escape" | "esc" => "Escape",
        "space" => "Space",
        "tab" => "Tab",
        "backspace" => "⌫",
        "delete" => "Del",
        "home" => "Home",
        "end" => "End",
        "page_up" | "pageup" | "prior" => "PgUp",
        "page_down" | "pagedown" | "next" => "PgDn",
        "print" => "Print",
        "slash" => "/",
        "backslash" => "\\",
        "comma" => ",",
        "period" => ".",
        "minus" => "−",
        // Super+= is the "+" of a zoom: nobody holds Shift for it
        "equal" => "+",
        "plus" => "+",
        "semicolon" => ";",
        "apostrophe" => "'",
        "grave" => "`",
        "bracketleft" => "[",
        "bracketright" => "]",
        "xf86audioraisevolume" => "Vol +",
        "xf86audiolowervolume" => "Vol −",
        "xf86audiomute" => "Mute",
        "xf86audiomicmute" => "Mic mute",
        "xf86monbrightnessup" => "Bright +",
        "xf86monbrightnessdown" => "Bright −",
        "xf86audiostop" => "Stop",
        "xf86audioplay" => "Play",
        "xf86audionext" => "Next",
        "xf86audioprev" => "Prev",
        "wheelscrollup" => "Wheel ↑",
        "wheelscrolldown" => "Wheel ↓",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.to_string();
    }
    if let Some(rest) = lower.strip_prefix("xf86") {
        return rest.to_string();
    }
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        // A single letter is drawn as the capital on the keycap.
        (Some(c), None) => c.to_uppercase().collect(),
        _ => key.to_string(),
    }
}

/// One key combination, drawn as one keycap. `Super` is not in it: the header says that it goes
/// with every key of the sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cap {
    pub text: String,
    /// Works without Super, against what the header says: marked in the sheet.
    pub alone: bool,
}

/// `Super+Shift+3` → `Shift+3`.
pub fn cap(keys: &str) -> Cap {
    let parts: Vec<&str> = keys.split('+').map(str::trim).filter(|k| !k.is_empty()).collect();
    let labels: Vec<String> = parts.iter().map(|k| key_label(k)).collect();
    let held = labels.iter().any(|l| l == "Super");
    let rest: Vec<&str> = labels.iter().map(String::as_str).filter(|l| *l != "Super").collect();
    Cap {
        // Super by itself
        text: if rest.is_empty() { labels.join("+") } else { rest.join("+") },
        alone: !held && !labels.is_empty(),
    }
}

/// Two keys that undo each other and what they are called together.
const PAIRS: [(&str, &str, &str); 7] = [
    ("left", "right", "← →"),
    ("up", "down", "↑ ↓"),
    ("bracketleft", "bracketright", "[ ]"),
    ("equal", "minus", "+ −"),
    ("wheelscrollup", "wheelscrolldown", "Wheel ↑ ↓"),
    ("xf86audioraisevolume", "xf86audiolowervolume", "Vol + −"),
    ("xf86monbrightnessup", "xf86monbrightnessdown", "Bright + −"),
];

/// The keycap for two binds with the same modifiers and opposite keys: `Shift+← →`.
fn pair_cap(a: &str, b: &str) -> Option<Cap> {
    let split = |k: &str| k.rsplit_once('+').map_or((String::new(), k.to_lowercase()), |(m, k)| (format!("{m}+"), k.to_lowercase()));
    let ((mods_a, key_a), (mods_b, key_b)) = (split(a), split(b));
    let (_, _, text) = PAIRS.iter().find(|(x, y, _)| *x == key_a && *y == key_b)?;
    (mods_a == mods_b).then(|| {
        let one = cap(a);
        let label = key_label(&key_a);
        Cap { text: format!("{}{text}", one.text.strip_suffix(label.as_str()).unwrap_or_default()), ..one }
    })
}

/// `Focus column left` + `Focus column right` → `Focus column left or right`: what differs is
/// one word. `Next track` + `Previous track` → `Next or previous track`.
fn pair_title(a: &str, b: &str) -> Option<String> {
    let (x, y): (Vec<&str>, Vec<&str>) = (a.split_whitespace().collect(), b.split_whitespace().collect());
    let differ: Vec<usize> = (0..x.len()).filter(|&i| y.get(i) != Some(&x[i])).collect();
    let &[at] = differ.as_slice() else { return None };
    (x.len() == y.len()).then(|| {
        let mut words: Vec<String> = x.iter().map(|w| w.to_string()).collect();
        words[at] = format!("{} or {}", x[at], y[at].to_lowercase());
        words.join(" ")
    })
}

// ── sections ──────────────────────────────────────────────────────────────────

/// What a row does in each workspace mode. The sheet has no mode switcher: one row has to
/// say what the key does in the strip and on the canvas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Modes {
    /// The same in both modes (every plain niri action).
    Both,
    /// Only meaningful on a canvas workspace (`canvas-*` actions): drawn with a `canvas` tag.
    Canvas,
    /// `if-canvas { canvas-…; strip-action; }`: two lines, one per mode.
    Split { canvas: String, strip: String },
}

/// One row of a section: a title and one or more key combinations (`Super+H` and `Super+M`
/// for the same action share a row).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The label; for [`Modes::Split`] rows the canvas half of it.
    pub title: String,
    pub caps: Vec<Cap>,
    pub modes: Modes,
    /// Lower-case text the filter matches: the full title, the group, the raw key names and the
    /// keycaps.
    haystack: String,
}

impl Row {
    fn new(title: String, group: &str, raw_keys: &[String], caps: Vec<Cap>, action: &str) -> Self {
        let mut haystack = format!("{} {}", title.to_lowercase(), group.to_lowercase());
        let raw = raw_keys.iter().map(|k| k.to_lowercase().replace("mod+", "super+"));
        for text in raw.chain(caps.iter().map(|c| c.text.to_lowercase())) {
            haystack.push(' ');
            haystack.push_str(&text);
        }
        let (title, modes) = classify(&title, action);
        Row { title, caps, modes, haystack }
    }

    /// This row and the one of the opposite key as one: `← →`, "Focus column left or right".
    fn paired(&self, raw: &[String], other: &Row, other_raw: &[String]) -> Option<Row> {
        let ([a], [b]) = (raw, other_raw) else { return None };
        let cap = pair_cap(a, b)?;
        let (title, modes) = match (&self.modes, &other.modes) {
            (Modes::Split { canvas, strip }, Modes::Split { canvas: canvas2, strip: strip2 }) => {
                let canvas = pair_title(canvas, canvas2)?;
                (canvas.clone(), Modes::Split { canvas, strip: pair_title(strip, strip2)? })
            }
            (x, y) if x == y => (pair_title(&self.title, &other.title)?, x.clone()),
            _ => return None,
        };
        let haystack = format!("{} {} {}", self.haystack, other.haystack, cap.text.to_lowercase());
        Some(Row { title, caps: vec![cap], modes, haystack })
    }

    /// About how high the row is in a column of `width`, for balancing the columns (the text
    /// wraps, the caps do not).
    pub fn height(&self, width: f32) -> f32 {
        let caps: f32 = self.caps.iter().map(|c| c.text.chars().count() as f32 * MONO_CHAR + 14.0 + CAP_GAP).sum();
        let lines = |text: &str, tag: f32| (text.chars().count() as f32 * SANS_CHAR / (width - caps - ROW_GAP - tag).max(40.0)).ceil().max(1.0);
        let text = match &self.modes {
            Modes::Split { canvas, strip } => (lines(canvas, TAG_W) + lines(strip, TAG_W)) * TEXT_LINE + SPLIT_GAP,
            _ => lines(&self.title, 0.0) * TEXT_LINE,
        };
        (text + 2.0 * ROW_PAD).max(ROW_H)
    }

    /// Does every word of the query occur in the title, the group or the keys?
    pub fn matches(&self, words: &[String]) -> bool {
        words.iter().all(|w| self.haystack.contains(w.as_str()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub name: String,
    pub rows: Vec<Row>,
}

impl Section {
    /// No key of the group needs Super (the media keys): said once, next to its name.
    pub fn alone(&self) -> bool {
        self.rows.iter().flat_map(|r| &r.caps).all(|c| c.alone)
    }
}

/// `Zoom in (strip: wider column)` → (`Zoom in`, `Wider column`).
fn split_title(title: &str) -> Option<(String, String)> {
    let inner = title.trim_end().strip_suffix(')')?;
    let at = inner.rfind("(strip:")?;
    let canvas = inner[..at].trim();
    let strip = inner[at + "(strip:".len()..].trim();
    (!canvas.is_empty() && !strip.is_empty()).then(|| (canvas.to_string(), upper_first(strip)))
}

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// A niri action as a sentence: `focus-column-left` → `Focus column left`,
/// `set-column-width "+10%"` → `Set column width +10%`.
fn humanize(statement: &str) -> String {
    upper_first(&statement.replace('-', " ").replace('"', ""))
}

/// The statements of an action: the body of `if-canvas { a; b; }` (or the action itself),
/// and whether it was guarded.
fn statements(action: &str) -> (bool, Vec<&str>) {
    let a = action.trim();
    let (guarded, body) = match a.strip_prefix("if-canvas") {
        Some(rest) => (true, rest.trim().trim_start_matches('{').trim_end_matches('}')),
        None => (false, a),
    };
    (guarded, body.split(';').map(str::trim).filter(|s| !s.is_empty()).collect())
}

fn is_canvas_statement(s: &str) -> bool {
    s.starts_with("canvas-") || s == "toggle-window-pinned"
}

/// The label and mode meaning of a row from its title and niri action.
pub(crate) fn classify(title: &str, action: &str) -> (String, Modes) {
    let (guarded, stmts) = statements(action);
    let strip_side: Vec<&&str> = stmts.iter().filter(|s| !is_canvas_statement(s)).collect();
    if guarded && !strip_side.is_empty() {
        return match split_title(title) {
            Some((canvas, strip)) => (canvas.clone(), Modes::Split { canvas, strip }),
            None => (title.to_string(), Modes::Split { canvas: title.to_string(), strip: humanize(strip_side[0]) }),
        };
    }
    if !stmts.is_empty() && strip_side.is_empty() {
        return (title.to_string(), Modes::Canvas);
    }
    // A title that spells out both modes without a guarded action (hand-written files).
    match split_title(title) {
        Some((canvas, strip)) => (canvas.clone(), Modes::Split { canvas, strip }),
        None => (title.to_string(), Modes::Both),
    }
}

/// A numbered series: `Mod+1`..`Mod+9` titled `Workspace 1`..`Workspace 9`.
struct Series {
    title_template: String,
    key_prefix: String,
    digits: Vec<u32>,
    raw: Vec<String>,
    /// Position of the first member in the group (the series row takes its place).
    first: usize,
}

/// Split `Mod+Ctrl+5` into (`Mod+Ctrl+`, 5) when the last key is a single digit.
pub(crate) fn digit_key(keys: &str) -> Option<(String, u32)> {
    let (prefix, last) = keys.rsplit_once('+').map_or(("", keys), |(p, l)| (p, l));
    let mut chars = last.chars();
    let d = chars.next()?.to_digit(10)?;
    chars.next().is_none().then(|| (if prefix.is_empty() { String::new() } else { format!("{prefix}+") }, d))
}

pub(crate) fn title_template(title: &str, digit: u32) -> Option<String> {
    let d = char::from_digit(digit, 10)?;
    (title.matches(d).count() == 1).then(|| title.replace(d, "N"))
}

fn group_rows(group: &str, binds: &[&Bind]) -> Vec<Row> {
    // Pass 1: numbered series (three or more members with one digit title/keys template).
    let mut series: Vec<Series> = Vec::new();
    let mut slot: Vec<Option<usize>> = vec![None; binds.len()];
    for (ix, b) in binds.iter().enumerate() {
        let Some((prefix, d)) = digit_key(&b.keys) else { continue };
        let Some(template) = title_template(&b.title, d) else { continue };
        let at = match series.iter().position(|s| s.title_template == template && s.key_prefix == prefix) {
            Some(at) => at,
            None => {
                series.push(Series {
                    title_template: template,
                    key_prefix: prefix,
                    digits: Vec::new(),
                    raw: Vec::new(),
                    first: ix,
                });
                series.len() - 1
            }
        };
        series[at].digits.push(d);
        series[at].raw.push(b.keys.clone());
        slot[ix] = Some(at);
    }
    let is_series = |at: usize| series[at].digits.len() >= 3;

    // Pass 2: rows in file order; same-title binds share a row.
    let mut rows: Vec<(String, Vec<String>)> = Vec::new(); // (title, raw keys)
    let mut series_rows: Vec<(usize, usize)> = Vec::new(); // (row index, series)
    for (ix, b) in binds.iter().enumerate() {
        match slot[ix] {
            Some(at) if is_series(at) => {
                if series[at].first == ix {
                    series_rows.push((rows.len(), at));
                    rows.push((series[at].title_template.clone(), Vec::new()));
                }
            }
            _ => match rows.iter_mut().find(|(t, _)| t.eq_ignore_ascii_case(&b.title)) {
                Some((_, keys)) => keys.push(b.keys.clone()),
                None => rows.push((b.title.clone(), vec![b.keys.clone()])),
            },
        }
    }
    // The niri action of a row: that of its first bind (same-title binds share it).
    let action_of = |raw: &[String]| {
        raw.first().and_then(|k| binds.iter().find(|b| &b.keys == k)).map_or("", |b| b.action.as_str()).to_string()
    };
    let rows: Vec<(Row, Vec<String>)> = rows
        .into_iter()
        .enumerate()
        .map(|(ix, (title, raw))| match series_rows.iter().find(|(r, _)| *r == ix) {
            Some(&(_, at)) => {
                let s = &series[at];
                let (lo, hi) = (s.digits.iter().min().copied().unwrap_or(1), s.digits.iter().max().copied().unwrap_or(9));
                let first = cap(&s.raw[0]);
                let held = first.text.trim_end_matches(|c: char| c.is_ascii_digit());
                let series_cap = Cap { text: format!("{held}{lo}–{hi}"), ..first };
                (Row::new(title, group, &s.raw, vec![series_cap], &action_of(&s.raw)), s.raw.clone())
            }
            None => {
                let caps = raw.iter().map(|k| cap(k)).collect();
                (Row::new(title, group, &raw, caps, &action_of(&raw)), raw)
            }
        })
        .collect();

    // Pass 3: two keys that undo each other share a row.
    let mut out: Vec<Row> = Vec::new();
    let mut taken = vec![false; rows.len()];
    for (ix, (row, raw)) in rows.iter().enumerate() {
        if taken[ix] {
            continue;
        }
        let pair = (ix + 1..rows.len()).filter(|&j| !taken[j]).find_map(|j| Some((j, row.paired(raw, &rows[j].0, &rows[j].1)?)));
        out.push(match pair {
            Some((j, pair)) => {
                taken[j] = true;
                pair
            }
            None => row.clone(),
        });
    }
    out
}

/// Group `binds` by `group` (first-appearance order), collapse digit series, same-title binds
/// and opposite keys.
pub fn sections(binds: &[Bind]) -> Vec<Section> {
    let mut names: Vec<&str> = Vec::new();
    for b in binds {
        if !names.contains(&b.group.as_str()) {
            names.push(&b.group);
        }
    }
    names
        .into_iter()
        .map(|name| {
            let members: Vec<&Bind> = binds.iter().filter(|b| b.group == name).collect();
            Section { name: name.to_string(), rows: group_rows(name, &members) }
        })
        .collect()
}

// ── filter ────────────────────────────────────────────────────────────────────

/// The words of a query, lower-case; `mod` is spelled `super` in the haystack.
pub fn words(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(|w| {
            let w = w.to_lowercase();
            if w == "mod" { "super".to_string() } else { w.replace("mod+", "super+") }
        })
        .collect()
}

/// Where the first word that occurs in `text` does (a byte range), to be underlined.
pub fn hit(text: &str, words: &[String]) -> Option<Range<usize>> {
    let lower = text.to_lowercase();
    // positions carry over only while lower-casing keeps the lengths
    (lower.len() == text.len()).then_some(())?;
    let range = words.iter().find_map(|w| lower.find(w.as_str()).map(|at| at..at + w.len()))?;
    (text.is_char_boundary(range.start) && text.is_char_boundary(range.end)).then_some(range)
}

// ── layout ────────────────────────────────────────────────────────────────────

/// A row is 30 px high at least (`.s-cheat .row`).
pub const ROW_H: f32 = 30.0;
/// Above and below the text of a row that wraps.
pub const ROW_PAD: f32 = 4.0;
/// Between the text and the keys; between two keycaps.
pub const ROW_GAP: f32 = 12.0;
pub const CAP_GAP: f32 = 4.0;
/// Text 13/18.
const TEXT_LINE: f32 = 18.0;
/// The tag of a mode with its gap; between the two lines of a split row.
pub const TAG_W: f32 = 62.0;
pub const SPLIT_GAP: f32 = 4.0;
/// Space above a group; its name (15.5) and the 6 px under it.
pub const GROUP_TOP: f32 = 20.0;
const GROUP_NAME_H: f32 = 21.5;
/// Average advance of a character: sans 13, mono 11.
const SANS_CHAR: f32 = 6.6;
const MONO_CHAR: f32 = 6.6;

/// Approximate height of a section in a column of `width`.
pub fn section_height(section: &Section, width: f32) -> f32 {
    GROUP_TOP + GROUP_NAME_H + section.rows.iter().map(|r| r.height(width)).sum::<f32>()
}

/// Groups in their order, top to bottom and then the next column, none of them torn apart: the
/// columns as even as that allows (CSS `columns` with `break-inside: avoid`). Returns the
/// section indices of every column.
pub fn columns_in_order(heights: &[f32], columns: usize) -> Vec<Vec<usize>> {
    let columns = columns.max(1);
    let fill = |limit: f32| {
        let mut cols: Vec<Vec<usize>> = vec![Vec::new()];
        let mut used = 0.0;
        for (ix, &h) in heights.iter().enumerate() {
            if used + h > limit + 0.01 && cols.last().is_some_and(|c| !c.is_empty()) {
                cols.push(Vec::new());
                used = 0.0;
            }
            used += h;
            cols.last_mut().expect("one column at least").push(ix);
        }
        cols
    };
    // The best height is the height of some run of groups.
    let mut limits: Vec<f32> = (0..heights.len())
        .flat_map(|from| {
            heights[from..].iter().scan(0.0, |sum, h| {
                *sum += h;
                Some(*sum)
            })
        })
        .collect();
    limits.sort_by(f32::total_cmp);
    let tallest = heights.iter().copied().fold(0.0, f32::max);
    let best = limits.into_iter().filter(|&l| l >= tallest).map(fill).find(|cols| cols.len() <= columns);
    let mut cols = best.unwrap_or_default();
    cols.resize(columns, Vec::new());
    cols
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bind(group: &str, keys: &str, title: &str) -> Bind {
        Bind { keys: keys.into(), title: title.into(), group: group.into(), niri: String::new(), action: String::new() }
    }

    /// Board Cheatsheet: one keycap per combination, Super left out.
    #[test]
    fn a_combination_is_one_keycap() {
        let text = |k: &str| cap(k).text;
        assert_eq!(text("Super+Shift+3"), "Shift+3");
        assert_eq!(text("Mod+Ctrl+Up"), "Ctrl+↑");
        assert_eq!(text("Super+Return"), "Return");
        assert_eq!(text("Super+Slash"), "/");
        assert_eq!(text("Super+BracketLeft"), "[");
        assert_eq!(text("Super+Alt+Escape"), "Alt+Escape");
        assert_eq!(text("Super+Equal"), "+");
        assert_eq!(text("Super+q"), "Q");
        assert_eq!(text("XF86AudioRaiseVolume"), "Vol +");
        assert_eq!(text("XF86AudioStop"), "Stop");
        assert_eq!(text("XF86Sleep"), "sleep");
        assert_eq!(text("Super+F11"), "F11");
        assert_eq!(text("Super"), "Super");
        assert_eq!(text(""), "");
    }

    #[test]
    fn keys_that_do_without_super_are_told_apart() {
        assert!(cap("Ctrl+Space").alone, "in the sheet Ctrl+Space would read as Super+Ctrl+Space");
        assert!(!cap("Super+Ctrl+Space").alone);
        assert!(cap("Print").alone && cap("XF86AudioMute").alone, "the header is not true of them either");
    }

    #[test]
    fn opposite_keys_share_a_row() {
        let rows = |binds: &[Bind]| sections(binds).remove(0).rows;
        let r = rows(&[
            bind("Columns", "Super+Shift+Left", "Move column left"),
            bind("Columns", "Super+R", "Cycle column width"),
            bind("Columns", "Super+Shift+Right", "Move column right"),
        ]);
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].title.as_str(), r[0].caps[0].text.as_str()), ("Move column left or right", "Shift+← →"));
        assert!(r[0].matches(&words("shift right")) && r[0].matches(&words("move left")));
        let r = rows(&[
            bind("Media", "XF86AudioRaiseVolume", "Volume up"),
            bind("Media", "XF86AudioLowerVolume", "Volume down"),
        ]);
        assert_eq!((r[0].title.as_str(), r[0].caps[0].text.as_str()), ("Volume up or down", "Vol + −"));
        // both halves of a split row
        let zoom = |keys, title, by| with_action("Canvas", keys, title, by);
        let r = rows(&[
            zoom("Super+Equal", "Zoom in (strip: wider column)", "if-canvas { canvas-zoom-in; set-column-width \"+10%\"; }"),
            zoom("Super+Minus", "Zoom out (strip: narrower column)", "if-canvas { canvas-zoom-out; set-column-width \"-10%\"; }"),
        ]);
        assert_eq!(r[0].modes, Modes::Split { canvas: "Zoom in or out".into(), strip: "Wider or narrower column".into() });
        assert_eq!(r[0].caps[0].text, "+ −");
        // other modifiers, or titles that differ in more than a word: two rows
        assert_eq!(rows(&[bind("W", "Super+Up", "Go up"), bind("W", "Super+Ctrl+Down", "Go down")]).len(), 2);
        assert_eq!(rows(&[bind("W", "Super+Up", "Open it"), bind("W", "Super+Down", "Close them all")]).len(), 2);
    }

    #[test]
    fn groups_keep_file_order_and_series_collapse() {
        let mut binds = vec![bind("Apps", "Super+Space", "Launcher"), bind("Workspaces", "Super+Ctrl+Up", "Workspace up")];
        for n in 1..=9 {
            binds.push(bind("Workspaces", &format!("Super+{n}"), &format!("Workspace {n}")));
        }
        for n in 1..=9 {
            binds.push(bind("Workspaces", &format!("Super+Ctrl+{n}"), &format!("Move column to workspace {n}")));
        }
        binds.push(bind("Apps", "Super+E", "File manager"));
        let s = sections(&binds);
        assert_eq!(s.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Apps", "Workspaces"]);
        assert_eq!(s[0].rows.len(), 2);
        let ws = &s[1].rows;
        assert_eq!(ws.len(), 3, "up + two series");
        let one = |text: &str| vec![Cap { text: text.into(), alone: false }];
        assert_eq!(ws[1].title, "Workspace N");
        assert_eq!(ws[1].caps, one("1–9"));
        assert_eq!(ws[2].title, "Move column to workspace N");
        assert_eq!(ws[2].caps, one("Ctrl+1–9"));
    }

    #[test]
    fn two_numbered_binds_are_not_a_series() {
        let binds = vec![bind("W", "Super+1", "Desk 1"), bind("W", "Super+2", "Desk 2")];
        assert_eq!(sections(&binds)[0].rows.len(), 2);
    }

    #[test]
    fn same_title_shares_a_row() {
        let binds = vec![
            bind("Windows", "Super+H", "Hide to scratchpad"),
            bind("Windows", "Super+Escape", "Overview"),
            bind("Windows", "Super+M", "Hide to scratchpad"),
        ];
        let rows = &sections(&binds)[0].rows;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].caps.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["H", "M"]);
    }

    #[test]
    fn filter_matches_title_group_and_keys() {
        let binds = vec![
            bind("Apps", "Super+Space", "Launcher"),
            bind("Layout", "Super+Minus", "Narrower column"),
            bind("Screenshots", "Super+Shift+3", "Screenshot screen"),
        ];
        let s = sections(&binds);
        let names = |q: &str| {
            let words = words(q);
            let count = |s: &Section| (s.name.clone(), s.rows.iter().filter(|r| r.matches(&words)).count());
            s.iter().map(count).filter(|(_, n)| *n > 0).collect::<Vec<_>>()
        };
        assert_eq!(names("").len(), 3);
        assert_eq!(names("launch"), [("Apps".to_string(), 1)]);
        assert_eq!(names("NARROW"), [("Layout".to_string(), 1)]);
        // by group; by keys: raw spelling, keycap, `mod` as an alias of Super
        assert_eq!(names("layout"), [("Layout".to_string(), 1)]);
        assert_eq!(names("shift 3"), [("Screenshots".to_string(), 1)]);
        assert_eq!(names("super+shift+3"), [("Screenshots".to_string(), 1)]);
        assert_eq!(names("mod+space"), [("Apps".to_string(), 1)]);
        assert_eq!(names("minus"), [("Layout".to_string(), 1)]);
        assert_eq!(names("nonsense"), []);
        // every word has to match
        assert_eq!(names("launcher screen"), []);
    }

    fn with_action(group: &str, keys: &str, title: &str, action: &str) -> Bind {
        Bind { action: action.into(), ..bind(group, keys, title) }
    }

    #[test]
    fn the_first_word_found_is_underlined() {
        let at = |text: &str, q: &str| hit(text, &words(q)).map(|r| text[r].to_string());
        assert_eq!(at("Screenshot screen", "shot"), Some("shot".into()));
        assert_eq!(at("Move column left", "shift col"), Some("col".into()));
        assert_eq!(at("Launcher", "zoom"), None);
        assert_eq!(at("Launcher", ""), None);
        assert_eq!(at("İstanbul", "stan"), None, "a letter that changes its length is not worth a panic");
    }

    #[test]
    fn modes_are_spelled_out_per_row() {
        let rows = |binds: Vec<Bind>| sections(&binds).remove(0).rows;
        // title carries both meanings: split into a canvas line and a strip line
        let r = &rows(vec![with_action(
            "Canvas",
            "Super+Equal",
            "Zoom in (strip: wider column)",
            r#"if-canvas { canvas-zoom-in; set-column-width "+10%"; }"#,
        )])[0];
        assert_eq!(r.title, "Zoom in");
        assert_eq!(r.modes, Modes::Split { canvas: "Zoom in".into(), strip: "Wider column".into() });
        assert!(r.height(265.) > ROW_H, "two lines");
        // the strip side of a title without the "(strip: …)" spelling comes from the action
        let r = &rows(vec![with_action(
            "Columns",
            "Super+Shift+WheelScrollUp",
            "Scroll left (wheel)",
            "if-canvas { canvas-pan-left; focus-column-left; }",
        )])[0];
        assert_eq!(r.modes, Modes::Split { canvas: "Scroll left (wheel)".into(), strip: "Focus column left".into() });
        // canvas-only actions, guarded or not
        for action in ["if-canvas { canvas-pan-left; }", "canvas-home", "toggle-window-pinned", "canvas-set-zoom 1.0"] {
            assert_eq!(rows(vec![with_action("C", "Super+A", "Do it", action)])[0].modes, Modes::Canvas, "{action}");
        }
        // everything else (including the mode toggle itself) is the same in both
        for action in ["toggle-workspace-mode", "focus-column-left", "spawn \"ashd\" \"launcher\"", ""] {
            let r = &rows(vec![with_action("C", "Super+A", "Do it", action)])[0];
            assert_eq!((r.modes.clone(), r.height(265.)), (Modes::Both, ROW_H), "{action}");
        }
        // the filter still sees the whole title (both halves)
        let s = sections(&[with_action("Canvas", "Super+Equal", "Zoom in (strip: wider column)", "if-canvas { canvas-zoom-in; set-column-width \"+10%\"; }")]);
        assert!(s[0].rows[0].matches(&words("wider")) && s[0].rows[0].matches(&words("zoom")));
    }

    #[test]
    fn long_titles_count_as_two_lines() {
        let s = sections(&[
            bind("A", "Super+A", "One"),
            bind("A", "Super+Ctrl+Shift+Up", "Move column to workspace up and over there"),
        ]);
        let two = 2.0 * TEXT_LINE + 2.0 * ROW_PAD;
        assert_eq!(section_height(&s[0], 265.5), GROUP_TOP + GROUP_NAME_H + ROW_H + two);
    }

    /// Board Cheatsheet: Apps and Windows, Columns and Workspaces, Canvas and Scratchpad, then
    /// the rest; the numbers are the rows of its groups.
    #[test]
    fn columns_fill_in_order() {
        let rows = [5, 6, 6, 4, 7, 3, 7, 5, 2];
        let h: Vec<f32> = rows.iter().map(|n| 41.5 + 30.0 * *n as f32).collect();
        assert_eq!(columns_in_order(&h, 4), [vec![0, 1], vec![2, 3], vec![4, 5], vec![6, 7, 8]]);
        assert_eq!(columns_in_order(&[5.0, 1.0, 1.0], 3), [vec![0], vec![1, 2], vec![]]);
        assert_eq!(columns_in_order(&[], 3), vec![Vec::<usize>::new(); 3]);
        assert_eq!(columns_in_order(&[1.0, 1.0], 0), [vec![0, 1]], "at least one column");
    }

    #[test]
    fn load_reports_missing_and_invalid() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(&dir.path().join("none.json")), Err(LoadError::Missing));
        let bad = dir.path().join("bad.json");
        std::fs::write(&bad, "{\"nope\": 1}").unwrap();
        assert!(matches!(load(&bad), Err(LoadError::Invalid(_))));
        let ok = dir.path().join("ok.json");
        std::fs::write(&ok, r#"[{"keys":"Super+Space","niri":"Mod+Space","title":"Launcher","group":"Apps","action":"spawn"}]"#)
            .unwrap();
        assert_eq!(load(&ok).unwrap()[0].title, "Launcher");
        // niri / action are optional
        assert!(parse(r#"[{"keys":"a","title":"t","group":"g"}]"#).is_ok());
    }

    /// The fixture (a copy of the generated `/etc/ashd/keybinds.json`) parses and covers the
    /// project's groups; every mode-dependent bind says what it does in each mode.
    #[test]
    fn fixture_parses() {
        let binds = parse(include_str!("../fixtures/keybinds.json")).unwrap();
        let s = sections(&binds);
        let names: Vec<_> = s.iter().map(|s| s.name.as_str()).collect();
        for want in ["Apps", "Windows", "Columns", "Workspaces", "Canvas", "Scratchpad", "Shell", "Media", "Screenshots", "Session"] {
            assert!(names.contains(&want), "{want} missing from {names:?}");
        }
        // the real keys, where the mock's sheet differs
        let keys = |title: &str| {
            let row = s.iter().flat_map(|s| &s.rows).find(|r| r.title == title).unwrap_or_else(|| panic!("no {title}"));
            row.caps.iter().map(|c| c.text.clone()).collect::<Vec<_>>()
        };
        assert_eq!(keys("Fullscreen"), ["F"]);
        assert_eq!(keys("Maximize column"), ["Ctrl+F"]);
        assert_eq!(keys("Toggle strip / canvas"), ["G", "Ctrl+C"]);
        assert_eq!(keys("Screenshot toolbar"), ["Shift+5", "Print"]);
        assert_eq!(keys("Focus column left or right"), ["← →"]);
        // the header says that Super goes with every key: each bind it is not true of is marked
        for b in &binds {
            assert_eq!(cap(&b.keys).alone, !b.niri.contains("Mod"), "{}", b.keys);
        }
        assert_eq!(s.iter().filter(|s| s.alone()).map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Media"]);
        // the numbered workspaces collapse
        let ws = s.iter().find(|s| s.name == "Workspaces").unwrap();
        assert!(ws.rows.len() <= 8, "{} workspace rows", ws.rows.len());
        // no row of an `if-canvas` bind is drawn as "the same in both modes"
        for b in binds.iter().filter(|b| b.action.contains("if-canvas")) {
            let row = s
                .iter()
                .flat_map(|s| &s.rows)
                .find(|r| r.matches(&[b.keys.to_lowercase()]))
                .unwrap_or_else(|| panic!("{} has no row", b.keys));
            assert_ne!(row.modes, Modes::Both, "{}: {}", b.keys, b.title);
            if let Modes::Split { canvas, strip } = &row.modes {
                assert!(!canvas.is_empty() && !strip.is_empty(), "{}", b.title);
            }
        }
    }
}
