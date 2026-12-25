//! "Stay awake": its row on the first page and its page. The locks are logind's and the login
//! service holds them ([`ashd_svc_logind::awake`]); what was not granted is off here, with the
//! reason in its row.

use std::time::Duration;

use gpui::{AnyElement, Context, IntoElement as _, ParentElement as _, Styled as _, Window, px};
use ashd_svc_logind::{Awake, AwakeState, LidSwitch};
use ashd_ui::{Icon, kit, theme};

use crate::{QuickSettingsPanel, identity::duration, rows::sec};

/// The sentence of the row on the first page.
pub(crate) fn row_text(s: &AwakeState) -> String {
    match (&s.refused, s.mode) {
        (Some(r), Awake::Off) => r.why.clone(),
        (_, Awake::Off) => "Off".into(),
        (_, Awake::Idle) => "Until you turn it off".into(),
        (_, Awake::Lid) => "Also with the lid closed".into(),
    }
}

pub(crate) fn icon(mode: Awake) -> Icon {
    if mode.lid() { Icon::AwakeLid } else { Icon::Awake }
}

/// Headline and sentence of the page. `lock`, `dark`: the shell's idle steps.
fn page_text(mode: Awake, lock: Option<Duration>, dark: Option<Duration>) -> (&'static str, String) {
    if mode.on() {
        return ("Awake until you turn it off", "It does not lock, go dark or sleep by itself.".into());
    }
    let text = match (lock.map(duration), dark.map(duration)) {
        (Some(l), Some(d)) => format!("It locks after {l} and goes dark after {d}."),
        (Some(l), None) => format!("It locks after {l}."),
        (None, Some(d)) => format!("It goes dark after {d}."),
        (None, None) => "It neither locks nor goes dark by itself.".into(),
    };
    ("Rests when left alone", text)
}

/// What logind's word for an action means for the laptop.
fn action(word: &str) -> String {
    match word {
        "ignore" => "nothing happens".into(),
        "suspend" | "suspend-then-hibernate" | "hybrid-sleep" | "sleep" => "the laptop sleeps".into(),
        "hibernate" => "the laptop hibernates".into(),
        "poweroff" | "halt" => "the laptop shuts down".into(),
        "reboot" | "soft-reboot" | "kexec" | "factory-reset" | "secure-attention-key" => "the laptop restarts".into(),
        "lock" => "the laptop locks".into(),
        other => format!("logind does \"{other}\""),
    }
}

/// What closing the lid does without the switch: "Without it the laptop sleeps, on the charger too;
/// with an external screen nothing happens."
fn lid_text(l: &LidSwitch) -> String {
    let battery = action(if l.battery.is_empty() { "suspend" } else { &l.battery });
    let charger = if l.charger.is_empty() { battery.clone() } else { action(&l.charger) };
    let docked = if l.docked.is_empty() { battery.clone() } else { action(&l.docked) };
    let mut s = format!("Without it, {battery} when you close the lid");
    if charger == battery {
        s.push_str(", on the charger too");
    } else {
        s.push_str(&format!("; on the charger {charger}"));
    }
    if docked != battery {
        s.push_str(&format!("; with an external screen {docked}"));
    }
    s + "."
}

impl QuickSettingsPanel {
    pub(crate) fn awake_page(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let s = self.ctx.services.logind.state.read(cx).awake.clone();
        let idle = self.ctx.services.idle.state.read(cx).config;
        let t = theme(cx).clone();
        let (head, text) = page_text(s.mode, idle.lock_after, idle.screen_off_after);
        let mut top = sec().pt(px(4.)).pb(px(16.)).child(kit::title(head, cx)).child(kit::body(text, cx).text_color(t.fg_muted).mt(px(4.)));
        if let Some(r) = s.refused.as_ref().filter(|r| !r.lid) {
            top = top.child(kit::small(r.why.clone(), cx).text_color(t.strong).mt(px(8.)));
        }
        let mut out = vec![top.into_any_element()];
        let Some(lid) = &s.lid else { return out };

        let on = s.mode.lid();
        let sub = match s.refused.as_ref().filter(|r| r.lid) {
            Some(r) => r.why.clone(),
            None if on => "Closing it changes nothing".into(),
            None => "Off".into(),
        };
        let switch = kit::toggle("awake-lid", on).on_change(cx.listener(|this, on: &bool, _, _| {
            // The lid's switch brings the other one with it, and leaves it on.
            this.ctx.services.logind.handle.set_awake(if *on { Awake::Lid } else { Awake::Idle });
        }));
        out.push(kit::setting("awake-lid-row", "Also with the lid closed").icon(Icon::AwakeLid).sub(sub).control(switch).into_any_element());
        let words = if on { "It then runs on in a bag as well: warm, and not locked.".into() } else { lid_text(lid) };
        out.push(sec().pt(px(0.)).pb(px(8.)).child(kit::meta(words, cx).pl(px(34.))).into_any_element());
        out
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_logind::Refused;

    use super::*;

    #[test]
    fn the_row_says_what_is_on_or_why_not() {
        let s = |mode, refused| AwakeState { mode, refused, ..Default::default() };
        let no = |lid| Some(Refused { lid, why: "The system does not allow it.".into() });
        assert_eq!(row_text(&s(Awake::Off, None)), "Off");
        assert_eq!(row_text(&s(Awake::Idle, None)), "Until you turn it off");
        assert_eq!(row_text(&s(Awake::Lid, None)), "Also with the lid closed");
        assert_eq!(row_text(&s(Awake::Off, no(false))), "The system does not allow it.");
        assert_eq!(row_text(&s(Awake::Idle, no(true))), "Until you turn it off", "the lid's refusal stands in the lid's row");
        assert_eq!((icon(Awake::Off), icon(Awake::Idle), icon(Awake::Lid)), (Icon::Awake, Icon::Awake, Icon::AwakeLid));
    }

    #[test]
    fn the_page_says_what_happens_otherwise() {
        let m = |n: u64| Some(Duration::from_secs(n * 60));
        assert_eq!(page_text(Awake::Off, m(5), m(7)).1, "It locks after 5 min and goes dark after 7 min.");
        assert_eq!(page_text(Awake::Off, None, m(7)).1, "It goes dark after 7 min.");
        assert_eq!(page_text(Awake::Off, None, None).1, "It neither locks nor goes dark by itself.");
        assert_eq!(page_text(Awake::Lid, m(5), m(7)).0, "Awake until you turn it off");
    }

    #[test]
    fn what_the_lid_does_on_this_machine() {
        let l = |b: &str, c: &str, d: &str| lid_text(&LidSwitch { battery: b.into(), charger: c.into(), docked: d.into() });
        // hosts/surface/power.nix
        assert_eq!(
            l("suspend-then-hibernate", "suspend", "ignore"),
            "Without it, the laptop sleeps when you close the lid, on the charger too; with an external screen nothing happens."
        );
        assert_eq!(l("suspend", "", "suspend"), "Without it, the laptop sleeps when you close the lid, on the charger too.");
        assert_eq!(l("suspend", "lock", "ignore"), "Without it, the laptop sleeps when you close the lid; on the charger the laptop locks; with an external screen nothing happens.");
    }
}
