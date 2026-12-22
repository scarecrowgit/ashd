//! The keys of the search surface: what a key press means ([`command`]) and whether holding it
//! repeats that ([`repeats`]). Nothing here acts on a selection of its own: the actions are for
//! niri's active window, so the ring and the keyboard always agree.
//!
//! niri has keys of its own for the open overview (arrows, Enter, Escape). They work only while
//! no surface holds the keyboard, so nothing is handled twice.

use ashd_niri::niri_ipc::{Action, WorkspaceReferenceArg};
use gpui::Modifiers;

/// What a key press does.
#[derive(Clone, Debug)]
pub enum Cmd {
    Niri(Vec<Action>),
    /// Add this character to the query.
    Search(char),
    Backspace,
    /// Go to the first match; without a query just close the overview.
    Submit,
    /// Clear the query; without one close the overview.
    Back,
    /// The canvas map.
    Map,
    None,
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
/// The modifiers come from [`modifiers`].
pub fn command(key: &str, key_char: Option<&str>, m: Modifiers, query_empty: bool) -> Cmd {
    if m.alt || m.platform || m.function {
        return Cmd::None;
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
        _ => key_char.and_then(single_char).map_or(Cmd::None, |c| typed(c, m.shift, query_empty)),
    }
}

fn single_char(s: &str) -> Option<char> {
    let mut chars = s.chars();
    chars.next().filter(|c| chars.next().is_none() && !c.is_control())
}

/// A typed character. With a query everything is text; the commands need an empty one.
fn typed(c: char, shift: bool, query_empty: bool) -> Cmd {
    if !query_empty {
        return Cmd::Search(c);
    }
    if let Some((n, send)) = digit(c, shift) {
        let reference = WorkspaceReferenceArg::Index(n);
        return Cmd::Niri(vec![if send {
            Action::MoveWindowToWorkspace { window_id: None, reference, focus: true }
        } else {
            Action::FocusWorkspace { reference }
        }]);
    }
    match c {
        'x' => Cmd::Niri(vec![Action::CloseWindow { id: None }]),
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
        Cmd::Search(_) | Cmd::Backspace => true,
        Cmd::Niri(actions) => actions.iter().all(|a| {
            matches!(
                a,
                Action::FocusColumnLeft {}
                    | Action::FocusColumnRight {}
                    | Action::FocusWindowOrWorkspaceUp {}
                    | Action::FocusWindowOrWorkspaceDown {}
                    | Action::MoveColumnLeft {}
                    | Action::MoveColumnRight {}
            )
        }),
        Cmd::Submit | Cmd::Back | Cmd::Map | Cmd::None => false,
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

    /// A key of the US layout with an empty query (`#` stands for Shift+3: the character).
    fn us(key: &str, m: Modifiers) -> String {
        let char = (key.chars().count() == 1).then_some(key);
        name(&command(key, char, m, true))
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
            assert_eq!(name(&command(key, None, m, false)), want, "{key} {m:?}, with a query");
        }
    }

    #[test]
    fn digits_are_workspaces_until_there_is_a_query() {
        assert_eq!(us("3", NONE), "FocusWorkspace 3");
        // GPUI calls Shift+3 `#` and drops the shift; `modifiers` puts it back on some layouts
        for m in [NONE, SHIFT] {
            assert_eq!(us("#", m), "MoveWindowToWorkspace 3 focus=true");
        }
        assert_eq!(name(&command("3", Some("#"), SHIFT, true)), "MoveWindowToWorkspace 3 focus=true");
        assert_eq!(us("3", SHIFT), "MoveWindowToWorkspace 3 focus=true", "a digit that shift does not change");
        assert_eq!(us("(", SHIFT), "MoveWindowToWorkspace 9 focus=true");
        assert_eq!(us("0", NONE), "search 0", "there is no workspace 0");
        for c in ["3", "#"] {
            assert_eq!(name(&command(c, Some(c), NONE, false)), format!("search {c}"));
        }
    }

    #[test]
    fn close_and_editing() {
        assert_eq!(us("delete", NONE), "CloseWindow");
        assert_eq!(name(&command("delete", None, NONE, false)), "CloseWindow");
        assert_eq!(us("x", NONE), "CloseWindow");
        assert_eq!(name(&command("x", Some("x"), NONE, false)), "search x");
        for c in ["o", "m", "."] {
            assert_eq!(us(c, NONE), format!("search {c}"));
        }
        assert_eq!(name(&command("k", Some("K"), SHIFT, true)), "search K");
        for (key, want) in [("enter", "Submit"), ("escape", "Back"), ("tab", "Map"), ("backspace", "Backspace")] {
            assert_eq!(us(key, NONE), want);
        }
        assert_eq!(us("tab", SHIFT), "None");
        assert_eq!(name(&command("space", Some(" "), NONE, true)), "None", "a search does not start with a space");
        assert_eq!(name(&command("space", Some(" "), NONE, false)), "search  ");
    }

    /// A symbol typed with shift held: GPUI names the key by it and drops the shift.
    fn shifted_symbol(char: &str, layout: Option<&str>) -> String {
        name(&command(char, Some(char), modifiers(NONE, true, layout), true))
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
        let ru = |key: &str, char: &str, m| name(&command(key, Some(char), m, true));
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
        assert_eq!(name(&command("x", None, NONE, true)), "None");
    }

    #[test]
    fn what_a_held_key_repeats() {
        let held = |key: &str, m, query_empty| repeats(&command(key, (key.chars().count() == 1).then_some(key), m, query_empty));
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
}
