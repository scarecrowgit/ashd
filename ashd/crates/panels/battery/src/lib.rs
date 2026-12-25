//! Critical-battery card (board Polkit, view "battery") and the low-battery notices ([`low`]).
//!
//! Owner: polkit. Contract: ARCHITECTURE.md "Panels" — `BatteryPanel` is registered by
//! `ashd-shell` with `reg.register::<BatteryPanel>()`.
//!
//! Driven by the sysinfo service's battery sample (`/sys/class/power_supply`, every
//! sysinfo tick): when the system battery is discharging at or below
//! [`CRITICAL_PERCENT`], the white card opens over the scrim: "3%", "Sleeping in 52 s" with a
//! line that runs out, "Sleep now" and, when logind can, "Hibernate". Plugging in a
//! charger closes it and cancels the countdown; Escape / dismissing closes it and skips
//! the automatic sleep for this discharge (re-armed after the next charge). When the
//! countdown ends the session goes to sleep through logind (logged only under
//! `ASHD_FAKE_POWER=1`): it hibernates when logind can ([`auto_sleep`]; the card then
//! says "Hibernating in 60 s"), because a suspended laptop keeps drawing power and the last
//! 5 % do not last a night; it suspends otherwise. Once the machine was told to sleep, by a button
//! or by the countdown, the card stays away until it has really slept or the level has fallen
//! further ([`Watch::update`]). Hosts without a battery never see it.

mod classic;
pub mod low;

use std::time::{Duration, Instant};

use gpui::{
    App, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use ashd_shell_core::{ModalRank, ModalStyle, Panel, PanelContext, PanelId, Placement};
use ashd_svc_sysinfo::{BatteryInfo, BatteryStatus};
use ashd_svc_logind::LogindState;
use ashd_svc_powerprofiles::Profile;
use ashd_tokens::metrics::popup;
use ashd_ui::{kit, light_line, theme};

/// Discharging at or below this opens the dialog.
pub const CRITICAL_PERCENT: u8 = 5;
/// Countdown before the automatic sleep.
pub const GRACE: Duration = Duration::from_secs(60);
/// After the machine was told to sleep and did not, the level must fall by this much before the
/// card asks again.
pub const STEP: u8 = 2;
/// Suspended for at least this long: it slept. (The two clocks are read one after the other.)
const SLEPT: Duration = Duration::from_secs(1);

/// The countdown state machine (no GPUI; unit-tested).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Watch {
    /// Counting down to an automatic sleep.
    pub deadline: Option<Instant>,
    /// Dismissed during this discharge.
    pub dismissed: bool,
    /// The last battery level seen while critical.
    pub percent: Option<u8>,
    /// The machine was told to sleep, by a button or by the countdown.
    asked: Option<Asked>,
}

/// When the machine was told to sleep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Asked {
    percent: u8,
    /// [`time_asleep`] at that moment.
    asleep: Option<Duration>,
}

/// How long this machine has been suspended or hibernated since it booted. This says whether it
/// slept; logind's `PrepareForSleep(false)` does not, it is also sent when going to sleep failed.
fn time_asleep() -> Option<Duration> {
    let uptime = std::fs::read_to_string("/proc/uptime").ok()?;
    asleep_of(&uptime, ashd_shell_core::ages::monotonic_now())
}

/// `/proc/uptime` counts the time asleep, the monotonic clock does not.
fn asleep_of(uptime: &str, monotonic: Duration) -> Option<Duration> {
    let secs: f64 = uptime.split_whitespace().next()?.parse().ok()?;
    Some(Duration::try_from_secs_f64(secs).ok()?.saturating_sub(monotonic))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Nothing,
    /// The countdown ran out: suspend now.
    Sleep,
}

/// What the countdown does when it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoSleep {
    Suspend,
    Hibernate,
}

/// Hibernate when logind can: nothing is drawn from the battery then, so the session
/// survives until a charger turns up. Suspend is the fallback.
pub fn auto_sleep(can_hibernate: bool) -> AutoSleep {
    if can_hibernate { AutoSleep::Hibernate } else { AutoSleep::Suspend }
}

pub fn is_critical(b: Option<&BatteryInfo>) -> bool {
    b.is_some_and(|b| b.status == BatteryStatus::Discharging && b.percent <= CRITICAL_PERCENT)
}

impl Watch {
    /// A new battery sample; `asleep` is [`time_asleep`].
    ///
    /// Told to sleep, the card stays away until the machine has slept and woken, the level has
    /// fallen by [`STEP`], or a charger was there. A machine that fails to sleep is therefore asked
    /// at 5, 3 and 1 % at most, never in a circle: without real sleep only a new low brings the
    /// card back.
    pub fn update(&mut self, battery: Option<&BatteryInfo>, asleep: Option<Duration>, now: Instant) {
        // A sample that does not know (no battery read, "Unknown") is not a charger.
        if battery.is_some_and(|b| b.status != BatteryStatus::Discharging && (b.plugged() || b.charging() || b.status == BatteryStatus::Full)) {
            self.dismissed = false;
            self.asked = None;
        }
        let Some(b) = battery.filter(|b| is_critical(Some(b))) else {
            self.deadline = None;
            self.percent = None;
            return;
        };
        self.percent = Some(b.percent);
        if let Some(a) = self.asked {
            let slept = a.asleep.zip(asleep).is_some_and(|(then, now)| now.saturating_sub(then) >= SLEPT);
            if slept || b.percent.saturating_add(STEP) <= a.percent {
                self.asked = None;
            }
        }
        if self.deadline.is_none() && !self.dismissed && self.asked.is_none() {
            self.deadline = Some(now + GRACE);
        }
    }

    /// Advance the clock.
    pub fn tick(&mut self, now: Instant) -> Tick {
        if self.deadline.is_some_and(|d| now >= d) { Tick::Sleep } else { Tick::Nothing }
    }

    /// The machine is told to sleep now.
    pub fn sleep_asked(&mut self, asleep: Option<Duration>) {
        self.deadline = None;
        self.asked = Some(Asked { percent: self.percent.unwrap_or(0), asleep });
    }

    /// The user closed the dialog: no automatic sleep during this discharge.
    pub fn dismiss(&mut self) {
        self.deadline = None;
        self.dismissed = true;
    }

    /// The dialog should be on screen.
    pub fn visible(&self) -> bool {
        self.deadline.is_some()
    }

    /// What is left of the countdown, 1 to 0: the length of the line.
    pub fn share(&self, now: Instant) -> f32 {
        self.deadline.map_or(0., |d| d.saturating_duration_since(now).as_secs_f32() / GRACE.as_secs_f32()).min(1.)
    }

    /// Whole seconds left (rounded up).
    pub fn remaining(&self, now: Instant) -> u64 {
        self.deadline.map(|d| d.saturating_duration_since(now).as_secs_f64().ceil() as u64).unwrap_or(0)
    }
}

/// The card's two sentences and whether a countdown runs under them.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Words {
    heading: String,
    sentence: &'static str,
    counting: bool,
}

/// What the end of the countdown will do, from what logind can.
fn words(can_hibernate: bool, can_suspend: bool, remaining: u64) -> Words {
    let (heading, sentence, counting) = match (can_hibernate, can_suspend) {
        (true, _) => (format!("Hibernating in {remaining} s"), "Plug in a charger to stop this.", true),
        (false, true) => (format!("Sleeping in {remaining} s"), "Plug in a charger to stop this.", true),
        (false, false) => ("Plug in a charger".into(), "This computer cannot go to sleep by itself.", false),
    };
    Words { heading, sentence, counting }
}

/// Suspend works, or logind has not said that it does not.
fn can_suspend(l: &LogindState) -> bool {
    l.can_suspend || !l.available
}

/// Panel state (fm rule: everything this region needs lives here).
pub struct BatteryPanelState {
    pub watch: Watch,
    pub notices: low::Notices,
    /// The last toast button seen ([`ashd_svc_notifications::InvokedAction::seq`]).
    handled: u64,
    focus: FocusHandle,
    ticking: bool,
}

pub struct BatteryPanel {
    pub ctx: PanelContext,
    pub state: BatteryPanelState,
}

impl BatteryPanel {
    fn is_open(&self, cx: &App) -> bool {
        self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID)
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let battery = self.ctx.services.sysinfo.state.read(cx).battery.clone();
        self.state.watch.update(battery.as_ref(), time_asleep(), Instant::now());
        let change = self.state.notices.update(battery.as_ref(), self.state.watch.visible());
        if change.withdraw {
            for id in low::posted(&self.ctx.services.notifications.state.read(cx).notifications) {
                tracing::info!("battery: the notice is out of date, withdrawn");
                self.ctx.services.notifications.handle.dismiss(id);
            }
        }
        if let (Some(level), Some(b)) = (change.post, &battery) {
            let saver = low::can_save(self.ctx.services.power_profiles.state.read(cx));
            tracing::info!("battery at {} %: {level:?} notice", b.percent);
            self.ctx.services.notifications.handle.post(low::notice(level, b, saver));
        }
        self.apply(cx);
    }

    /// "Turn on Saver" on the notice.
    fn on_toast_button(&mut self, cx: &mut Context<Self>) {
        let Some(a) = self.ctx.services.notifications.state.read(cx).last_action.clone().filter(|a| a.seq > self.state.handled) else {
            return;
        };
        self.state.handled = a.seq;
        if a.app_name == low::APP && a.tag.as_deref() == Some(low::TAG) && a.key == low::SAVER_KEY {
            self.ctx.services.power_profiles.handle.set(Profile::PowerSaver);
        }
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        let open = self.is_open(cx);
        if self.state.watch.visible() {
            if !open {
                self.ctx.shell.open_modal(Self::ID, None, cx);
            }
            self.start_ticking(cx);
        } else if open {
            self.ctx.shell.close_modal(cx);
        }
        cx.notify();
    }

    /// 1 s timer while a countdown runs (re-render + automatic sleep).
    fn start_ticking(&mut self, cx: &mut Context<Self>) {
        if self.state.ticking {
            return;
        }
        self.state.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let go_on = this
                    .update(cx, |this, cx| {
                        if this.state.watch.tick(Instant::now()) == Tick::Sleep {
                            this.sleep(cx);
                        }
                        cx.notify();
                        let go_on = this.state.watch.visible();
                        this.state.ticking = go_on;
                        go_on
                    })
                    .unwrap_or(false);
                if !go_on {
                    break;
                }
            }
        })
        .detach();
    }

    /// The countdown ran out.
    fn sleep(&mut self, cx: &mut Context<Self>) {
        match auto_sleep(self.ctx.services.logind.state.read(cx).can_hibernate) {
            AutoSleep::Suspend => self.suspend(cx),
            AutoSleep::Hibernate => self.hibernate(cx),
        }
    }

    fn suspend(&mut self, cx: &mut Context<Self>) {
        self.close_to_sleep("suspend", cx);
        self.ctx.services.logind.handle.suspend();
    }

    fn hibernate(&mut self, cx: &mut Context<Self>) {
        self.close_to_sleep("hibernate", cx);
        self.ctx.services.logind.handle.hibernate();
    }

    /// The machine is about to be told to sleep, by a button or by the countdown.
    fn close_to_sleep(&mut self, how: &str, cx: &mut Context<Self>) {
        if ashd_svc_logind::fake_power() {
            tracing::warn!(target: "ashd::power", "ASHD_FAKE_POWER: critical battery {how} (nothing is done)");
        }
        self.state.watch.sleep_asked(time_asleep());
        if self.is_open(cx) {
            self.ctx.shell.close_modal(cx);
        }
    }
}

impl Panel for BatteryPanel {
    const ID: PanelId = PanelId("battery");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle::SCRIM);
    /// Over a polkit request, which comes back afterwards; a popup only covers the card.
    const RANK: ModalRank = ModalRank::Alarm;

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.services.sysinfo.state, |this, _, cx| this.sync(cx)).detach();
        cx.observe(&ctx.services.logind.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.notifications.state, |this, _, cx| this.on_toast_button(cx)).detach();
        let state = BatteryPanelState {
            watch: Watch::default(),
            notices: low::Notices::default(),
            handled: 0,
            focus: cx.focus_handle(),
            ticking: false,
        };
        Self { ctx, state }
    }

    /// Tab goes to the buttons; until then no key does anything (the card comes up while one
    /// types), except Escape.
    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.focus.focus(window, cx);
    }

    /// The countdown may have ended, or a charger come, while something covered the card.
    fn still_wanted(&self, _cx: &App) -> bool {
        self.state.watch.visible()
    }

    fn on_close(&mut self, _cx: &mut Context<Self>) {
        // The card itself was dismissed (Escape, a click beside it, `ashd dismiss`): skip the
        // automatic sleep this time. Covered by a popup or the overview it is only set aside and
        // the countdown goes on.
        if self.state.watch.visible() {
            self.state.watch.dismiss();
        }
    }
}

impl Render for BatteryPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl BatteryPanel {
    pub(crate) fn render_lumen(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = div().size_full().flex().items_center().justify_center();
        if !self.state.watch.visible() {
            return root;
        }
        let logind = self.ctx.services.logind.state.read(cx).clone();
        let now = Instant::now();
        let percent = self.state.watch.percent.unwrap_or(0);
        let words = words(logind.can_hibernate, can_suspend(&logind), self.state.watch.remaining(now));
        let muted = theme(cx).now_muted;
        let sleep = can_suspend(&logind).then(|| {
            kit::button("battery-sleep", "Sleep now").primary().on_white().on_click(cx.listener(|this, _, _, cx| this.suspend(cx)))
        });
        let hibernate = logind.can_hibernate.then(|| {
            kit::button("battery-hibernate", "Hibernate").on_white().on_click(cx.listener(|this, _, _, cx| this.hibernate(cx)))
        });
        root.child(
            kit::focus_scope(kit::now_card(cx))
                .track_focus(&self.state.focus)
                .w(px(popup::DIALOG_W))
                // 24 and the border the board has around it, which is white too.
                .p(px(25.))
                .child(kit::now_strong(kit::display(format!("{percent}%"), cx), cx))
                .child(kit::now_strong(kit::heading(words.heading, cx), cx).mt(px(14.)))
                .child(kit::body(words.sentence, cx).mt(px(4.)).text_color(muted))
                // Something can be done: the time left, and the buttons.
                .when(words.counting, |d| {
                    d.child(div().mt(px(18.)).mb(px(20.)).child(light_line(self.state.watch.share(now)).on_white()))
                        .child(div().flex().gap(px(8.)).children(sleep).children(hibernate))
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Time asleep of a machine that does not sleep in the test.
    const AWAKE: Option<Duration> = Some(Duration::from_secs(1000));

    fn bat(percent: u8, status: BatteryStatus) -> Option<BatteryInfo> {
        Some(BatteryInfo { percent, status, ..Default::default() })
    }

    #[test]
    fn counts_down_only_when_discharging_and_critical() {
        let t0 = Instant::now();
        let mut w = Watch::default();
        w.update(None, AWAKE, t0);
        assert!(!w.visible());
        w.update(bat(30, BatteryStatus::Discharging).as_ref(), AWAKE, t0);
        assert!(!w.visible());
        w.update(bat(4, BatteryStatus::Charging).as_ref(), AWAKE, t0);
        assert!(!w.visible());
        w.update(bat(5, BatteryStatus::Discharging).as_ref(), AWAKE, t0);
        assert!(w.visible());
        assert_eq!(w.remaining(t0), 60);
        assert_eq!(w.percent, Some(5));
        // a later sample keeps the deadline
        w.update(bat(4, BatteryStatus::Discharging).as_ref(), AWAKE, t0 + Duration::from_secs(10));
        assert_eq!(w.remaining(t0 + Duration::from_secs(10)), 50);
        assert_eq!(w.tick(t0 + Duration::from_secs(59)), Tick::Nothing);
        assert_eq!(w.tick(t0 + Duration::from_secs(60)), Tick::Sleep);
    }

    /// Counting down at `percent`, then told to sleep.
    fn asked_at(percent: u8, t0: Instant) -> Watch {
        let mut w = Watch::default();
        w.update(bat(percent, BatteryStatus::Discharging).as_ref(), AWAKE, t0);
        assert!(w.visible());
        w.sleep_asked(AWAKE);
        assert!(!w.visible());
        w
    }

    #[test]
    fn told_to_sleep_the_card_stays_away_while_the_machine_is_awake() {
        // FIXES 24: it came back with the next sample
        let t0 = Instant::now();
        let mut w = asked_at(5, t0);
        for (secs, percent) in [(0, 5), (2, 5), (600, 4), (3600, 4), (3601, 5)] {
            w.update(bat(percent, BatteryStatus::Discharging).as_ref(), AWAKE, t0 + Duration::from_secs(secs));
            assert!(!w.visible(), "{percent} % after {secs} s");
        }
        // neither a failed read nor an "Unknown" is a charger
        w.update(None, AWAKE, t0);
        w.update(bat(5, BatteryStatus::Unknown).as_ref(), AWAKE, t0);
        w.update(bat(5, BatteryStatus::Discharging).as_ref(), AWAKE, t0);
        assert!(!w.visible());
        // nor does an unreadable clock count as sleep
        w.update(bat(5, BatteryStatus::Discharging).as_ref(), None, t0);
        assert!(!w.visible());
    }

    #[test]
    fn after_real_sleep_or_on_a_charger_it_asks_again() {
        let t0 = Instant::now();
        let mut w = asked_at(5, t0);
        w.update(bat(5, BatteryStatus::Discharging).as_ref(), Some(Duration::from_secs(1030)), t0);
        assert_eq!((w.visible(), w.remaining(t0)), (true, 60), "slept for 30 s");
        let mut w = asked_at(5, t0);
        w.update(bat(5, BatteryStatus::Charging).as_ref(), AWAKE, t0);
        w.update(bat(5, BatteryStatus::Discharging).as_ref(), AWAKE, t0);
        assert!(w.visible());
    }

    #[test]
    fn a_machine_that_cannot_sleep_is_asked_three_times_at_most() {
        let t0 = Instant::now();
        let mut w = Watch::default();
        let mut asked = Vec::new();
        for percent in (0..=5).rev() {
            for _ in 0..1000 {
                w.update(bat(percent, BatteryStatus::Discharging).as_ref(), AWAKE, t0);
                if w.visible() {
                    asked.push(percent);
                    w.sleep_asked(AWAKE);
                }
            }
        }
        assert_eq!(asked, [5, 3, 1]);
    }

    #[test]
    fn time_asleep_is_what_the_monotonic_clock_missed() {
        assert_eq!(asleep_of("5000.50 1234.00\n", Duration::from_secs(4000)), Some(Duration::from_millis(1_000_500)));
        assert_eq!(asleep_of("4000.00 1.00\n", Duration::from_millis(4_000_009)), Some(Duration::ZERO));
        assert_eq!(asleep_of("", Duration::ZERO), None);
        assert!(time_asleep().is_some());
    }

    #[test]
    fn the_line_runs_out_with_the_countdown() {
        // Polkit.dc.html "battery": 52 s left, the line at 86 %
        let t0 = Instant::now();
        let mut w = Watch::default();
        assert_eq!(w.share(t0), 0.);
        w.update(bat(3, BatteryStatus::Discharging).as_ref(), AWAKE, t0);
        assert_eq!(w.share(t0), 1.);
        assert!((w.share(t0 + Duration::from_secs(8)) - 0.866).abs() < 0.001);
    }

    #[test]
    fn the_card_says_what_will_happen() {
        let w = words(false, true, 52);
        assert_eq!((w.heading.as_str(), w.sentence, w.counting), ("Sleeping in 52 s", "Plug in a charger to stop this.", true));
        assert_eq!(words(true, true, 9).heading, "Hibernating in 9 s");
        let none = words(false, false, 52);
        assert_eq!((none.heading.as_str(), none.counting), ("Plug in a charger", false), "nothing will happen: no countdown");
    }

    #[test]
    fn the_countdown_hibernates_when_logind_can() {
        assert_eq!(auto_sleep(true), AutoSleep::Hibernate);
        assert_eq!(auto_sleep(false), AutoSleep::Suspend);
    }

    #[test]
    fn plugging_in_cancels_and_dismiss_lasts_until_charging() {
        let t0 = Instant::now();
        let mut w = Watch::default();
        w.update(bat(3, BatteryStatus::Discharging).as_ref(), AWAKE, t0);
        assert!(w.visible());
        w.update(bat(3, BatteryStatus::Charging).as_ref(), AWAKE, t0);
        assert!(!w.visible());
        assert_eq!(w.tick(t0 + GRACE), Tick::Nothing);

        w.update(bat(3, BatteryStatus::Discharging).as_ref(), AWAKE, t0);
        w.dismiss();
        assert!(!w.visible());
        w.update(bat(2, BatteryStatus::Discharging).as_ref(), AWAKE, t0);
        assert!(!w.visible(), "dismissed for this discharge");
        w.update(bat(2, BatteryStatus::Charging).as_ref(), AWAKE, t0);
        w.update(bat(2, BatteryStatus::Discharging).as_ref(), AWAKE, t0);
        assert!(w.visible(), "re-armed after charging");
    }
}
