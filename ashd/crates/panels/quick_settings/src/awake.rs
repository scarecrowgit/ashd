//! "Stay awake": a row of the first page with its pick in it. The locks are logind's and the login
//! service holds them ([`ashd_svc_logind::awake`]); a choice that is not granted does not move, and
//! the line under the name says why.

use gpui::{Context, Styled as _, px};
use ashd_svc_logind::{Awake, AwakeState};
use ashd_ui::{Icon, kit};

use crate::QuickSettingsPanel;

/// One segment of the pick.
const SEGMENT_W: f32 = 48.0;

/// The line under the name: why the last choice was not granted, else what the present one does.
fn line(s: &AwakeState) -> String {
    match (&s.refused, s.mode) {
        (Some(r), _) => r.why.clone(),
        (_, Awake::Off) => "Off".into(),
        (_, Awake::Idle) => "On".into(),
        (_, Awake::Lid) => "Also with the lid closed".into(),
    }
}

pub(crate) fn icon(mode: Awake) -> Icon {
    if mode.lid() { Icon::AwakeLid } else { Icon::Awake }
}

/// What can be picked: without a lid there is no word of one.
pub(crate) fn choices(s: &AwakeState) -> &'static [(Awake, &'static str)] {
    const ALL: [(Awake, &str); 3] = [(Awake::Off, "Off"), (Awake::Idle, "On"), (Awake::Lid, "Lid")];
    if s.lid.is_some() { &ALL } else { &ALL[..2] }
}

impl QuickSettingsPanel {
    pub(crate) fn awake_row(&self, cx: &mut Context<Self>) -> kit::Setting {
        let s = self.ctx.services.logind.state.read(cx).awake.clone();
        let choices = choices(&s);
        let at = choices.iter().position(|(m, _)| *m == s.mode).unwrap_or(0);
        let pick = kit::pick("awake-pick", at)
            .in_row()
            .items(choices.iter().map(|(_, name)| *name))
            .w(px(SEGMENT_W * choices.len() as f32))
            .on_pick(cx.listener(move |this, i: &usize, _, _| {
                if let Some((mode, _)) = choices.get(*i) {
                    this.ctx.services.logind.handle.set_awake(*mode);
                }
            }));
        kit::setting("awake", "Stay awake").icon(icon(s.mode)).sub(line(&s)).control(pick)
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_logind::{LidSwitch, Refused};

    use super::*;

    fn state(mode: Awake, lid: bool) -> AwakeState {
        AwakeState { mode, lid: lid.then(LidSwitch::default), ..Default::default() }
    }

    #[test]
    fn the_line_says_what_the_choice_does() {
        let of = |mode| line(&state(mode, true));
        assert_eq!([Awake::Off, Awake::Idle, Awake::Lid].map(of), ["Off", "On", "Also with the lid closed"]);
        assert_eq!([Awake::Off, Awake::Idle, Awake::Lid].map(icon), [Icon::Awake, Icon::Awake, Icon::AwakeLid]);
    }

    #[test]
    fn three_choices_or_two_without_a_lid() {
        let of = |lid| choices(&state(Awake::Off, lid)).iter().map(|c| c.0).collect::<Vec<_>>();
        assert_eq!(of(true), [Awake::Off, Awake::Idle, Awake::Lid]);
        assert_eq!(of(false), [Awake::Off, Awake::Idle]);
    }

    #[test]
    fn a_refusal_stands_in_the_line() {
        let s = AwakeState { refused: Some(Refused { lid: true, why: "Not allowed by the system.".into() }), ..state(Awake::Idle, true) };
        assert_eq!(line(&s), "Not allowed by the system.");
        assert_eq!(choices(&s).iter().position(|c| c.0 == s.mode), Some(1), "the choice has not moved");
    }
}
