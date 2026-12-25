//! The Night light page, its row on the first page, and the brightness lines.
//!
//! What the page says follows the mode and whether the screen is warm now; the curve is the
//! warmth over today, lit up to now. Sunrise and sunset are said only when a place is configured:
//! without one the "Sun" mode follows the fixed times, and the page says that.

use std::time::Instant;

use gpui::{AnyElement, Context, Div, ElementId, IntoElement as _, ParentElement as _, Styled as _, Window, div, px};
use ashd_svc_nightlight::{Mode, NEUTRAL_K, NightlightState, TimeOfDay, local_now};
use ashd_ui::{Icon, kit, light_chart, theme};

use crate::{QuickSettingsPanel, effective, percent, rows::{INDENT, sec, value_row}};

/// The warmth one can choose (SettingsPages, "Night light").
pub const TEMP_MIN: u32 = 2500;
pub const TEMP_MAX: u32 = 6000;
const TEMP_STEP: u32 = 100;
/// Points of the day's curve: one every 15 minutes.
const CURVE: usize = 97;

/// Slider position (0..=1, left = warm) -> Kelvin in `TEMP_STEP`s.
pub fn temp_from_slider(v: f32) -> u32 {
    let k = TEMP_MIN as f32 + v.clamp(0.0, 1.0) * (TEMP_MAX - TEMP_MIN) as f32;
    ((k / TEMP_STEP as f32).round() as u32 * TEMP_STEP).clamp(TEMP_MIN, TEMP_MAX)
}

pub fn slider_from_temp(k: u32) -> f32 {
    (k.clamp(TEMP_MIN, TEMP_MAX) - TEMP_MIN) as f32 / (TEMP_MAX - TEMP_MIN) as f32
}

/// The second line of the row.
pub fn row_text(s: &NightlightState) -> String {
    if !s.available {
        return "Unavailable".into();
    }
    match (s.mode, s.until) {
        (Mode::Off, _) => "Off".into(),
        (Mode::On, _) => "Always on".into(),
        (_, Some(t)) if s.active => format!("Until {t}"),
        (_, Some(t)) => format!("From {t}"),
        // the sun does not rise or set today
        (_, None) if s.active => "On all day".into(),
        (_, None) => "Not today".into(),
    }
}

/// Show the row at all? Not when the compositor has no outputs to tint (service down, no gamma
/// protocol).
pub fn night_light_visible(s: &NightlightState) -> bool {
    s.available || !s.outputs.is_empty()
}

/// Segment order of the mode pick.
pub const MODES: [Mode; 4] = [Mode::Off, Mode::On, Mode::Fixed, Mode::Sun];
pub const MODE_LABELS: [&str; 4] = ["Off", "Always", "Times", "Sun"];

pub fn mode_index(m: Mode) -> usize {
    MODES.iter().position(|x| *x == m).unwrap_or(0)
}

/// When it is warm today: from, until. `None` for the modes without times and on a day without
/// a sunrise.
fn window_of(s: &NightlightState) -> Option<(TimeOfDay, TimeOfDay)> {
    match s.mode {
        Mode::Off | Mode::On => None,
        Mode::Sun if s.has_location => s.sun.map(|d| (d.set, d.rise)),
        Mode::Fixed | Mode::Sun => Some((s.start, s.end)),
    }
}

/// The page's headline and the sentence under it.
pub fn page_text(s: &NightlightState) -> (String, String) {
    if !s.available {
        return ("Not available".into(), "The screen does not take a colour temperature right now.".into());
    }
    let sun = s.mode == Mode::Sun && s.has_location;
    match (s.mode, window_of(s)) {
        (Mode::Off, _) => ("Never warms".into(), format!("The screen stays at {NEUTRAL_K} K.")),
        (Mode::On, _) => ("Warm all day".into(), "It stays on until you change it.".into()),
        (_, None) if s.active => ("Warm all day".into(), "The sun does not rise today.".into()),
        (_, None) => ("Not warm today".into(), "The sun does not set today.".into()),
        (_, Some((from, until))) => {
            let next = s.until.unwrap_or(if s.active { until } else { from });
            let (head, back) = if s.active {
                (format!("Warm until {next}"), format!("it warms again at {from}"))
            } else {
                (format!("Warms at {next}"), format!("back to daylight at {until}"))
            };
            let text = if sun {
                format!("Sunset to sunrise, {back}.")
            } else {
                let mut b = back;
                b[..1].make_ascii_uppercase();
                let place = if s.mode == Mode::Sun { " No place is set for the sun, so it goes by the clock." } else { "" };
                format!("{b}.{place}")
            };
            (head, text)
        }
    }
}

/// The warmth over the day in Kelvin, midnight to midnight.
pub fn curve(s: &NightlightState) -> Vec<f32> {
    let minutes = |t: TimeOfDay| u32::from(t.hour) * 60 + u32::from(t.minute);
    let warm = |m: u32| match (s.mode, window_of(s)) {
        (Mode::Off, _) => false,
        (Mode::On, _) => true,
        (_, None) => s.active,
        (_, Some((from, until))) => {
            let (from, until) = (minutes(from), minutes(until));
            if from == until {
                false
            } else if from < until {
                (from..until).contains(&m)
            } else {
                m >= from || m < until
            }
        }
    };
    let step = 1440 / (CURVE as u32 - 1);
    (0..CURVE as u32).map(|i| if warm(i * step % 1440) { s.temperature as f32 } else { NEUTRAL_K as f32 }).collect()
}

impl QuickSettingsPanel {
    pub(crate) fn night_page(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let s = self.ctx.services.nightlight.state.read(cx).clone();
        let t = theme(cx).clone();
        let (head, text) = page_text(&s);
        let now = local_now();
        let at = (f32::from(now.hour) * 60. + f32::from(now.minute)) / 1440.;
        let top = sec()
            .pt(px(4.))
            .child(kit::title(head, cx))
            .child(kit::body(text, cx).text_color(t.fg_muted).mt(px(4.)).mb(px(22.)))
            .child(light_chart("night-day", curve(&s).into_iter().map(Some)).unit("K").top(7000.).at(at).height(64.).ends("00:00", "24:00"));
        if !s.available {
            return vec![top.pb(px(8.)).into_any_element()];
        }
        let value = effective(slider_from_temp(s.temperature), self.state.pending_temp);
        let slider = kit::slider("warmth", value).step(TEMP_STEP as f32 / (TEMP_MAX - TEMP_MIN) as f32).on_change(cx.listener(|this, v: &f32, _, cx| {
            let k = temp_from_slider(*v);
            this.state.pending_temp = Some((slider_from_temp(k), Instant::now()));
            this.ctx.services.nightlight.handle.set_temperature(k);
            this.pending_clear(cx);
            cx.notify();
        }));
        let warmth = sec().child(
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .h(px(44.))
                .child(kit::small("Warmth", cx).w(px(58.)).flex_none())
                .child(slider)
                .child(kit::num(format!("{} K", temp_from_slider(value)), cx).w(px(48.)).text_color(t.strong).flex().justify_end()),
        );
        let modes = sec().pb(px(8.)).child(
            kit::pick("night-mode", mode_index(s.mode))
                .items(MODE_LABELS)
                .on_pick(cx.listener(|this, i: &usize, _, _| this.ctx.services.nightlight.handle.set_mode(MODES[(*i).min(MODES.len() - 1)]))),
        );
        vec![top.into_any_element(), warmth.into_any_element(), modes.into_any_element()]
    }

    /// One line per display, with its name when there are several; none without the service.
    pub(crate) fn brightness_rows(&mut self, cx: &mut Context<Self>) -> Vec<Div> {
        let b = self.ctx.services.brightness.state.read(cx).clone();
        if !b.available {
            return Vec::new();
        }
        let several = b.displays.len() > 1;
        b.displays
            .iter()
            .enumerate()
            .map(|(ix, d)| {
                let v = effective(d.value, self.state.pending_brightness.get(&d.id).copied());
                let id = d.id.clone();
                let slider = kit::slider(ElementId::from(("brightness", ix)), v).on_change(cx.listener(move |this, v: &f32, _, cx| {
                    this.state.pending_brightness.insert(id.clone(), (*v, Instant::now()));
                    this.ctx.services.brightness.handle.set(ashd_svc_brightness::Target::Display(id.clone()), *v);
                    this.pending_clear(cx);
                    cx.notify();
                }));
                let line = value_row(("brightness-icon", ix), (Icon::Sun, Icon::Sun), None, slider, percent(v), cx);
                if several {
                    let name = kit::clip(kit::meta(d.name.clone(), cx)).pl(px(INDENT - 20.)).mt(px(6.)).mb(px(-6.));
                    div().flex().flex_col().child(name).child(line)
                } else {
                    line
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_nightlight::{OutputStatus, SunTimes};

    use super::*;

    fn at(h: u8, m: u8) -> TimeOfDay {
        TimeOfDay::new(h, m)
    }

    fn state(mode: Mode, active: bool, until: Option<TimeOfDay>) -> NightlightState {
        NightlightState {
            available: true,
            enabled: mode != Mode::Off,
            active,
            mode,
            until,
            outputs: vec![OutputStatus { name: "DP-1".into(), available: true }],
            ..NightlightState::default()
        }
    }

    #[test]
    fn the_row_says_from_and_until() {
        assert_eq!(row_text(&state(Mode::Fixed, true, Some(at(7, 0)))), "Until 07:00");
        assert_eq!(row_text(&state(Mode::Sun, false, Some(at(16, 26)))), "From 16:26", "QuickSettings");
        assert_eq!(row_text(&state(Mode::On, true, None)), "Always on");
        assert_eq!(row_text(&state(Mode::Off, false, None)), "Off");
        assert_eq!(row_text(&state(Mode::Sun, true, None)), "On all day");
        let s = NightlightState { available: false, ..state(Mode::Fixed, true, None) };
        assert_eq!(row_text(&s), "Unavailable");
    }

    #[test]
    fn the_row_is_hidden_without_any_output() {
        assert!(!night_light_visible(&NightlightState::default()));
        assert!(night_light_visible(&state(Mode::Off, false, None)));
        let mut s = NightlightState::default();
        s.outputs.push(OutputStatus { name: "DP-1".into(), available: false });
        assert!(night_light_visible(&s), "an output in use by another client still shows the row (as unavailable)");
    }

    #[test]
    fn warmth_goes_from_2500_to_6000_in_hundreds() {
        // SettingsPages, "Night light": min 2500, max 6000, step 100
        assert_eq!((temp_from_slider(0.0), temp_from_slider(1.0), temp_from_slider(-3.0)), (2500, 6000, 2500));
        assert_eq!(temp_from_slider(slider_from_temp(4200)), 4200);
        assert_eq!(temp_from_slider(0.3517) % 100, 0);
        assert_eq!(slider_from_temp(2000), 0.0, "a warmer one set before stands at the end");
        for k in (TEMP_MIN..=TEMP_MAX).step_by(100) {
            assert_eq!(temp_from_slider(slider_from_temp(k)), k);
        }
    }

    #[test]
    fn mode_order_matches_the_labels() {
        for (i, m) in MODES.iter().enumerate() {
            assert_eq!(mode_index(*m), i);
        }
        assert_eq!(MODE_LABELS.len(), MODES.len());
    }

    #[test]
    fn the_page_speaks_as_on_the_board() {
        let text = |s: &NightlightState| page_text(s);
        assert_eq!(text(&state(Mode::Off, false, None)), ("Never warms".into(), "The screen stays at 6500 K.".into()));
        assert_eq!(text(&state(Mode::On, true, None)), ("Warm all day".into(), "It stays on until you change it.".into()));
        assert_eq!(text(&state(Mode::Fixed, false, Some(at(21, 0)))), ("Warms at 21:00".into(), "Back to daylight at 07:00.".into()));
        assert_eq!(text(&state(Mode::Fixed, true, Some(at(7, 0)))), ("Warm until 07:00".into(), "It warms again at 21:00.".into()));
        // The sun needs a place.
        let mut s = state(Mode::Sun, false, Some(at(16, 26)));
        s.has_location = true;
        s.sun = Some(SunTimes { rise: at(8, 5), set: at(16, 26) });
        assert_eq!(text(&s), ("Warms at 16:26".into(), "Sunset to sunrise, back to daylight at 08:05.".into()));
        let s = state(Mode::Sun, false, Some(at(21, 0)));
        let (head, sentence) = text(&s);
        assert_eq!(head, "Warms at 21:00");
        assert!(!sentence.contains("sunrise") && sentence.contains("No place is set"), "{sentence}");
    }

    #[test]
    fn the_curve_is_warm_at_night() {
        let c = curve(&state(Mode::Fixed, false, None));
        assert_eq!(c.len(), CURVE);
        assert_eq!((c[0], c[27], c[28], c[83], c[84], c[96]), (3400., 3400., 6500., 6500., 3400., 3400.));
        assert!(curve(&state(Mode::Off, false, None)).iter().all(|k| *k == 6500.));
        assert!(curve(&state(Mode::On, true, None)).iter().all(|k| *k == 3400.));
        let mut s = state(Mode::Sun, false, None);
        s.has_location = true;
        s.sun = Some(SunTimes { rise: at(8, 0), set: at(16, 0) });
        let c = curve(&s);
        assert_eq!((c[31], c[32], c[63], c[64]), (3400., 6500., 6500., 3400.));
    }
}
