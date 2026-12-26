//! The countdown of the session menu (Lumen boards `Session`, `SmallPanels`): log out, reboot
//! and shut down count ten seconds in the place of the row they were started from, and pressing
//! the row for 600 ms skips them. Never a dialog.
//!
//! - [`Machine`] is the pure state machine (unit-tested).
//! - [`PowerCountdown`] is the GPUI entity around it: ticker, hold timer, execution (logind,
//!   niri; a log line under `ASHD_FAKE_POWER=1`), and the block it draws.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, Context, FontWeight, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div, px,
};
use ashd_niri::niri_ipc::Action;
use ashd_shell_core::PanelContext;
use ashd_svc_logind::Inhibitor;
use ashd_tokens::metrics::radius;
use ashd_ui::{Icon, icon, kit, light_line, theme};

/// Length of the countdown.
pub const COUNTDOWN_SECS: u32 = 10;
/// How long a row must be held to skip the countdown.
pub const HOLD_MS: u64 = ashd_ui::anim::motion::lumen::HOLD;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerKind {
    Logout,
    Reboot,
    PowerOff,
}

impl PowerKind {
    /// "Reboot" / "Shut down", for the log.
    pub fn verb(self) -> &'static str {
        match self {
            PowerKind::Logout => "Log out",
            PowerKind::Reboot => "Reboot",
            PowerKind::PowerOff => "Shut down",
        }
    }
    /// What is going on: "Rebooting".
    pub fn doing(self) -> &'static str {
        match self {
            PowerKind::Logout => "Logging out",
            PowerKind::Reboot => "Rebooting",
            PowerKind::PowerOff => "Shutting down",
        }
    }
    pub fn icon(self) -> Icon {
        match self {
            PowerKind::Logout => Icon::Logout,
            PowerKind::Reboot => Icon::Reboot,
            PowerKind::PowerOff => Icon::Power,
        }
    }
}

// ── pure state machine ────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Counting {
        kind: PowerKind,
        left: u32,
    },
    /// The action was fired; the row shows "Rebooting…".
    Done(PowerKind),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Machine {
    pub phase: Phase,
    /// Bumped on every transition so a stale ticker notices it was superseded.
    pub generation: u64,
}

impl Machine {
    /// Start a countdown; another one that runs gives way to it. `false` when this one runs
    /// already or an action was fired.
    pub fn start(&mut self, kind: PowerKind) -> bool {
        match self.phase {
            Phase::Done(_) => return false,
            Phase::Counting { kind: k, .. } if k == kind => return false,
            _ => {}
        }
        self.phase = Phase::Counting { kind, left: COUNTDOWN_SECS };
        self.generation += 1;
        true
    }

    /// One second passed. `Some(kind)` when it reached zero and the action must run now.
    pub fn tick(&mut self) -> Option<PowerKind> {
        let Phase::Counting { kind, left } = self.phase else { return None };
        if left <= 1 {
            self.phase = Phase::Done(kind);
            self.generation += 1;
            Some(kind)
        } else {
            self.phase = Phase::Counting { kind, left: left - 1 };
            None
        }
    }

    /// "Now" / the hold shortcut: run the action immediately (also from `Idle`).
    pub fn fire_now(&mut self, kind: PowerKind) -> Option<PowerKind> {
        match self.phase {
            Phase::Done(_) => None,
            Phase::Idle | Phase::Counting { .. } => {
                self.phase = Phase::Done(kind);
                self.generation += 1;
                Some(kind)
            }
        }
    }

    pub fn cancel(&mut self) {
        if self.phase != Phase::Idle {
            self.phase = Phase::Idle;
            self.generation += 1;
        }
    }

    pub fn is_active(&self) -> bool {
        self.phase != Phase::Idle
    }
}

/// How many windows go.
pub fn note_text(windows: usize) -> String {
    match windows {
        0 => "No open windows.".into(),
        1 => "1 window will close.".into(),
        n => format!("{n} windows will close."),
    }
}

pub(crate) fn blocking(kind: PowerKind, inhibitors: &[Inhibitor]) -> Vec<&Inhibitor> {
    inhibitors.iter().filter(|i| kind != PowerKind::Logout && i.blocks() && i.affects("shutdown")).collect()
}

/// Who asks not to be interrupted; none for a log out, which nothing but niri does.
pub fn blocker_text(kind: PowerKind, inhibitors: &[Inhibitor]) -> Option<String> {
    let blockers = blocking(kind, inhibitors);
    let first = blockers.first()?;
    let why = if first.why.is_empty() { format!("{} is in the way", first.who) } else { format!("{}: {}", first.who, first.why) };
    Some(match blockers.len() {
        1 => format!("{why}."),
        n => format!("{why}, and {} more.", n - 1),
    })
}

// ── the entity ────────────────────────────────────────────────────────────────

/// Press-and-hold tracking (pure): a press arms a 600 ms timer; if the same press is still
/// held when it expires, the action fires and the click that follows the release is
/// swallowed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hold {
    /// Button currently held down, and the generation of that press.
    pub held: Option<(PowerKind, u64)>,
    gen_: u64,
    suppress_click: bool,
}

impl Hold {
    /// Mouse down; returns the press generation the timer must present to [`Hold::expire`].
    pub fn press(&mut self, kind: PowerKind) -> u64 {
        self.gen_ += 1;
        self.suppress_click = false;
        self.held = Some((kind, self.gen_));
        self.gen_
    }

    /// Mouse up. `true` when a press was being tracked.
    pub fn release(&mut self) -> bool {
        self.held.take().is_some()
    }

    /// The timer of press `gen_` elapsed: `true` if that press is still held (fire now).
    pub fn expire(&mut self, kind: PowerKind, gen_: u64) -> bool {
        if self.held == Some((kind, gen_)) {
            self.held = None;
            self.suppress_click = true;
            true
        } else {
            false
        }
    }

    /// A click arrived: `false` when it merely ends a hold that already fired.
    pub fn click_allowed(&mut self) -> bool {
        !std::mem::take(&mut self.suppress_click)
    }

    pub fn reset(&mut self) {
        *self = Self { gen_: self.gen_, ..Self::default() };
    }
}

pub struct PowerCountdown {
    pub(crate) ctx: PanelContext,
    machine: Machine,
    hold: Hold,
    /// Classic: in the narrow session menu, not in the footer of quick settings.
    pub(crate) compact: bool,
}

impl PowerCountdown {
    pub fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.niri, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.logind.state, |_, _, cx| cx.notify()).detach();
        Self { ctx, machine: Machine::default(), hold: Hold::default(), compact: true }
    }

    /// For the footer of the Classic quick settings: the buttons stand beside the words.
    pub(crate) fn wide(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        Self { compact: false, ..Self::new(ctx, cx) }
    }

    /// A countdown runs or its action was fired.
    pub fn active(&self) -> bool {
        self.machine.is_active()
    }

    /// Whose row the block takes the place of.
    pub fn kind(&self) -> Option<PowerKind> {
        match self.machine.phase {
            Phase::Idle => None,
            Phase::Counting { kind, .. } | Phase::Done(kind) => Some(kind),
        }
    }

    pub fn phase(&self) -> Phase {
        self.machine.phase
    }

    /// The button being held, if any (drives the 2 px fill).
    pub fn holding(&self) -> Option<(PowerKind, u64)> {
        self.hold.held
    }

    /// Start the countdown for `kind` (a click, or Enter in the session menu).
    pub fn begin(&mut self, kind: PowerKind, cx: &mut Context<Self>) {
        if !self.machine.start(kind) {
            return;
        }
        self.ctx.services.logind.handle.refresh_inhibitors();
        self.spawn_ticker(cx);
        cx.notify();
    }

    /// A click on the button; a click that ended a completed hold is swallowed.
    pub fn click(&mut self, kind: PowerKind, cx: &mut Context<Self>) {
        if self.hold.click_allowed() {
            self.begin(kind, cx);
        }
    }

    /// Mouse down on a row: start the 600 ms hold timer.
    pub fn press(&mut self, kind: PowerKind, cx: &mut Context<Self>) {
        if matches!(self.machine.phase, Phase::Done(_)) {
            return;
        }
        let gen_ = self.hold.press(kind);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(HOLD_MS)).await;
            this.update(cx, |this, cx| {
                if this.hold.expire(kind, gen_) {
                    this.fire(kind, cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Mouse up (inside or outside): the hold is over.
    pub fn release(&mut self, cx: &mut Context<Self>) {
        if self.hold.release() {
            cx.notify();
        }
    }

    /// Abort the countdown (Cancel, Escape, the panel closing).
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.hold.reset();
        self.machine.cancel();
        cx.notify();
    }

    /// Back to the starting row without side effects (panel closed).
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.cancel(cx);
    }

    pub(crate) fn fire(&mut self, kind: PowerKind, cx: &mut Context<Self>) {
        if let Some(kind) = self.machine.fire_now(kind) {
            run_power(&self.ctx, kind, cx);
        }
        cx.notify();
    }

    fn spawn_ticker(&mut self, cx: &mut Context<Self>) {
        let gen_ = self.machine.generation;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let keep_going = this
                    .update(cx, |this, cx| {
                        if this.machine.generation != gen_ {
                            return false;
                        }
                        if let Some(kind) = this.machine.tick() {
                            run_power(&this.ctx, kind, cx);
                            cx.notify();
                            return false;
                        }
                        // The generation only changes on transitions; ticks keep it.
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }
}

/// Execute an action: logind, or for a log out niri's `Quit` (no confirmation), which ends the
/// compositor and with it the session. Under `ASHD_FAKE_POWER=1` it is only logged.
pub fn run_power(ctx: &PanelContext, kind: PowerKind, cx: &gpui::App) {
    let fake = ashd_svc_logind::fake_power();
    if fake {
        tracing::warn!(target: "ashd::power", "ASHD_FAKE_POWER: {} requested (nothing is done)", kind.verb());
    }
    match kind {
        PowerKind::Logout if fake => {}
        PowerKind::Logout => ctx.shell.niri_action(Action::Quit { skip_confirmation: true }, cx),
        PowerKind::Reboot => ctx.services.logind.handle.reboot(),
        PowerKind::PowerOff => ctx.services.logind.handle.power_off(),
    }
}

impl Render for PowerCountdown {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl PowerCountdown {
    pub(crate) fn render_lumen(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let (kind, left) = match self.machine.phase {
            Phase::Idle => return div().into_any_element(),
            Phase::Counting { kind, left } => (kind, Some(left)),
            Phase::Done(kind) => (kind, None),
        };
        let name = kit::body(kind.doing(), cx).text_color(t.strong).font_weight(FontWeight::MEDIUM).flex_1();
        let right = match left {
            Some(left) => kit::num(format!("{left} s"), cx).text_color(t.strong).into_any_element(),
            None => ashd_ui::spinner("power-spin", 16., t.fg_muted).into_any_element(),
        };
        let head = div().flex().items_center().gap(px(12.)).child(icon(kind.icon(), 20.).flex_none().text_color(t.strong)).child(name).child(right);
        let block = div().flex().flex_col().flex_none().p(px(12.)).rounded(px(radius::row())).bg(t.line).child(head);
        let Some(left) = left else { return block.into_any_element() };

        // The line runs out over the second that begins now.
        let (from, to) = ((left + 1).min(COUNTDOWN_SECS) as f32 / COUNTDOWN_SECS as f32, left as f32 / COUNTDOWN_SECS as f32);
        let line = div().my(px(12.)).with_animation(SharedString::from(format!("power-line-{left}")), Animation::new(Duration::from_secs(1)), move |el, d| {
            el.child(light_line(from + (to - from) * d).immediate())
        });
        let windows = self.ctx.niri.read(cx).windows.len();
        let blocker = blocker_text(kind, &self.ctx.services.logind.state.read(cx).inhibitors);
        block
            .child(line)
            .child(kit::small(note_text(windows), cx))
            .children(blocker.map(|b| kit::small(b, cx)))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .mt(px(12.))
                    .child(kit::button("power-now", "Now").primary().small().on_click(cx.listener(move |this, _, _, cx| this.fire(kind, cx))))
                    .child(kit::button("power-cancel", "Cancel").small().on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown_runs_ten_seconds_then_fires() {
        let mut m = Machine::default();
        assert!(m.start(PowerKind::Reboot));
        assert!(!m.start(PowerKind::Reboot), "it runs already");
        for left in (1..COUNTDOWN_SECS).rev() {
            assert_eq!(m.tick(), None);
            assert_eq!(m.phase, Phase::Counting { kind: PowerKind::Reboot, left });
        }
        assert_eq!(m.tick(), Some(PowerKind::Reboot));
        assert_eq!(m.phase, Phase::Done(PowerKind::Reboot));
        assert_eq!(m.tick(), None, "fires once");
    }

    #[test]
    fn another_row_takes_the_countdown_over() {
        let mut m = Machine::default();
        m.start(PowerKind::Logout);
        m.tick();
        let gen_ = m.generation;
        assert!(m.start(PowerKind::PowerOff));
        assert_eq!(m.phase, Phase::Counting { kind: PowerKind::PowerOff, left: COUNTDOWN_SECS });
        assert_ne!(m.generation, gen_, "the old ticker stops");
        assert_eq!(m.fire_now(PowerKind::Reboot), Some(PowerKind::Reboot), "a held row fires itself, not the one that counts");
        assert!(!m.start(PowerKind::Logout), "too late");
    }

    #[test]
    fn cancel_returns_to_idle_and_supersedes_the_ticker() {
        let mut m = Machine::default();
        m.start(PowerKind::PowerOff);
        let gen_ = m.generation;
        m.tick();
        assert_eq!(m.generation, gen_, "ticks keep the generation");
        m.cancel();
        assert_eq!(m.phase, Phase::Idle);
        assert_ne!(m.generation, gen_, "a stale ticker must notice the cancel");
        assert_eq!(m.tick(), None);
        // and a new countdown starts clean
        assert!(m.start(PowerKind::Reboot));
        assert_eq!(m.phase, Phase::Counting { kind: PowerKind::Reboot, left: COUNTDOWN_SECS });
    }

    #[test]
    fn now_and_hold_fire_exactly_once() {
        let mut m = Machine::default();
        m.start(PowerKind::PowerOff);
        m.tick();
        assert_eq!(m.fire_now(PowerKind::PowerOff), Some(PowerKind::PowerOff));
        assert_eq!(m.fire_now(PowerKind::PowerOff), None);
        // hold from idle skips the countdown entirely
        let mut m = Machine::default();
        assert_eq!(m.fire_now(PowerKind::Reboot), Some(PowerKind::Reboot));
        assert_eq!(m.phase, Phase::Done(PowerKind::Reboot));
    }

    #[test]
    fn hold_fires_only_if_still_held_and_swallows_the_click() {
        let mut h = Hold::default();
        // quick click: press, release before the timer, click goes through
        let g1 = h.press(PowerKind::Reboot);
        assert!(h.release());
        assert!(!h.expire(PowerKind::Reboot, g1), "released early: the timer does nothing");
        assert!(h.click_allowed());
        // a long press: timer fires, the click after release is swallowed (once)
        let g2 = h.press(PowerKind::PowerOff);
        assert!(h.expire(PowerKind::PowerOff, g2));
        assert_eq!(h.held, None);
        h.release();
        assert!(!h.click_allowed());
        assert!(h.click_allowed(), "only that one click is swallowed");
        // a stale timer of an earlier press must not fire a later press
        let g3 = h.press(PowerKind::Reboot);
        h.release();
        let g4 = h.press(PowerKind::Reboot);
        assert!(!h.expire(PowerKind::Reboot, g3) && g3 != g4);
        assert!(h.expire(PowerKind::Reboot, g4));
        // reset forgets a pending hold
        let g5 = h.press(PowerKind::Reboot);
        h.reset();
        assert!(!h.expire(PowerKind::Reboot, g5));
    }

    #[test]
    fn note_lists_windows_and_blockers() {
        let blocker = Inhibitor {
            what: "shutdown".into(),
            who: "Octium".into(),
            why: "Saving browser state".into(),
            mode: "block".into(),
            ..Default::default()
        };
        let delay = Inhibitor { mode: "delay".into(), ..blocker.clone() };
        assert_eq!((note_text(13), note_text(1), note_text(0)), ("13 windows will close.".into(), "1 window will close.".into(), "No open windows.".into()), "Session");
        assert_eq!(blocker_text(PowerKind::Reboot, std::slice::from_ref(&delay)), None, "a delay does not block");
        assert_eq!(blocker_text(PowerKind::Reboot, std::slice::from_ref(&blocker)).as_deref(), Some("Octium: Saving browser state."));
        assert_eq!(blocker_text(PowerKind::PowerOff, &[blocker.clone(), blocker.clone()]).as_deref(), Some("Octium: Saving browser state, and 1 more."));
        assert_eq!(blocker_text(PowerKind::Logout, &[blocker]), None);
    }
}
