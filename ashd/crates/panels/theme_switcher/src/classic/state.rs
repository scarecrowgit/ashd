//! What only the Classic switcher has: a preview of the card under the pointer or the keyboard
//! (crossfading over 300 ms) and the result of the last apply. A card is only *applied*, never
//! tried on.

use std::time::{Duration, Instant};

use gpui::Context;
use ashd_tokens::{ThemeName, motion};
use ashd_ui::Theme;

use crate::ThemeSwitcherPanel;

/// A running preview crossfade between two themes.
struct Fade {
    from: Theme,
    to: Theme,
    started: Instant,
}

/// Outcome of the last apply, shown next to the title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Applied {
    pub(crate) theme: ThemeName,
    pub(crate) files: usize,
}

pub(crate) struct ClassicState {
    /// The themes with their installed fonts, in `ThemeName::ALL` order.
    pub(super) themes: [Theme; ThemeName::ALL.len()],
    pub(super) hover: Option<ThemeName>,
    pub(crate) applied: Option<Applied>,
    fade: Fade,
    /// Which card the preview is heading to.
    heading_to: ThemeName,
}

impl ClassicState {
    /// Start on the theme the shell is on, without a fade.
    pub(crate) fn new(current: ThemeName, cx: &gpui::App) -> Self {
        let themes = ThemeName::ALL.map(|name| Theme::resolved(name, cx));
        let shown = themes[index_of(current)].clone();
        Self {
            themes,
            hover: None,
            applied: None,
            fade: Fade { from: shown.clone(), to: shown, started: Instant::now() },
            heading_to: current,
        }
    }

    /// Start a crossfade towards `want` if the preview is not going there already.
    fn head_for(&mut self, want: ThemeName) {
        if want == self.heading_to {
            return;
        }
        let from = self.preview_now().0;
        self.fade = Fade { from, to: self.themes[index_of(want)].clone(), started: Instant::now() };
        self.heading_to = want;
    }

    /// The crossfaded preview theme right now and whether the fade is still running.
    pub(super) fn preview_now(&self) -> (Theme, bool) {
        let total = Duration::from_millis(ashd_ui::anim::duration_ms(motion::timing::THEME_CROSSFADE)).max(Duration::from_millis(1));
        let t = (self.fade.started.elapsed().as_secs_f32() / total.as_secs_f32()).min(1.0);
        if t >= 1.0 {
            return (self.fade.to.clone(), false);
        }
        (self.fade.from.lerp(&self.fade.to, motion::EASE_STANDARD.eval(t)), true)
    }
}

/// Position of the theme's card.
pub(super) fn index_of(name: ThemeName) -> usize {
    ThemeName::ALL.iter().position(|n| *n == name).unwrap_or(0)
}

impl ThemeSwitcherPanel {
    /// The theme the preview should show: the hovered card, else the selected one.
    pub(super) fn classic_desired(&self) -> ThemeName {
        self.classic.hover.unwrap_or(self.selected)
    }

    pub(super) fn classic_select(&mut self, name: ThemeName, cx: &mut Context<Self>) {
        self.selected = name;
        self.classic.head_for(self.classic_desired());
        cx.notify();
    }

    pub(super) fn classic_hover(&mut self, name: ThemeName, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            self.classic.hover = Some(name);
        } else if self.classic.hover == Some(name) {
            self.classic.hover = None;
        } else {
            return;
        }
        self.classic.head_for(self.classic_desired());
        cx.notify();
    }

    /// Left / Right / 1, 2 select a card, Enter applies it.
    pub(crate) fn classic_key(&mut self, key: &str, held: bool, cx: &mut Context<Self>) {
        let n = ThemeName::ALL.len();
        let at = index_of(self.selected);
        match key {
            "left" => self.classic_select(ThemeName::ALL[(at + n - 1) % n], cx),
            "right" => self.classic_select(ThemeName::ALL[(at + 1) % n], cx),
            "enter" if !held => self.keep(cx),
            key => {
                if let Some(name) = key.parse::<usize>().ok().and_then(|k| ThemeName::ALL.get(k.checked_sub(1)?)) {
                    self.classic_select(*name, cx);
                }
            }
        }
    }
}
