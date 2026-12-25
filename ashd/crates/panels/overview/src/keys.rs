//! The keys of the search surface: what a key press means ([`command`]) and whether holding it
//! repeats that ([`repeats`]). With an empty query the actions are for niri's active window, so the
//! ring and the keyboard always agree. While searching, the chosen match of the list is what the
//! keys are about (board DeskOverviewFind): Up and Down choose, Enter goes there, Delete closes
//! it, and no key moves a window. [`Query`] holds the text and
//! knows when the field is [`fresh`]: then `x` and Shift+digit type instead of acting on a window.
//!
//! niri has keys of its own for the open overview (arrows, Enter, Escape). They work only while
//! no surface holds the keyboard, so nothing is handled twice.

use std::time::{Duration, Instant};

use ashd_niri::niri_ipc::{Action, OverviewDirection, WorkspaceReferenceArg};
use gpui::Modifiers;

/// What a key press does.
#[derive(Clone, Debug)]
pub enum Cmd {
    Niri(Vec<Action>),
    /// Add this character to the query.
    Search(char),
    Backspace,
    /// The next (1) or the previous (-1) match.
    Choose(i32),
    /// Left (-1) or Right (1) while searching: the match beside, when niri draws the matches side by
    /// side ([`in_rows`]). A list has nothing there.
    ChooseBeside(i32),
    /// Close the chosen match.
    CloseChosen,
    /// Go to the chosen match; without a query just close the overview.
    Submit,
    /// Go to the window niri aims at ([`in_rows`]).
    Confirm,
    /// Clear the query; without one close the overview.
    Back,
    /// The canvas map.
    Map,
    None,
}

/// How long the empty field stays fresh. Not a motion timing: ASHD_MOTION_SCALE must not stretch it.
pub const FRESH: Duration = Duration::from_millis(300);

/// Whether the field is fresh at `now`: it got the keyboard, or lost its last character, less than
/// [`FRESH`] ago (`since`), or does not have the keyboard yet (`None`).
pub fn fresh(since: Option<Instant>, now: Instant) -> bool {
    since.is_none_or(|t| now.saturating_duration_since(t) < FRESH)
}

/// The text of the field, and since when it can be fresh.
#[derive(Debug, Default)]
pub struct Query {
    text: String,
    /// See [`fresh`].
    since: Option<Instant>,
}

impl Query {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// The surface has the keyboard since `at`; `None`: it does not have it.
    pub fn keyboard(&mut self, at: Option<Instant>) {
        self.since = at;
    }

    pub fn push(&mut self, c: char) {
        self.text.push(c);
    }

    /// Delete the last character. False when there was none: then Backspace is held or tapped once
    /// too often, and what is typed next is still text.
    pub fn pop(&mut self, now: Instant) -> bool {
        let popped = self.text.pop().is_some();
        if self.is_empty() {
            self.since = Some(now);
        }
        popped
    }

    pub fn clear(&mut self, now: Instant) {
        self.text.clear();
        self.since = Some(now);
    }

    /// Whether the empty field is [`fresh`] at `now`.
    pub fn fresh(&self, now: Instant) -> bool {
        fresh(self.since, now)
    }

    /// [`command`] for a key pressed `now`.
    pub fn command(&self, key: &str, key_char: Option<&str>, m: Modifiers, now: Instant) -> Cmd {
        command(key, key_char, m, self.is_empty(), self.fresh(now))
    }
}

/// The modifiers for [`command`]. GPUI drops the shift of a key without an upper case (`#`; arrows,
/// Tab and letters keep it). It is put back only on the Russian layout, where Shift+2, 4, 6 and 7 type
/// `"`, `;`, `:` and `?`: on any other these are punctuation, not number keys. `layout` is niri's name
/// of the current one.
pub fn modifiers(keystroke: Modifiers, shift_held: bool, layout: Option<&str>) -> Modifiers {
    let russian = layout.is_some_and(|l| l.starts_with("Russian"));
    Modifiers { shift: keystroke.shift || (russian && shift_held), ..keystroke }
}

/// The meaning of a key as GPUI delivers it. `key` names it (`left`, `enter`; for a letter the
/// Latin one in that place on any layout), `key_char` is what it typed, so letters and digits go
/// by `key_char`: `x` closes a window, `ч` on the same key searches.
/// The modifiers come from [`modifiers`], `fresh` from the function of that name.
pub fn command(key: &str, key_char: Option<&str>, m: Modifiers, query_empty: bool, fresh: bool) -> Cmd {
    if m.alt || m.platform || m.function {
        return Cmd::None;
    }
    if !query_empty {
        match (key, m.control, m.shift) {
            ("up", false, false) => return Cmd::Choose(-1),
            ("down", false, false) => return Cmd::Choose(1),
            ("left", false, false) => return Cmd::ChooseBeside(-1),
            ("right", false, false) => return Cmd::ChooseBeside(1),
            ("left" | "right" | "up" | "down", ..) => return Cmd::None,
            ("delete", false, false) => return Cmd::CloseChosen,
            _ => {}
        }
    }
    let niri = |a| Cmd::Niri(vec![a]);
    match (key, m.control, m.shift) {
        ("left", false, false) => niri(Action::FocusColumnLeft {}),
        ("right", false, false) => niri(Action::FocusColumnRight {}),
        ("up", false, false) => niri(Action::FocusWindowOrWorkspaceUp {}),
        ("down", false, false) => niri(Action::FocusWindowOrWorkspaceDown {}),
        ("left", false, true) => niri(Action::MoveColumnLeft {}),
        ("right", false, true) => niri(Action::MoveColumnRight {}),
        ("up", false, true) => niri(Action::MoveWindowToWorkspaceUp { focus: true }),
        ("down", false, true) => niri(Action::MoveWindowToWorkspaceDown { focus: true }),
        ("left", true, false) => niri(Action::MoveWindowToMonitorLeft {}),
        ("right", true, false) => niri(Action::MoveWindowToMonitorRight {}),
        (_, true, _) => Cmd::None,
        ("delete", _, false) => niri(Action::CloseWindow { id: None }),
        ("enter", ..) => Cmd::Submit,
        ("escape", ..) => Cmd::Back,
        ("backspace", ..) => Cmd::Backspace,
        ("tab", _, false) => Cmd::Map,
        ("tab", ..) => Cmd::None,
        _ => key_char.and_then(single_char).map_or(Cmd::None, |c| typed(c, m.shift, query_empty, fresh)),
    }
}

/// `cmd` for an overview in rows. There niri keeps the choice, the aim, and draws its light: the
/// first match in reading order while searching, moved by the arrows and by the pointer. So the
/// arrows and Enter are about the aim, with a query and without, and what is lit is what Enter goes
/// to and Delete closes. `searching`: there is a query; `found`: it has matches. Without one there is
/// no aim, and an action would hit the focused window.
pub fn in_rows(cmd: Cmd, searching: bool, found: bool) -> Cmd {
    let aim = |direction| Cmd::Niri(vec![Action::MoveOverviewAim { direction }]);
    match cmd {
        Cmd::Choose(_) | Cmd::ChooseBeside(_) | Cmd::CloseChosen | Cmd::Submit if searching && !found => Cmd::None,
        Cmd::Choose(step) => aim(if step < 0 { OverviewDirection::Up } else { OverviewDirection::Down }),
        Cmd::ChooseBeside(step) => aim(if step < 0 { OverviewDirection::Left } else { OverviewDirection::Right }),
        Cmd::CloseChosen => Cmd::Niri(vec![Action::CloseWindow { id: None }]),
        Cmd::Submit => Cmd::Confirm,
        Cmd::Niri(actions) => match actions[..] {
            [Action::FocusColumnLeft {}] => aim(OverviewDirection::Left),
            [Action::FocusColumnRight {}] => aim(OverviewDirection::Right),
            [Action::FocusWindowOrWorkspaceUp {}] => aim(OverviewDirection::Up),
            [Action::FocusWindowOrWorkspaceDown {}] => aim(OverviewDirection::Down),
            // moving and closing work on the aimed window by themselves
            _ => Cmd::Niri(actions),
        },
        cmd => cmd,
    }
}

fn single_char(s: &str) -> Option<char> {
    let mut chars = s.chars();
    chars.next().filter(|c| chars.next().is_none() && !c.is_control())
}

/// A typed character. With a query everything is text; the commands need an empty one. In a `fresh`
/// field a character that would close or move a window is text too: it may be the rest of a word
/// whose first letters came before the surface had the keyboard, or the start of a second one.
/// Delete closes at any time, it types nothing.
fn typed(c: char, shift: bool, query_empty: bool, fresh: bool) -> Cmd {
    if !query_empty {
        return Cmd::Search(c);
    }
    if let Some((n, send)) = digit(c, shift)
        && !(send && fresh)
    {
        let reference = WorkspaceReferenceArg::Index(n);
        return Cmd::Niri(vec![if send {
            Action::MoveWindowToWorkspace { window_id: None, reference, focus: true }
        } else {
            Action::FocusWorkspace { reference }
        }]);
    }
    match c {
        'x' if !fresh => Cmd::Niri(vec![Action::CloseWindow { id: None }]),
        ' ' => Cmd::None,
        c => Cmd::Search(c),
    }
}

/// The number key that typed `c`, and whether it was pressed with shift: the symbols are those of
/// the US and the Russian layout. No symbol stands for two digits, but `"`, `;`, `:` and `?` are number
/// keys only on the Russian one: they count with shift, which [`modifiers`] reports only there.
fn digit(c: char, shift: bool) -> Option<(u8, bool)> {
    let n = match c {
        '1'..='9' => return Some((c as u8 - b'0', shift)),
        '!' => 1,
        '@' => 2,
        '#' | '№' => 3,
        '$' => 4,
        '%' => 5,
        '^' => 6,
        '&' => 7,
        '*' => 8,
        '(' => 9,
        '"' if shift => 2,
        ';' if shift => 4,
        ':' if shift => 6,
        '?' if shift => 7,
        _ => return None,
    };
    Some((n, true))
}

/// Whether a held key goes on doing `cmd`: moving the focus or a column, and editing the query.
/// Not closing windows or sending them away (one press, one window), nor leaving the overview.
pub fn repeats(cmd: &Cmd) -> bool {
    match cmd {
        Cmd::Search(_) | Cmd::Backspace | Cmd::Choose(_) | Cmd::ChooseBeside(_) => true,
        Cmd::Niri(actions) => actions.iter().all(|a| {
            matches!(
                a,
                Action::FocusColumnLeft {}
                    | Action::FocusColumnRight {}
                    | Action::FocusWindowOrWorkspaceUp {}
                    | Action::FocusWindowOrWorkspaceDown {}
                    | Action::MoveColumnLeft {}
                    | Action::MoveColumnRight {}
                    | Action::MoveOverviewAim { .. }
            )
        }),
        Cmd::CloseChosen | Cmd::Submit | Cmd::Confirm | Cmd::Back | Cmd::Map | Cmd::None => false,
    }
}

#[cfg(test)]
mod tests {
    use gpui::Modifiers;
    use pretty_assertions::assert_eq;

    use super::*;

    const NONE: Modifiers = Modifiers { control: false, alt: false, shift: false, platform: false, function: false };
    const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };
    const CTRL: Modifiers = Modifiers { control: true, ..NONE };

    /// `FocusColumnLeft`, `FocusWorkspace 3`, `search m`, …
    fn name(cmd: &Cmd) -> String {
        match cmd {
            Cmd::Niri(actions) => actions
                .iter()
                .map(|a| match a {
                    Action::FocusWorkspace { reference: WorkspaceReferenceArg::Index(n) } => format!("FocusWorkspace {n}"),
                    Action::MoveWindowToWorkspace { window_id: None, reference: WorkspaceReferenceArg::Index(n), focus } => {
                        format!("MoveWindowToWorkspace {n} focus={focus}")
                    }
                    a => format!("{a:?}").split([' ', '{']).next().unwrap_or_default().to_string(),
                })
                .collect::<Vec<_>>()
                .join(", "),
            Cmd::Search(c) => format!("search {c}"),
            other => format!("{other:?}"),
        }
    }

    /// A key of the US layout with an empty query, not fresh (`#` stands for Shift+3: the character).
    fn us(key: &str, m: Modifiers) -> String {
        let char = (key.chars().count() == 1).then_some(key);
        name(&command(key, char, m, true, false))
    }

    #[test]
    fn arrows_drive_niri() {
        for (key, m, want) in [
            ("left", NONE, "FocusColumnLeft"),
            ("right", NONE, "FocusColumnRight"),
            ("up", NONE, "FocusWindowOrWorkspaceUp"),
            ("down", NONE, "FocusWindowOrWorkspaceDown"),
            ("left", SHIFT, "MoveColumnLeft"),
            ("right", SHIFT, "MoveColumnRight"),
            ("up", SHIFT, "MoveWindowToWorkspaceUp"),
            ("down", SHIFT, "MoveWindowToWorkspaceDown"),
            ("left", CTRL, "MoveWindowToMonitorLeft"),
            ("right", CTRL, "MoveWindowToMonitorRight"),
            ("up", CTRL, "None"),
        ] {
            assert_eq!(us(key, m), want, "{key} {m:?}");
        }
    }

    /// Board DeskOverviewFind: with a query the arrows choose among the matches, and nothing moves
    /// a window that is not the chosen one.
    #[test]
    fn while_searching_the_keys_are_about_the_matches() {
        let q = |key: &str, m| name(&command(key, None, m, false, false));
        assert_eq!(q("up", NONE), "Choose(-1)");
        assert_eq!(q("down", NONE), "Choose(1)");
        assert_eq!(q("delete", NONE), "CloseChosen");
        assert_eq!(q("enter", NONE), "Submit");
        assert_eq!(q("left", NONE), "ChooseBeside(-1)");
        for (key, m) in [("up", SHIFT), ("down", SHIFT), ("left", SHIFT), ("left", CTRL), ("right", CTRL)] {
            assert_eq!(q(key, m), "None", "{key} {m:?}");
        }
        assert!(repeats(&Cmd::Choose(1)) && !repeats(&Cmd::CloseChosen));
    }

    /// Boards DeskOverview, DeskOverviewFind, under a niri that draws them.
    #[test]
    fn in_rows_the_keys_are_about_the_aim() {
        let press = |key: &str, m, searching: bool, found| {
            let char = (key.chars().count() == 1).then_some(key);
            format!("{:?}", in_rows(command(key, char, m, !searching, false), searching, found))
        };
        for (key, dir) in [("left", "Left"), ("right", "Right"), ("up", "Up"), ("down", "Down")] {
            assert_eq!(press(key, NONE, false, false), format!("Niri([MoveOverviewAim {{ direction: {dir} }}])"));
        }
        assert_eq!(press("up", NONE, true, true), "Niri([MoveOverviewAim { direction: Up }])");
        assert_eq!(press("down", NONE, true, true), "Niri([MoveOverviewAim { direction: Down }])");
        assert_eq!(press("left", NONE, true, true), "Niri([MoveOverviewAim { direction: Left }])", "the line has no text cursor to move");
        assert_eq!(press("right", NONE, true, true), "Niri([MoveOverviewAim { direction: Right }])");
        for searching in [false, true] {
            assert_eq!(press("enter", NONE, searching, searching), "Confirm");
            assert_eq!(press("delete", NONE, searching, searching), "Niri([CloseWindow { id: None }])");
        }
        for key in ["left", "right", "up", "down", "enter", "delete"] {
            assert_eq!(press(key, NONE, true, false), "None", "{key}: nothing matches");
        }
        assert_eq!(press("left", SHIFT, false, false), "Niri([MoveColumnLeft])");
        assert_eq!(press("tab", NONE, false, false), "Map");
        assert_eq!(press("escape", NONE, false, false), "Back");
        assert!(repeats(&in_rows(Cmd::Choose(1), true, true)));
        assert!(!repeats(&in_rows(Cmd::CloseChosen, true, true)) && !repeats(&Cmd::Confirm));
    }

    /// The fault of the overview before this one ("zen" gave "zeenn"): one press, one character,
    /// also while a key is still down when the next one is pressed.
    #[test]
    fn every_press_types_one_character() {
        let t = Instant::now();
        let mut q = Query::default();
        q.keyboard(Some(t));
        for (i, c) in ["z", "e", "n"].iter().enumerate() {
            match q.command(c, Some(c), NONE, t + FRESH * i as u32) {
                Cmd::Search(c) => q.push(c),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(q.text(), "zen");
    }

    #[test]
    fn digits_are_workspaces_until_there_is_a_query() {
        assert_eq!(us("3", NONE), "FocusWorkspace 3");
        // GPUI calls Shift+3 `#` and drops the shift; `modifiers` puts it back on some layouts
        for m in [NONE, SHIFT] {
            assert_eq!(us("#", m), "MoveWindowToWorkspace 3 focus=true");
        }
        assert_eq!(name(&command("3", Some("#"), SHIFT, true, false)), "MoveWindowToWorkspace 3 focus=true");
        assert_eq!(us("3", SHIFT), "MoveWindowToWorkspace 3 focus=true", "a digit that shift does not change");
        assert_eq!(us("(", SHIFT), "MoveWindowToWorkspace 9 focus=true");
        assert_eq!(us("0", NONE), "search 0", "there is no workspace 0");
        for c in ["3", "#"] {
            assert_eq!(name(&command(c, Some(c), NONE, false, false)), format!("search {c}"));
        }
    }

    #[test]
    fn close_and_editing() {
        assert_eq!(us("delete", NONE), "CloseWindow");
        assert_eq!(us("x", NONE), "CloseWindow");
        assert_eq!(name(&command("x", Some("x"), NONE, false, false)), "search x");
        for c in ["o", "m", "."] {
            assert_eq!(us(c, NONE), format!("search {c}"));
        }
        assert_eq!(name(&command("k", Some("K"), SHIFT, true, false)), "search K");
        for (key, want) in [("enter", "Submit"), ("escape", "Back"), ("tab", "Map"), ("backspace", "Backspace")] {
            assert_eq!(us(key, NONE), want);
        }
        assert_eq!(us("tab", SHIFT), "None");
        assert_eq!(name(&command("space", Some(" "), NONE, true, false)), "None", "a search does not start with a space");
        assert_eq!(name(&command("space", Some(" "), NONE, false, false)), "search  ");
    }

    /// A symbol typed with shift held: GPUI names the key by it and drops the shift.
    fn shifted_symbol(char: &str, layout: Option<&str>) -> String {
        name(&command(char, Some(char), modifiers(NONE, true, layout), true, false))
    }

    #[test]
    fn us_punctuation_searches() {
        for layout in [Some("English (US)"), None] {
            for char in ["?", ":", "\""] {
                assert_eq!(shifted_symbol(char, layout), format!("search {char}"), "{layout:?}");
            }
            for (char, n) in [("!", 1), ("@", 2), ("#", 3), ("$", 4), ("%", 5), ("^", 6), ("&", 7), ("*", 8), ("(", 9)] {
                assert_eq!(shifted_symbol(char, layout), format!("MoveWindowToWorkspace {n} focus=true"), "{layout:?}");
            }
        }
        for layout in ["Russian", "Russian (phonetic)"] {
            for (char, n) in [("\"", 2), (";", 4), (":", 6), ("?", 7)] {
                assert_eq!(shifted_symbol(char, Some(layout)), format!("MoveWindowToWorkspace {n} focus=true"), "{layout}");
            }
        }
        assert!(modifiers(SHIFT, true, Some("English (US)")).shift, "arrows, Tab and letters keep theirs");
    }

    #[test]
    fn russian_layout() {
        // GPUI: `key` is the Latin letter in that place, `key_char` what was typed
        let ru = |key: &str, char: &str, m| name(&command(key, Some(char), m, true, false));
        assert_eq!(ru("x", "ч", NONE), "search ч", "only a Latin x closes");
        assert_eq!(ru("o", "щ", NONE), "search щ");
        assert_eq!(ru("j", "о", NONE), "search о");
        assert_eq!(ru("[", "х", NONE), "search х");
        assert_eq!(ru("3", "3", NONE), "FocusWorkspace 3");
        // Ж and Э sit on `:` and `"`, which Shift+6 and Shift+2 type
        assert_eq!(ru(":", "Ж", SHIFT), "search Ж");
        assert_eq!(ru("\"", "Э", SHIFT), "search Э");
        let moved = [("!", 1), ("\"", 2), ("№", 3), (";", 4), ("%", 5), (":", 6), ("?", 7), ("*", 8), ("(", 9)];
        for (char, n) in moved {
            let key = if char == "№" { "numerosign" } else { char };
            assert_eq!(ru(key, char, SHIFT), format!("MoveWindowToWorkspace {n} focus=true"));
        }
        assert_eq!(us(";", NONE), "search ;", "the US key, without shift");
    }

    #[test]
    fn other_modifiers_do_nothing() {
        for m in [Modifiers { alt: true, ..NONE }, Modifiers { platform: true, ..NONE }] {
            for key in ["left", "enter", "x", "3", "delete", "tab"] {
                assert_eq!(us(key, m), "None", "{key} {m:?}");
            }
        }
        for key in ["x", "3", "enter", "delete", "tab"] {
            assert_eq!(us(key, CTRL), "None", "ctrl {key}");
        }
        assert_eq!(us("left", Modifiers { shift: true, ..CTRL }), "None");
        assert_eq!(us("f5", NONE), "None");
        // composing (Multi_key, a dead key): nothing was typed yet
        assert_eq!(name(&command("x", None, NONE, true, false)), "None");
    }

    #[test]
    fn what_a_held_key_repeats() {
        let held = |key: &str, m, query_empty| repeats(&command(key, (key.chars().count() == 1).then_some(key), m, query_empty, false));
        for key in ["left", "right", "up", "down"] {
            assert!(held(key, NONE, true), "{key}");
        }
        assert!(held("left", SHIFT, true) && held("right", SHIFT, true), "columns");
        assert!(held("backspace", NONE, false) && held("a", NONE, false), "text");
        for (key, m) in [("x", NONE), ("delete", NONE), ("up", SHIFT), ("down", SHIFT), ("left", CTRL), ("right", CTRL), ("3", NONE), ("#", NONE)] {
            assert!(!held(key, m, true), "{key} {m:?}");
        }
        assert!(!held("enter", NONE, false) && !held("escape", NONE, false) && !held("tab", NONE, false));
    }

    /// A key of the US layout with an empty query, while the field is fresh.
    fn us_fresh(key: &str, m: Modifiers) -> String {
        let char = (key.chars().count() == 1).then_some(key);
        name(&command(key, char, m, true, true))
    }

    #[test]
    fn a_fresh_field_types_instead_of_closing_or_moving_a_window() {
        assert_eq!(us_fresh("x", NONE), "search x");
        assert_eq!(us("x", NONE), "CloseWindow");
        for (key, m) in [("#", NONE), ("#", SHIFT), ("(", NONE), ("3", SHIFT)] {
            assert_eq!(us_fresh(key, m), format!("search {key}"), "{key} {m:?}");
        }
        assert_eq!(name(&command("3", Some("#"), SHIFT, true, true)), "search #");
        // Shift+3 and Shift+2 of the Russian layout
        assert_eq!(name(&command("numerosign", Some("№"), SHIFT, true, true)), "search №");
        assert_eq!(name(&command("\"", Some("\""), SHIFT, true, true)), "search \"");
    }

    #[test]
    fn a_fresh_field_keeps_the_other_commands() {
        for (key, m, want) in [
            ("3", NONE, "FocusWorkspace 3"),
            ("delete", NONE, "CloseWindow"),
            ("right", NONE, "FocusColumnRight"),
            ("down", SHIFT, "MoveWindowToWorkspaceDown"),
            ("right", CTRL, "MoveWindowToMonitorRight"),
            ("enter", NONE, "Submit"),
            ("escape", NONE, "Back"),
            ("tab", NONE, "Map"),
            ("x", CTRL, "None"),
        ] {
            assert_eq!(us_fresh(key, m), want, "{key} {m:?}");
            assert_eq!(us(key, m), want, "{key} {m:?}, not fresh");
        }
    }

    #[test]
    fn how_long_a_field_is_fresh() {
        let t = Instant::now();
        assert!(fresh(None, t), "it does not have the keyboard yet");
        assert!(fresh(Some(t), t));
        assert!(fresh(Some(t), t + FRESH - Duration::from_millis(1)));
        assert!(!fresh(Some(t), t + FRESH));
        assert!(fresh(Some(t + FRESH), t), "a clock that is behind");
    }

    /// `x` and Shift+3 in `q` at `now`.
    fn x_and_shift_3(q: &Query, now: Instant) -> [String; 2] {
        [q.command("x", Some("x"), NONE, now), q.command("#", Some("#"), NONE, now)].map(|c| name(&c))
    }

    const TYPES: [&str; 2] = ["search x", "search #"];
    const ACTS: [&str; 2] = ["CloseWindow", "MoveWindowToWorkspace 3 focus=true"];

    #[test]
    fn the_field_is_fresh_after_it_got_the_keyboard() {
        let t = Instant::now();
        let mut q = Query::default();
        assert_eq!(x_and_shift_3(&q, t), TYPES, "no keyboard yet");
        q.keyboard(Some(t));
        assert_eq!(x_and_shift_3(&q, t + FRESH / 2), TYPES);
        assert_eq!(x_and_shift_3(&q, t + FRESH), ACTS);
        // it moves to another display: a new surface, then the keyboard
        q.keyboard(None);
        assert_eq!(x_and_shift_3(&q, t + FRESH * 5), TYPES);
        q.keyboard(Some(t + FRESH * 5));
        assert_eq!(x_and_shift_3(&q, t + FRESH * 6), ACTS);
    }

    #[test]
    fn emptying_the_query_makes_the_field_fresh() {
        let t = Instant::now();
        let mut q = Query::default();
        q.keyboard(Some(t));
        // typed, taken back, and something else typed: `a`, Backspace, `xournal`
        let emptied = t + FRESH * 10;
        q.push('a');
        assert!(q.pop(emptied) && q.is_empty());
        assert_eq!(x_and_shift_3(&q, emptied + FRESH / 2), TYPES, "Backspace");
        assert_eq!(x_and_shift_3(&q, emptied + FRESH), ACTS);
        let emptied = t + FRESH * 20;
        q.push('a');
        q.push('b');
        q.clear(emptied);
        assert_eq!(x_and_shift_3(&q, emptied + FRESH / 2), TYPES, "Escape");
        assert_eq!(x_and_shift_3(&q, emptied + FRESH), ACTS);
    }

    #[test]
    fn held_keys_go_on_typing() {
        let t = Instant::now();
        let mut q = Query::default();
        q.keyboard(Some(t));
        // `x` pressed while fresh, and held for longer than that
        for i in 0..10 {
            let cmd = q.command("x", Some("x"), NONE, t + FRESH * i / 2);
            assert_eq!(name(&cmd), "search x", "{i}");
            assert!(repeats(&cmd));
            q.push('x');
        }
        // Backspace held past the last character: the field is fresh when it is let go
        let now = t + FRESH * 20;
        for i in 0..30 {
            q.pop(now + FRESH * i / 2);
        }
        assert_eq!(x_and_shift_3(&q, now + FRESH * 15), TYPES);
        assert_eq!(x_and_shift_3(&q, now + FRESH * 16), ACTS);
    }
}
