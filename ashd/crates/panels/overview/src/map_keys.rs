//! The keys of the canvas map: what a key press means. Letters and most signs search ("Where is
//! it?"); the commands of the map are keys that nobody starts a search with, and count only while
//! the query is empty.

use ashd_tokens::canvas_views::valid_slot;
use gpui::Modifiers;

/// What a key press does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    Type(char),
    Backspace,
    /// The next (1) or the previous (-1) match.
    Choose(i32),
    /// Go to the chosen window.
    Go,
    /// Move the view by a share of what it shows; `far`: by most of it.
    Pan { dx: f64, dy: f64, far: bool },
    /// In (true) or out.
    Zoom(bool),
    FitAll,
    /// Go to the saved view in this slot.
    View(u8),
    Save(u8),
    /// Back (-1) and forth (1) through the jumps.
    History(i32),
    /// Keep the chosen window on the screen, or let it go.
    Pin,
    /// Go to the window nearest to what is shown, except the closest one.
    Nearest,
    /// niri's overview: all windows.
    Overview,
    None,
}

/// The meaning of a key as GPUI delivers it (see [`crate::keys::command`]): letters and signs go by
/// `key_char`, what was typed. `fresh`: the field just got the keyboard or lost its last character,
/// so a `p` may be the rest of a word and is text ([`crate::keys::fresh`]). Escape comes as
/// [`ashd_shell_core::Panel::on_escape`].
pub fn command(key: &str, key_char: Option<&str>, m: Modifiers, query_empty: bool, fresh: bool) -> Cmd {
    if m.alt || m.platform || m.function {
        return Cmd::None;
    }
    if m.control {
        return match key {
            "f" => Cmd::FitAll,
            "n" => Cmd::Nearest,
            _ => key.parse().ok().filter(|n| valid_slot(*n)).map_or(Cmd::None, Cmd::Save),
        };
    }
    let pan = |dx, dy| if query_empty { Cmd::Pan { dx, dy, far: m.shift } } else { Cmd::None };
    match key {
        "up" if !query_empty && !m.shift => Cmd::Choose(-1),
        "down" if !query_empty && !m.shift => Cmd::Choose(1),
        "left" => pan(-1.0, 0.0),
        "right" => pan(1.0, 0.0),
        "up" => pan(0.0, -1.0),
        "down" => pan(0.0, 1.0),
        "enter" => Cmd::Go,
        "backspace" => Cmd::Backspace,
        "tab" if !m.shift => Cmd::Overview,
        "tab" | "escape" | "delete" => Cmd::None,
        _ => {
            let mut chars = key_char.unwrap_or_default().chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if !c.is_control() => typed(c, query_empty, fresh),
                _ => Cmd::None,
            }
        }
    }
}

fn typed(c: char, query_empty: bool, fresh: bool) -> Cmd {
    if !query_empty {
        return Cmd::Type(c);
    }
    match c {
        '0' => Cmd::FitAll,
        '1'..='9' if valid_slot(c as u8 - b'0') => Cmd::View(c as u8 - b'0'),
        '+' | '=' => Cmd::Zoom(true),
        '-' => Cmd::Zoom(false),
        '[' => Cmd::History(-1),
        ']' => Cmd::History(1),
        'p' if !fresh => Cmd::Pin,
        ' ' => Cmd::None,
        c => Cmd::Type(c),
    }
}

/// Whether a held key goes on doing `cmd`.
pub fn repeats(cmd: Cmd) -> bool {
    matches!(cmd, Cmd::Type(_) | Cmd::Backspace | Cmd::Choose(_) | Cmd::Pan { .. } | Cmd::Zoom(_))
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    const NONE: Modifiers = Modifiers { control: false, alt: false, shift: false, platform: false, function: false };
    const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };
    const CTRL: Modifiers = Modifiers { control: true, ..NONE };

    fn press(key: &str, m: Modifiers, query_empty: bool) -> Cmd {
        command(key, (key.chars().count() == 1).then_some(key), m, query_empty, false)
    }

    /// The hint row of the board CanvasMap, and the keys that have no hint.
    #[test]
    fn the_keys_of_an_empty_query() {
        for (key, want) in [
            ("enter", Cmd::Go),
            ("0", Cmd::FitAll),
            ("p", Cmd::Pin),
            ("tab", Cmd::Overview),
            ("1", Cmd::View(1)),
            ("5", Cmd::View(5)),
            ("6", Cmd::Type('6')),
            ("+", Cmd::Zoom(true)),
            ("=", Cmd::Zoom(true)),
            ("-", Cmd::Zoom(false)),
            ("[", Cmd::History(-1)),
            ("]", Cmd::History(1)),
            ("left", Cmd::Pan { dx: -1.0, dy: 0.0, far: false }),
            ("f", Cmd::Type('f')),
            ("g", Cmd::Type('g')),
            ("escape", Cmd::None),
        ] {
            assert_eq!(press(key, NONE, true), want, "{key}");
        }
        assert_eq!(press("down", SHIFT, true), Cmd::Pan { dx: 0.0, dy: 1.0, far: true });
        assert_eq!(command("space", Some(" "), NONE, true, false), Cmd::None);
        assert_eq!(command("p", Some("з"), NONE, true, false), Cmd::Type('з'), "the same key on the Russian layout");
        assert_eq!(command("p", Some("p"), NONE, true, true), Cmd::Type('p'), "a word that began before the keyboard came");
    }

    #[test]
    fn everything_types_once_there_is_a_query() {
        for c in ["0", "1", "p", "+", "-", "[", "x"] {
            assert_eq!(press(c, NONE, false), Cmd::Type(c.chars().next().unwrap()), "{c}");
        }
        assert_eq!(command("space", Some(" "), NONE, false, false), Cmd::Type(' '));
        assert_eq!(press("down", NONE, false), Cmd::Choose(1));
        assert_eq!(press("up", NONE, false), Cmd::Choose(-1));
        assert_eq!(press("left", NONE, false), Cmd::None);
        assert_eq!(press("down", SHIFT, false), Cmd::None);
    }

    #[test]
    fn control_works_with_and_without_a_query() {
        for empty in [true, false] {
            assert_eq!(press("3", CTRL, empty), Cmd::Save(3));
            assert_eq!(press("6", CTRL, empty), Cmd::None);
            assert_eq!(press("f", CTRL, empty), Cmd::FitAll);
            assert_eq!(press("n", CTRL, empty), Cmd::Nearest);
        }
        assert_eq!(press("p", Modifiers { alt: true, ..NONE }, true), Cmd::None);
    }

    #[test]
    fn what_a_held_key_repeats() {
        assert!(repeats(Cmd::Type('a')) && repeats(Cmd::Pan { dx: 1.0, dy: 0.0, far: false }));
        assert!(!repeats(Cmd::Pin) && !repeats(Cmd::Go) && !repeats(Cmd::Save(1)));
    }
}
