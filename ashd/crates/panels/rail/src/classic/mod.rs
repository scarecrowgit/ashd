//! The face of the Classic design (`ashd_ui::Design::Classic`), from `08ac11d`.

mod flyout;
mod geom;
mod rail;
mod rename;

pub(crate) use rail::ClassicState;

/// "02 · code": index and name as in the flyout title.
fn workspace_title(idx: u8, name: Option<&str>) -> String {
    match name {
        Some(n) if !n.is_empty() => format!("{idx:02} · {n}"),
        _ => format!("{idx:02}"),
    }
}
