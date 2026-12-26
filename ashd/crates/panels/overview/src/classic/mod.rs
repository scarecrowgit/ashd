//! The face of the Classic design (`ashd_ui::Design::Classic`): the edge hints and the canvas map from
//! `08ac11d`, and over niri's overview the small search card the owner approved on 2026-12-22 (the
//! shell's old board does not come back).

mod geom;
pub(crate) mod hints;
mod map;
mod shots;
mod view;

pub(crate) use shots::MapState;

use gpui::Modifiers;

use crate::{
    map_keys::{self, Cmd},
    model::Row,
};

/// `02 code`, `05` (no name).
fn row_label(row: &Row) -> String {
    let num = row.number.map(|n| format!("{n:02}")).unwrap_or_else(|| "··".into());
    match row.name.as_deref().filter(|n| !n.is_empty()) {
        Some(n) => format!("{num} {n}"),
        None => num,
    }
}

/// The keys of the canvas map: it has no search line here, so letters are commands and nothing
/// types. `f` fits, `n` goes to the nearest window, `m` to the overview, by their place on the
/// keyboard, whatever the layout; the rest as in [`map_keys`].
pub(crate) fn map_command(key: &str, key_char: Option<&str>, m: Modifiers) -> Cmd {
    if !m.control && !m.alt && !m.platform && !m.function {
        match key {
            "f" => return Cmd::FitAll,
            "n" => return Cmd::Nearest,
            "m" => return Cmd::Overview,
            "p" => return Cmd::Pin,
            "[" | "bracketleft" => return Cmd::History(-1),
            "]" | "bracketright" => return Cmd::History(1),
            _ => {}
        }
    }
    match map_keys::command(key, key_char, m, true, false) {
        Cmd::Type(_) | Cmd::Backspace | Cmd::Choose(_) => Cmd::None,
        cmd => cmd,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_letters_are_commands_and_nothing_types() {
        let none = Modifiers::default();
        let press = |k: &str| map_command(k, Some(k), none);
        assert_eq!([press("f"), press("n"), press("m"), press("tab")], [Cmd::FitAll, Cmd::Nearest, Cmd::Overview, Cmd::Overview]);
        assert_eq!([press("["), press("]"), press("+"), press("-")], [Cmd::History(-1), Cmd::History(1), Cmd::Zoom(true), Cmd::Zoom(false)]);
        assert_eq!([press("3"), press("enter")], [Cmd::View(3), Cmd::Go]);
        assert_eq!(map_command("[", Some("х"), none), Cmd::History(-1), "the same key on the Russian layout");
        assert_eq!(map_command("3", Some("3"), Modifiers { control: true, ..none }), Cmd::Save(3));
        for k in ["a", "k", "x", "7", " ", "backspace"] {
            assert_eq!(press(k), Cmd::None, "{k}");
        }
        assert_eq!(map_command("left", None, Modifiers { shift: true, ..none }), Cmd::Pan { dx: -1.0, dy: 0.0, far: true });
    }

    #[test]
    fn labels_have_two_digits() {
        let row = |number, name: Option<&str>| Row {
            ws: 1,
            output: "DP-1".into(),
            number,
            name: name.map(String::from),
            active: true,
            focused: true,
            canvas: None,
            order: vec![],
        };
        assert_eq!(row_label(&row(Some(2), Some("code"))), "02 code");
        assert_eq!(row_label(&row(Some(5), None)), "05");
        assert_eq!(row_label(&row(None, None)), "··");
    }
}
