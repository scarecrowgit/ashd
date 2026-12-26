//! The theme row of quick settings: the theme is picked in the row itself, and the line under the
//! name says what else changes with it. Which programs those are is chosen in the theme switcher
//! (`ashd theme pick`, on a key), which also shows each theme before it is kept.

use std::sync::{
    Mutex, PoisonError,
    atomic::{AtomicU32, Ordering},
};

use gpui::{App, Context, Styled as _, px};
use ashd_theme::{ApplyTo, Consumer};
use ashd_tokens::ThemeName;
use ashd_ui::{Icon, kit};

use crate::QuickSettingsPanel;

/// The order of the switcher's cards.
const PICK: [ThemeName; ThemeName::ALL.len()] = [ThemeName::Lumen, ThemeName::Ash];
const PICK_W: f32 = 136.0;

/// "With kitty, nvim, fm, GTK".
pub(crate) fn follows(to: &ApplyTo) -> String {
    let names: Vec<_> = Consumer::ALL.into_iter().filter(|c| !c.always_on() && to.get(*c)).map(|c| c.label().trim_end_matches(" apps")).collect();
    if names.is_empty() { "The shell alone".into() } else { format!("With {}", names.join(", ")) }
}

/// The sequence of `ashd theme set`: the shell crossfades now; saving, the other programs' files
/// and their reload follow in the background, one at a time, and a pick that a later one has
/// overtaken is not saved: the file ends as the shell looks.
pub(crate) fn select(name: ThemeName, cx: &mut App) {
    static LAST: AtomicU32 = AtomicU32::new(0);
    static SAVING: Mutex<()> = Mutex::new(());
    ashd_ui::set_theme(name, true, cx);
    let mine = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    let task = cx.background_executor().spawn(async move {
        let _one = SAVING.lock().unwrap_or_else(PoisonError::into_inner);
        (LAST.load(Ordering::Relaxed) == mine).then(|| ashd_theme::set(name, true)).transpose()
    });
    cx.spawn(async move |_| match task.await {
        Ok(done) => {
            for w in done.iter().filter_map(|d| d.reload.as_ref()).flat_map(|r| r.warnings()) {
                tracing::warn!("theme {name}: {w}");
            }
        }
        Err(e) => tracing::warn!("cannot save the theme {name}: {e}"),
    })
    .detach();
}

impl QuickSettingsPanel {
    pub(crate) fn theme_row(&self, cx: &mut Context<Self>) -> kit::Setting {
        let now = ashd_ui::current_theme_name(cx);
        let at = PICK.iter().position(|t| *t == now).unwrap_or(0);
        let pick = kit::pick("theme-pick", at).in_row().items(PICK.map(ThemeName::title)).w(px(PICK_W)).on_pick(move |i, _, cx| {
            if let Some(name) = PICK.get(*i).filter(|t| **t != now) {
                select(*name, cx);
            }
        });
        kit::setting("theme", "Theme").icon(Icon::Swatch).sub(self.state.follows.clone()).control(pick)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_themes_can_be_picked() {
        assert!(ThemeName::ALL.iter().all(|t| PICK.contains(t)));
        assert_eq!(PICK.map(ThemeName::title), ["Lumen", "Ash"]);
    }

    #[test]
    fn the_line_names_what_changes_too() {
        assert_eq!(follows(&ApplyTo::default()), "With kitty, nvim, fm, GTK");
        assert_eq!(follows(&ApplyTo { kitty: false, gtk: false, ..Default::default() }), "With nvim, fm");
        assert_eq!(follows(&ApplyTo { kitty: false, nvim: false, fm: false, gtk: false }), "The shell alone");
    }
}
