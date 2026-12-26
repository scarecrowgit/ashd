//! "Stay awake" in the old one-page quick settings. 08ac11d had no such row: it is drawn as its
//! theme row (a bordered row, a name over a small caps caption) with the pick of its Night light
//! section. What can be picked, the locks and the reason of a refusal are [`crate::awake`]'s.

use gpui::{Context, Div, InteractiveElement as _, KeyDownEvent, ParentElement as _, Styled as _, div, prelude::FluentBuilder as _, px};
use ashd_svc_logind::{Awake, AwakeState};
use ashd_tokens::metrics;
use ashd_ui::{icon, label, segmented, theme};

use crate::{QuickSettingsPanel, awake};

/// The caption: why the last choice was not granted, else what the present one does.
fn caption(s: &AwakeState) -> (String, bool) {
    match (&s.refused, s.mode) {
        (Some(r), _) => (r.why.trim_end_matches('.').to_string(), true),
        (_, Awake::Off) => ("off".into(), false),
        (_, Awake::Idle) => ("on".into(), false),
        (_, Awake::Lid) => ("also with the lid closed".into(), false),
    }
}

impl QuickSettingsPanel {
    pub(crate) fn classic_awake_row(&self, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let s = self.ctx.services.logind.state.read(cx).awake.clone();
        let choices = awake::choices(&s);
        let at = choices.iter().position(|(m, _)| *m == s.mode).unwrap_or(0);
        let (text, refused) = caption(&s);
        let handle = self.ctx.services.logind.handle.clone();
        let (by_key, by_click) = (handle.clone(), handle);
        let pick = segmented("qs-awake", choices.iter().map(|c| c.1), at, move |i, _, _| by_click.set_awake(choices[*i].0), cx)
            .tab_index(0)
            .focus_visible({
                let fg = t.fg;
                move |s| s.border_color(fg)
            })
            .on_key_down(move |ev: &KeyDownEvent, _, cx| {
                let to = match ev.keystroke.key.as_str() {
                    "left" => at.checked_sub(1),
                    "right" => Some(at + 1),
                    _ => return,
                };
                cx.stop_propagation();
                if let Some((mode, _)) = to.and_then(|i| choices.get(i)) {
                    by_key.set_awake(*mode);
                }
            });
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(8.))
            .border_1()
            .border_color(t.line)
            .rounded(t.radius_control)
            .child(icon(awake::icon(s.mode), 15.).text_color(t.fg))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().font_family(t.font_sans.clone()).text_size(px(metrics::type_scale::UI.0)).text_color(t.fg).child("Stay awake"))
                    .child(label(text, cx).text_size(px(10.)).when(refused, |d| d.text_color(t.warn)).truncate()),
            )
            .child(pick)
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_logind::Refused;

    use super::*;

    #[test]
    fn captions() {
        let of = |mode| caption(&AwakeState { mode, ..Default::default() });
        assert_eq!([Awake::Off, Awake::Idle, Awake::Lid].map(of), [("off".into(), false), ("on".into(), false), ("also with the lid closed".into(), false)]);
        let s = AwakeState { refused: Some(Refused { lid: true, why: "Not allowed by the system.".into() }), ..Default::default() };
        assert_eq!(caption(&s), ("Not allowed by the system".into(), true));
    }
}
