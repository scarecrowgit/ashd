//! Theme switcher (board Themes): "How should it look?", a card per theme with a small desktop in
//! its colours, and which other programs change with the shell. A centred modal over a scrim.
//! `ashd theme pick [--open|--close]`.
//!
//! Left / Right / 1, 2 or a click **try** a theme: the whole shell and niri take it at once, nothing
//! is kept. Enter or "Keep it" **keeps** it: `ashd_theme::apply` (persist, write the files of the
//! checked consumers, reload niri / kitty unless `ASHD_NO_RELOAD` / `ASHD_FAKE_POWER`), the
//! sequence `ashd theme set` and the quick-settings theme row share. Anything else that closes the
//! switcher (Escape, a click outside, `ashd dismiss`, another modal) **goes back** to the theme
//! before. The "Files" box decides whether `ashd fm` passes `--theme`.
//!
//! That is Lumen's face. In Classic (`classic/`) a card is not tried on: Left / Right / 1, 2 and the
//! pointer only change the preview inside the switcher, Enter or a click applies, and it stays open.
//!
//! Owner: theme switcher. Consumers / persistence: `consumers.rs`; the small desktop:
//! `picture.rs`; cards and layout: `view.rs`.

mod classic;
pub mod consumers;
mod picture;
mod view;

use gpui::{AppContext as _, Context, FocusHandle, KeyDownEvent, Window};
use ashd_ipc::{PanelOp, Request, Response};
use ashd_shell_core::{ModalStyle, Panel, PanelContext, PanelId, Placement};
use ashd_tokens::ThemeName;
use ashd_ui::Design;

use consumers::{ApplyTo, Consumer};

/// The cards in the order they are drawn; keys 1 and 2 follow it. (`ThemeName::ALL`, the order
/// of `ashd theme cycle`, is another one.)
pub const CARDS: [ThemeName; ThemeName::ALL.len()] = [ThemeName::Lumen, ThemeName::Ash];

/// Which theme is kept and which is only tried on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fitting {
    /// What "Go back" returns to.
    kept: ThemeName,
    /// What the shell was last told to wear.
    worn: ThemeName,
}

impl Fitting {
    fn new(theme: ThemeName) -> Self {
        Self { kept: theme, worn: theme }
    }

    /// The theme to return to when the switcher goes away, if any. `current` is what the shell
    /// wears by now: somebody else (`ashd theme set`) may have changed it, that stays.
    fn undo(&self, current: ThemeName) -> Option<ThemeName> {
        (self.worn != self.kept && current == self.worn).then_some(self.kept)
    }
}

pub struct ThemeSwitcherPanel {
    pub(crate) ctx: PanelContext,
    pub(crate) focus: FocusHandle,
    /// The chosen card.
    pub(crate) selected: ThemeName,
    fitting: Fitting,
    pub(crate) apply_to: ApplyTo,
    /// Why the theme could not be saved.
    pub(crate) failed: Option<String>,
    /// Bumped per open and close: late answers of a previous one are ignored.
    seq: u64,
    classic: classic::ClassicState,
}

impl Panel for ThemeSwitcherPanel {
    const ID: PanelId = PanelId("theme-switcher");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle::SCRIM);
    const KEEPS_DESIGN: bool = true;

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let current = ashd_ui::current_theme_name(cx);
        Self {
            ctx,
            focus: cx.focus_handle(),
            selected: current,
            fitting: Fitting::new(current),
            apply_to: ApplyTo::default(),
            failed: None,
            seq: 0,
            classic: classic::ClassicState::new(current, cx),
        }
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        let Request::ThemeSwitcher { op } = request else { return None };
        let open = self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID);
        match (op, open) {
            (PanelOp::Open, _) | (PanelOp::Toggle, false) => self.ctx.shell.open_modal(Self::ID, None, cx),
            (PanelOp::Close, _) | (PanelOp::Toggle, true) => self.ctx.shell.close_modal(cx),
        }
        Some(Response::Ok)
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        // Opened again while it was still fading out: `on_close` never ran.
        self.go_back(cx);
        let current = ashd_ui::current_theme_name(cx);
        self.fitting = Fitting::new(current);
        self.selected = current;
        self.failed = None;
        self.classic = classic::ClassicState::new(current, cx);
        // The stored checkboxes are read off the main thread.
        self.seq += 1;
        let seq = self.seq;
        let task = cx.background_spawn(async { ApplyTo::load(&consumers::apply_to_path()) });
        cx.spawn(async move |this, cx| {
            let loaded = task.await;
            this.update(cx, |this, cx| {
                if this.seq == seq {
                    this.apply_to = loaded;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The host closes the switcher; the theme goes back now, not when it has faded out.
    fn on_escape(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        self.go_back(cx);
        false
    }

    fn on_close(&mut self, cx: &mut Context<Self>) {
        self.go_back(cx);
        self.seq += 1;
    }
}

fn index_of(name: ThemeName) -> usize {
    CARDS.iter().position(|n| *n == name).unwrap_or(0)
}

impl ThemeSwitcherPanel {
    /// Try the theme of a card: the whole shell wears it, nothing is written.
    pub(crate) fn try_on(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = CARDS[ix.min(CARDS.len() - 1)];
        self.wear(self.selected, cx);
        cx.notify();
    }

    fn wear(&mut self, name: ThemeName, cx: &mut Context<Self>) {
        self.fitting.worn = name;
        if ashd_ui::current_theme_name(cx) != name {
            ashd_ui::set_theme(name, true, cx);
            // niri as well: the designs differ in what it draws around the windows.
            let turn = ashd_theme::Turn::take();
            cx.background_spawn(async move {
                if let Err(e) = ashd_theme::preview(name, turn) {
                    tracing::warn!("theme switcher: niri does not follow {name}: {e}");
                }
            })
            .detach();
        }
    }

    /// Return to the kept theme, if another one was only tried.
    fn go_back(&mut self, cx: &mut Context<Self>) {
        if let Some(name) = self.fitting.undo(ashd_ui::current_theme_name(cx)) {
            self.wear(name, cx);
            self.selected = name;
        }
        self.fitting.worn = self.fitting.kept;
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.try_on((index_of(self.selected) as isize + delta).rem_euclid(CARDS.len() as isize) as usize, cx);
    }

    pub(crate) fn toggle_consumer(&mut self, consumer: Consumer, cx: &mut Context<Self>) {
        if consumer.always_on() {
            return;
        }
        self.apply_to.set(consumer, !self.apply_to.get(consumer));
        let sel = self.apply_to;
        cx.background_spawn(async move {
            if let Err(e) = sel.save(&consumers::apply_to_path()) {
                tracing::warn!("theme switcher: cannot persist the apply-to selection: {e}");
            }
        })
        .detach();
        cx.notify();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let m = ev.keystroke.modifiers;
        if m.control || m.alt || m.platform {
            return;
        }
        if self.ctx.shell.face(Self::ID, cx) == Design::Classic {
            return self.classic_key(&ev.keystroke.key, ev.is_held, cx);
        }
        match ev.keystroke.key.as_str() {
            "left" => self.step(-1, cx),
            "right" => self.step(1, cx),
            "enter" if !ev.is_held => self.keep(cx),
            key => {
                if let Some(n) = key.parse::<usize>().ok().filter(|n| (1..=CARDS.len()).contains(n)) {
                    self.try_on(n - 1, cx);
                }
            }
        }
    }

    /// Keep the chosen theme: persist it, write the files of the checked consumers and reload them
    /// in the background, then close (the Classic switcher stays and says what it did). If it cannot be saved the switcher stays and says so, and
    /// going back is still possible.
    pub(crate) fn keep(&mut self, cx: &mut Context<Self>) {
        let name = self.selected;
        self.wear(name, cx);
        let before = std::mem::replace(&mut self.fitting, Fitting::new(name)).kept;
        self.failed = None;
        self.classic.applied = None;
        let (sel, seq) = (self.apply_to, self.seq);
        let task = cx.background_spawn(async move { ashd_theme::apply(name, &sel, true) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            match &result {
                Ok(a) => {
                    for w in a.reload.iter().flat_map(|r| r.warnings()) {
                        tracing::warn!("theme switcher: {w}");
                    }
                }
                Err(e) => tracing::warn!("theme switcher: cannot write the theme files for {name}: {e}"),
            }
            this.update(cx, |this, cx| {
                if this.seq != seq {
                    return; // closed (and perhaps opened again) meanwhile
                }
                match result {
                    Ok(a) if this.ctx.shell.face(Self::ID, cx) == Design::Classic => {
                        this.classic.applied = Some(classic::Applied { theme: name, files: a.written.len() });
                    }
                    Ok(_) => {
                        // Another card tried since then is still only tried: leave it open.
                        if this.fitting.worn == name && this.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID) {
                            this.ctx.shell.close_modal(cx);
                        }
                    }
                    Err(e) => {
                        this.failed = Some(e.to_string());
                        this.fitting.kept = before;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_has_a_card_lumen_first() {
        assert_eq!(CARDS[0], ThemeName::Lumen, "Themes.dc.html");
        assert!(ThemeName::ALL.iter().all(|n| CARDS.contains(n)));
        assert_eq!((index_of(ThemeName::Lumen), index_of(ThemeName::Ash)), (0, 1));
    }

    #[test]
    fn a_tried_theme_goes_back_and_a_kept_one_does_not() {
        use ThemeName::{Ash, Lumen};
        let mut f = Fitting::new(Lumen);
        assert_eq!(f.undo(Lumen), None, "nothing was tried");
        f.worn = Ash;
        assert_eq!(f.undo(Ash), Some(Lumen));
        assert_eq!(f.undo(Lumen), None, "somebody else changed it meanwhile");
        assert_eq!(Fitting::new(Ash).undo(Ash), None, "kept");
    }
}
