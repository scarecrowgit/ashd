//! "Stay awake": its row on the first page and its page, both made like the battery's: the row says
//! the state, the page is one pick with one line under it. The locks are logind's and the login
//! service holds them ([`ashd_svc_logind::awake`]); a choice that is not granted does not move, and
//! the line says why.

use std::time::Duration;

use gpui::{AnyElement, Context, IntoElement as _, ParentElement as _, Styled as _, Window, px};
use ashd_svc_logind::{Awake, AwakeState, LidSwitch};
use ashd_ui::{Icon, kit};

use crate::{QuickSettingsPanel, identity::duration, rows::sec};

/// The sentence of the row on the first page.
pub(crate) fn row_text(mode: Awake) -> &'static str {
    match mode {
        Awake::Off => "Off",
        Awake::Idle => "On",
        Awake::Lid => "On, also with the lid closed",
    }
}

pub(crate) fn icon(mode: Awake) -> Icon {
    if mode.lid() { Icon::AwakeLid } else { Icon::Awake }
}

/// What can be picked: without a lid there is no word of one.
fn choices(s: &AwakeState) -> &'static [(Awake, &'static str)] {
    const ALL: [(Awake, &str); 3] = [(Awake::Off, "Off"), (Awake::Idle, "On"), (Awake::Lid, "Lid closed too")];
    if s.lid.is_some() { &ALL } else { &ALL[..2] }
}

/// Closing the lid does something by itself.
fn lid_counts(l: &LidSwitch) -> bool {
    l.battery != "ignore" || !matches!(l.charger.as_str(), "" | "ignore")
}

/// The line under the pick: why the last choice was not granted, else what the present one means.
/// `lock`, `dark`: the shell's idle steps.
fn line(s: &AwakeState, lock: Option<Duration>, dark: Option<Duration>) -> String {
    if let Some(r) = &s.refused {
        return r.why.clone();
    }
    match s.mode {
        Awake::Off => match (lock.map(duration), dark.map(duration)) {
            (Some(l), Some(d)) => format!("Locks after {l}, goes dark after {d}."),
            (Some(l), None) => format!("Locks after {l}."),
            (None, Some(d)) => format!("Goes dark after {d}."),
            (None, None) => "The shell does not lock or go dark by itself.".into(),
        },
        Awake::Idle if s.lid.as_ref().is_some_and(lid_counts) => "Stays up and unlocked until you close the lid.".into(),
        Awake::Idle => "Stays up and unlocked until you turn it off.".into(),
        Awake::Lid => "Closing the lid does nothing: it stays up and unlocked.".into(),
    }
}

impl QuickSettingsPanel {
    pub(crate) fn awake_page(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let s = self.ctx.services.logind.state.read(cx).awake.clone();
        let idle = self.ctx.services.idle.state.read(cx).config;
        let choices = choices(&s);
        let at = choices.iter().position(|(m, _)| *m == s.mode).unwrap_or(0);
        let pick = kit::pick("awake-mode", at).items(choices.iter().map(|(_, name)| *name)).on_pick(cx.listener(move |this, i: &usize, _, _| {
            if let Some((mode, _)) = choices.get(*i) {
                this.ctx.services.logind.handle.set_awake(*mode);
            }
        }));
        let text = line(&s, idle.lock_after, idle.screen_off_after);
        vec![sec().pt(px(4.)).pb(px(8.)).child(pick).child(kit::meta(text, cx).mt(px(10.))).into_any_element()]
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_logind::Refused;

    use super::*;

    fn state(mode: Awake, lid: Option<(&str, &str)>) -> AwakeState {
        AwakeState { mode, lid: lid.map(|(b, c)| LidSwitch { battery: b.into(), charger: c.into(), docked: "ignore".into() }), ..Default::default() }
    }

    /// hosts/surface/power.nix
    const SURFACE: Option<(&str, &str)> = Some(("suspend-then-hibernate", "suspend"));

    #[test]
    fn the_row_says_the_state() {
        assert_eq!([Awake::Off, Awake::Idle, Awake::Lid].map(row_text), ["Off", "On", "On, also with the lid closed"]);
        assert_eq!([Awake::Off, Awake::Idle, Awake::Lid].map(icon), [Icon::Awake, Icon::Awake, Icon::AwakeLid]);
    }

    #[test]
    fn three_choices_or_two_without_a_lid() {
        let of = |lid| choices(&state(Awake::Off, lid)).iter().map(|c| c.0).collect::<Vec<_>>();
        assert_eq!(of(SURFACE), [Awake::Off, Awake::Idle, Awake::Lid]);
        assert_eq!(of(None), [Awake::Off, Awake::Idle]);
    }

    #[test]
    fn the_line_says_what_the_choice_means() {
        let m = |n: u64| Some(Duration::from_secs(n * 60));
        let l = |mode, lid| line(&state(mode, lid), m(5), m(7));
        assert_eq!(l(Awake::Off, SURFACE), "Locks after 5 min, goes dark after 7 min.");
        assert_eq!(line(&state(Awake::Off, None), None, None), "The shell does not lock or go dark by itself.");
        assert_eq!(l(Awake::Idle, SURFACE), "Stays up and unlocked until you close the lid.");
        assert_eq!(l(Awake::Idle, None), "Stays up and unlocked until you turn it off.");
        assert_eq!(l(Awake::Idle, Some(("ignore", ""))), "Stays up and unlocked until you turn it off.", "a lid that does nothing anyway");
        assert_eq!(l(Awake::Lid, SURFACE), "Closing the lid does nothing: it stays up and unlocked.");
    }

    #[test]
    fn a_refusal_stands_in_the_line() {
        let s = AwakeState { refused: Some(Refused { lid: true, why: "The system does not allow it.".into() }), ..state(Awake::Idle, SURFACE) };
        assert_eq!(line(&s, None, None), "The system does not allow it.");
        assert_eq!(choices(&s).iter().position(|c| c.0 == s.mode), Some(1), "the choice has not moved");
    }
}
