//! The countdown before Lumen (det-13): it replaces the row it was started from, in the footer of
//! quick settings (wide) and in the session menu (compact), and the 40×40 buttons of the footer.
//! What counts, holds and fires is [`crate::power`].

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, Context, Div, ElementId, Entity, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, SharedString, StatefulInteractiveElement as _, Stateful,
    Styled as _, Window, div, percentage, prelude::FluentBuilder as _, px, relative,
};
use ashd_svc_logind::Inhibitor;
use ashd_tokens::metrics;
use ashd_ui::{Icon, hover_ring, hover_wash, icon, label, theme};

use crate::power::{COUNTDOWN_SECS, HOLD_MS, Phase, PowerCountdown, PowerKind, blocking};

/// The note under the countdown bar: windows that will close and what blocks the action.
fn note(kind: PowerKind, windows: usize, inhibitors: &[Inhibitor]) -> String {
    let mut parts = vec![match windows {
        0 => "no open windows".to_string(),
        1 => "1 window will close".to_string(),
        n => format!("{n} windows will close"),
    }];
    let blockers = blocking(kind, inhibitors);
    if let Some(first) = blockers.first() {
        let mut s = if first.why.is_empty() { format!("{} blocks it", first.who) } else { format!("{}: {}", first.who, first.why) };
        if blockers.len() > 1 {
            s.push_str(&format!(" (+{} more)", blockers.len() - 1));
        }
        parts.push(s);
    }
    parts.push("esc cancels".into());
    parts.join(" · ")
}

impl PowerCountdown {
    pub(crate) fn render_classic(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let (kind, left, done) = match self.phase() {
            Phase::Idle => return div().into_any_element(),
            Phase::Counting { kind, left } => (kind, left, false),
            Phase::Done(kind) => (kind, 0, true),
        };
        let tint = if kind == PowerKind::PowerOff { t.err } else { t.accent };

        if done {
            // "Rebooting…" with a spinner (mockup `isDone`).
            return div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    icon(Icon::Spinner, 12.)
                        .text_color(t.accent)
                        .with_animation(
                            "power-spin",
                            Animation::new(Duration::from_millis(800)).repeat(),
                            |el, d| el.with_rotation(percentage(d)),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .font_family(t.font_sans.clone())
                        .text_size(px(metrics::type_scale::BODY.0))
                        .text_color(t.fg)
                        .child(format!("{}…", kind.doing())),
                )
                .into_any_element();
        }

        let windows = self.ctx.niri.read(cx).windows.len();
        let inhibitors = self.ctx.services.logind.state.read(cx).inhibitors.clone();
        let note = note(kind, windows, &inhibitors);
        let entity = cx.entity();

        let button = |id: &'static str, text: SharedString, primary: bool| -> Stateful<Div> {
            let mut b = div()
                .id(id)
                .h(px(28.))
                .px(px(12.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .border_1()
                .rounded(t.radius_control)
                .font_family(t.font_sans.clone())
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer();
            // The hover fill is a layer under the label, eased in over 80 ms.
            let r = (t.radius_control - px(1.)).max(px(0.));
            if primary {
                b = b
                    .border_color(tint)
                    .bg(tint)
                    .text_color(t.on_accent)
                    .child(hover_wash(ashd_ui::mix(tint, gpui::black(), 0.12), None, r));
            } else {
                b = b.border_color(t.line).text_color(t.fg).child(hover_wash(t.surface_2, None, r));
            }
            b.child(text)
        };
        let cancel = {
            let e = entity.clone();
            button("power-cancel", "Cancel".into(), false).on_click(move |_, _, cx| e.update(cx, |this, cx| this.cancel(cx)))
        };
        let now = {
            let e = entity.clone();
            button("power-now", format!("{} now", kind.verb()).into(), true)
                .on_click(move |_, _, cx| e.update(cx, |this, cx| this.fire(kind, cx)))
        };

        let headline = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(div().flex().text_color(tint).child(icon(kind.icon(), 16.).text_color(tint)))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_baseline()
                    .gap(px(4.))
                    .font_family(t.font_sans.clone())
                    .text_size(px(metrics::type_scale::BODY.0))
                    .text_color(t.fg)
                    .child(format!("{} in", kind.verb()))
                    .child(div().font_family(t.font_mono.clone()).text_color(tint).child(format!("{left} s"))),
            );

        // The bar drains over one second per tick (`transition: width 1s linear`).
        let from = (left + 1).min(COUNTDOWN_SECS) as f32 / COUNTDOWN_SECS as f32;
        let to = left as f32 / COUNTDOWN_SECS as f32;
        let bar = div().h(px(2.)).w_full().bg(t.line).child(
            div().h(px(2.)).bg(tint).with_animation(
                SharedString::from(format!("power-bar-{left}")),
                Animation::new(Duration::from_secs(1)),
                move |el, d| el.w(relative(from + (to - from) * d)),
            ),
        );

        let mut col = div().flex().flex_col().gap(px(10.));
        if self.compact {
            col = col
                .child(headline)
                .child(div().flex().justify_end().gap(px(8.)).child(cancel).child(now));
        } else {
            col = col.child(headline.child(cancel).child(now));
        }
        col.child(bar).child(label(note, cx)).into_any_element()
    }
}

// ── buttons ───────────────────────────────────────────────────────────────────

/// A 40×40 session button (17 px icon, 1 px line border) with the documented states:
/// default transparent, hover `surface-2` (border takes `tint`, the err colour of Shut down), pressed `line` + 1 px down, focus 1 px `fg`
/// ring, disabled 40 % opacity. Add `.on_click(..)` / key handling yourself.
pub(crate) fn session_button(
    id: impl Into<ElementId>,
    ic: Icon,
    tint: Option<gpui::Hsla>,
    disabled: bool,
    focus: Option<&FocusHandle>,
    cx: &gpui::App,
) -> Stateful<Div> {
    let t = theme(cx);
    let (line, s2, fg) = (t.line, t.surface_2, t.fg);
    let b = div()
        .id(id)
        .relative()
        .size(px(metrics::classic::SESSION_BUTTON))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .border_1()
        .border_color(line)
        .rounded(t.radius_control)
        .text_color(fg);
    if disabled {
        b.child(icon(ic, metrics::classic::SESSION_ICON).text_color(fg)).opacity(0.4)
    } else {
        let b = match focus {
            Some(h) => b.track_focus(h).tab_index(0),
            None => b,
        };
        // Hover: `surface-2` (+ the tint border of Shut down), pressed: `line`; both ease in.
        let inner = (t.radius_control - px(1.)).max(px(0.));
        b.cursor_pointer()
            .child(hover_wash(s2, Some(line), inner))
            .when_some(tint, |d, c| d.child(hover_ring(c, px(1.), t.radius_control)))
            .child(icon(ic, metrics::classic::SESSION_ICON).text_color(fg))
            .active(move |s| s.top(px(1.)))
            .focus_visible(move |s| s.border_color(fg))
    }
}

/// [`session_button`] for Reboot / Shut down: click starts the countdown, press-and-hold
/// for 600 ms skips it (a 2 px bar fills along the bottom while held).
pub(crate) fn power_button(
    id: impl Into<ElementId>,
    kind: PowerKind,
    disabled: bool,
    focus: Option<&FocusHandle>,
    countdown: &Entity<PowerCountdown>,
    cx: &gpui::App,
) -> Stateful<Div> {
    let t = theme(cx).clone();
    let tint = (kind == PowerKind::PowerOff).then_some(t.err);
    let bar_colour = tint.unwrap_or(t.accent);
    let held = countdown.read(cx).holding();
    let mut b = session_button(id, kind.icon(), tint, disabled, focus, cx);
    if let Some((k, gen_)) = held.filter(|(k, _)| *k == kind) {
        let _ = k;
        b = b.child(
            div().absolute().left_0().bottom_0().h(px(2.)).bg(bar_colour).with_animation(
                SharedString::from(format!("hold-{gen_}")),
                Animation::new(Duration::from_millis(HOLD_MS)),
                |el, d| el.w(relative(d)),
            ),
        );
    }
    if disabled {
        return b;
    }
    let (down, up, up_out, click, key) =
        (countdown.clone(), countdown.clone(), countdown.clone(), countdown.clone(), countdown.clone());
    b.on_mouse_down(MouseButton::Left, move |_, _, cx| down.update(cx, |c, cx| c.press(kind, cx)))
        .on_mouse_up(MouseButton::Left, move |_, _, cx| up.update(cx, |c, cx| c.release(cx)))
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| up_out.update(cx, |c, cx| c.release(cx)))
        .on_click(move |_, _, cx| click.update(cx, |c, cx| c.click(kind, cx)))
        .on_key_down(move |ev, _, cx| {
            if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                key.update(cx, |c, cx| c.begin(kind, cx));
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(note(PowerKind::Reboot, 4, &[]), "4 windows will close · esc cancels");
        assert_eq!(note(PowerKind::Reboot, 1, std::slice::from_ref(&delay)), "1 window will close · esc cancels");
        assert_eq!(
            note(PowerKind::PowerOff, 0, &[blocker.clone(), blocker]),
            "no open windows · Octium: Saving browser state (+1 more) · esc cancels"
        );
    }
}
