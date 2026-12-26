//! Battery in quick settings (LT-Desktop "Quick settings" main view card and Battery view)
//! and the power-profile control (not on the boards: the owner's addition, drawn in the
//! boards' segmented style).
//!
//! Main view, laptops only: a card with the draw ("6.2 W now"), the level and time left, the
//! last few minutes of the draw as a small line, a chevron; a click opens the Battery view.
//! Under it the power-mode segments (only the profiles power-profiles-daemon offers) and one
//! line saying what the active one means, who holds it, or why performance is degraded.
//!
//! Battery view: back, "Battery", level; the draw large; time left / to full; the last
//! 10 minutes of the draw with its average and peak; "where it goes" (RAPL, only when the
//! root helper's file is fresh: measured numbers, never invented shares); the power mode
//! again; health and cycle count. No charge-limit control: the Surface exposes no
//! `charge_control_end_threshold`, and a control that does nothing is worse than none.

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, prelude::*, px, relative,
};
use ashd_svc_powerprofiles::{PowerProfilesState, Profile};
use ashd_svc_sysinfo::{
    BatteryInfo, BatteryStatus, PowerSample, SysinfoState,
    power::{self, format_duration, format_watts},
};
use ashd_ui::{BatteryTone, Icon, hover_wash, icon, label, theme};

use crate::{QuickSettingsPanel, sparkline};

/// The Battery view's chart window (the board: "10 min ago" … "now").
pub const VIEW_WINDOW_MS: u64 = 600_000;
/// The card's small chart: the last 4 minutes.
pub const CARD_WINDOW_MS: u64 = 240_000;
/// Samples further apart than this break the line (the machine slept, or was on the charger
/// without a platform counter).
pub const GAP_MS: u64 = 7_000;
/// Average used for time left: the last minute, so the figure does not jump with every sample.
pub const STEADY_MS: u64 = 60_000;

/// Chart scale: at least 10 W, else the peak rounded up to 1 / 2 / 5 × 10ⁿ.
pub fn chart_scale(peak: f32) -> f32 {
    sparkline::nice_ceil(peak.max(10.0))
}

/// The draw as line segments in chart fractions (x 0 = `window_ms` ago, 1 = `now_ms`;
/// y 0 = 0 W, 1 = `scale`), split where samples are more than [`GAP_MS`] apart.
pub fn chart_segments(samples: &[PowerSample], now_ms: u64, window_ms: u64, scale: f32) -> Vec<Vec<(f32, f32)>> {
    let since = now_ms.saturating_sub(window_ms);
    let mut out: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut last: Option<u64> = None;
    for s in samples.iter().filter(|s| s.t_ms >= since && s.t_ms <= now_ms) {
        if last.is_none_or(|l| s.t_ms.saturating_sub(l) > GAP_MS) {
            out.push(Vec::new());
        }
        last = Some(s.t_ms);
        let x = 1.0 - (now_ms - s.t_ms) as f32 / window_ms as f32;
        out.last_mut().expect("pushed").push((x, (s.w / scale).clamp(0.0, 1.0)));
    }
    out
}

/// What the card's second line and the view's line under the big number say.
pub fn time_text(b: &BatteryInfo, steady_w: Option<f32>, long: bool) -> String {
    let pack = b.energy_full_wh.map(|wh| format!(" · {wh:.1} Wh pack")).unwrap_or_default();
    match b.status {
        BatteryStatus::Discharging => match steady_w.and_then(|w| b.time_left(w)) {
            Some(d) if long => format!("{} left at this rate{pack}", format_duration(d)),
            Some(d) => format!("{} left", format_duration(d)),
            None => "on battery".to_string(),
        },
        BatteryStatus::Charging => {
            let rate = b.power_w.filter(|w| *w > 0.25);
            match (rate.and_then(|w| b.time_left(w)), rate) {
                (Some(d), Some(w)) if long => format!("charging at {} W · full in {}", format_watts(w), format_duration(d)),
                (Some(d), _) => format!("full in {}", format_duration(d)),
                _ => "charging".to_string(),
            }
        }
        BatteryStatus::Full if b.percent >= 99 => "on charger · full".to_string(),
        BatteryStatus::Full => "on charger · not charging".to_string(),
        BatteryStatus::Unknown if b.plugged() => "on charger".to_string(),
        BatteryStatus::Unknown => String::new(),
    }
}

/// The big number: the machine's draw if known (battery discharge, else RAPL `psys`), else
/// the charge rate. (`watts`, unit caption.)
pub fn headline(b: &BatteryInfo, sys: &SysinfoState) -> Option<(f32, &'static str)> {
    if let Some(w) = b.draw_w().or_else(|| sys.rapl.and_then(|r| r.psys_w)) {
        return Some((w, "W now"));
    }
    b.power_w.filter(|w| *w > 0.0 && b.charging()).map(|w| (w, "W in"))
}

/// One line under the power-mode segments: who holds the profile, why performance is
/// degraded, a failed switch, or what the active profile means.
pub fn profile_line(st: &PowerProfilesState) -> Option<(String, bool)> {
    let active = st.active?;
    if let Some(h) = st.holds.first() {
        let who = if h.application_id.is_empty() { "an app" } else { h.application_id.as_str() };
        let why = if h.reason.is_empty() { String::new() } else { format!(": {}", h.reason) };
        return Some((format!("Held by {who}{why}"), false));
    }
    if active == Profile::Performance
        && let Some(why) = st.degraded_text()
    {
        return Some((format!("Performance limited: {why}"), true));
    }
    Some((active.meaning().to_string(), false))
}

/// Battery card / view colour of the level (`warn` ≤ 20 %, `err` ≤ 10 %, never while charging).
fn level_color(b: &BatteryInfo, cx: &App) -> Hsla {
    BatteryTone::of(b.percent, b.charging()).text(theme(cx))
}

fn mono(text: impl Into<SharedString>, size: f32, color: Hsla, cx: &App) -> Div {
    let t = theme(cx);
    div().flex_none().font_family(t.font_mono.clone()).text_size(px(size)).text_color(color).child(text.into())
}

fn sans(text: impl Into<SharedString>, size: f32, color: Hsla, cx: &App) -> Div {
    let t = theme(cx);
    div().font_family(t.font_sans.clone()).text_size(px(size)).text_color(color).child(text.into())
}

/// A section of the Battery view: 12 px above a 1 px rule, caption, content.
fn section(caption: &str, right: Option<Div>, cx: &App) -> Div {
    let t = theme(cx);
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .pt(px(12.))
        .border_t_1()
        .border_color(t.line)
        .child(div().flex().justify_between().items_center().child(label(caption.to_string(), cx).text_size(px(9.5))).children(right))
}

/// The draw chart: a 1 px baseline and the line, `h` high, full width.
fn chart(samples: &[PowerSample], now_ms: u64, window_ms: u64, scale: f32, h: f32, cx: &App) -> Div {
    let t = theme(cx);
    let segs = chart_segments(samples, now_ms, window_ms, scale);
    div().relative().w_full().h(px(h)).border_b_1().border_color(t.line).child(sparkline::power_chart(segs, t.fg, h - 1.0))
}

impl QuickSettingsPanel {
    fn battery_now(&self, cx: &App) -> Option<(BatteryInfo, SysinfoState)> {
        let sys = self.ctx.services.sysinfo.state.read(cx);
        sys.battery.clone().map(|b| (b, sys.clone()))
    }

    /// Steady draw for time left: the last minute's mean, else the battery's watts now.
    fn steady_w(b: &BatteryInfo, sys: &SysinfoState) -> Option<f32> {
        let now = sys.power_history.last().map(|s| s.t_ms).unwrap_or(0);
        power::avg_peak(&sys.power_history, now.saturating_sub(STEADY_MS)).map(|(avg, _)| avg).filter(|_| b.draw_w().is_some()).or(b.draw_w())
    }

    pub(crate) fn open_battery_view(&mut self, open: bool, cx: &mut Context<Self>) {
        self.state.battery_view = open;
        cx.notify();
    }

    /// The main view's battery card (nothing on a machine without a battery).
    pub(crate) fn battery_card(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (b, sys) = self.battery_now(cx)?;
        let t = theme(cx).clone();
        let head = headline(&b, &sys);
        let now_ms = sys.power_history.last().map(|s| s.t_ms).unwrap_or_else(power::unix_ms);
        let peak = power::avg_peak(&sys.power_history, now_ms.saturating_sub(CARD_WINDOW_MS)).map(|(_, p)| p).unwrap_or(0.0);
        let short = time_text(&b, Self::steady_w(&b, &sys), false);
        let numbers = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(6.))
                    .child(mono(head.map(|(w, _)| format_watts(w)).unwrap_or_else(|| "–".into()), 22., t.fg, cx).font_weight(FontWeight::MEDIUM).line_height(px(22.)))
                    .child(mono(head.map(|(_, u)| u).unwrap_or("W now"), 11., t.fg_muted, cx)),
            )
            .child(
                div()
                    .flex()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(sans(format!("{}%", b.percent), 11.5, level_color(&b, cx), cx))
                    .when(!short.is_empty(), |d| d.child(sans(format!(" · {short}"), 11.5, t.fg_muted, cx))),
            );
        let mini = div().w(px(96.)).flex_none().child(chart(&sys.power_history, now_ms, CARD_WINDOW_MS, chart_scale(peak), 30., cx));
        Some(
            div()
                .id("qs-battery-card")
                .relative()
                .flex()
                .items_center()
                .gap(px(14.))
                .p(px(12.))
                .border_1()
                .border_color(t.line)
                .rounded(t.radius_control)
                .cursor_pointer()
                .child(hover_wash(t.surface_2, None, t.radius_control))
                .child(numbers)
                .child(mini)
                .child(icon(Icon::ChevronRight, 14.).text_color(t.fg_muted))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_battery_view(true, cx)))
                .into_any_element(),
        )
    }

    /// Power-mode segments and the line under them; `None` without the daemon.
    pub(crate) fn profile_block(&mut self, id: &'static str, cx: &mut Context<Self>) -> Option<Div> {
        let st = self.ctx.services.power_profiles.state.read(cx).clone();
        if !st.available || st.profiles.is_empty() {
            return None;
        }
        let t = theme(cx).clone();
        let segs = st.profiles.iter().copied().map(|p| {
            let active = st.active == Some(p);
            div()
                .id(SharedString::from(format!("{id}-{}", p.as_str())))
                .relative()
                .flex_1()
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(t.radius_control)
                .font_family(t.font_sans.clone())
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .when(active, |d| d.bg(t.accent).text_color(t.on_accent))
                .when(!active, |d| d.text_color(t.fg_muted).cursor_pointer().child(hover_wash(t.surface_2, None, t.radius_control)))
                .child(p.short())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.ctx.services.power_profiles.handle.set(p);
                    cx.notify();
                }))
        });
        let control = div().flex().gap(px(2.)).p(px(2.)).border_1().border_color(t.line).rounded(t.radius_control).children(segs);
        let line = profile_line(&st).map(|(text, warn)| sans(text, 11.5, if warn { t.warn } else { t.fg_muted }, cx).truncate());
        Some(div().flex().flex_col().gap(px(6.)).child(control).children(line))
    }

    /// The Battery view (replaces the main view while open).
    pub(crate) fn battery_view(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let (b, sys) = self.battery_now(cx)?;
        let t = theme(cx).clone();
        let head = headline(&b, &sys);
        let now_ms = sys.power_history.last().map(|s| s.t_ms).unwrap_or_else(power::unix_ms);
        let stats = power::avg_peak(&sys.power_history, now_ms.saturating_sub(VIEW_WINDOW_MS));
        let scale = chart_scale(stats.map(|(_, p)| p).unwrap_or(0.0));
        let header = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(28.))
            .child(
                div()
                    .id("qs-battery-back")
                    .relative()
                    .size(px(28.))
                    .ml(px(-6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(t.radius_control)
                    .cursor_pointer()
                    .child(hover_wash(t.surface_2, None, t.radius_control))
                    .child(icon(Icon::ChevronLeft, 15.).text_color(t.fg))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_battery_view(false, cx))),
            )
            .child(sans("Battery", 14., t.fg, cx).font_weight(FontWeight::SEMIBOLD).flex_1())
            .child(mono(format!("{}%", b.percent), 12., level_color(&b, cx), cx).font_weight(FontWeight::MEDIUM));
        let big = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(8.))
                    .child(mono(head.map(|(w, _)| format_watts(w)).unwrap_or_else(|| "–".into()), 30., t.fg, cx).font_weight(FontWeight::MEDIUM).line_height(px(30.)))
                    .child(mono(head.map(|(_, u)| u).unwrap_or("W now"), 12., t.fg_muted, cx)),
            )
            .child(sans(time_text(&b, Self::steady_w(&b, &sys), true), 12., t.fg_muted, cx));
        let axis = div()
            .flex()
            .justify_between()
            .child(mono("10 min ago", 9.5, t.fg_muted, cx))
            .children(stats.map(|(avg, peak)| mono(format!("avg {} · peak {} W", format_watts(avg), format_watts(peak)), 9.5, t.fg_muted, cx)))
            .child(mono("now", 9.5, t.fg_muted, cx));
        let history = div().flex().flex_col().gap(px(6.)).child(chart(&sys.power_history, now_ms, VIEW_WINDOW_MS, scale, 48., cx)).child(axis);
        let mut view = div().flex().flex_col().gap(px(12.)).child(header).child(big).child(history);

        // where it goes: RAPL only, hidden when the helper's file is missing or stale
        if let Some(r) = sys.rapl.as_ref() {
            let (rows, total) = power::breakdown(r, b.draw_w());
            let rows = rows.into_iter().map(|s| {
                let frac = if total > 0.0 { (s.watts / total).clamp(0.0, 1.0) } else { 0.0 };
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(18.))
                    .child(sans(s.label, 12., t.fg, cx).w(px(104.)).flex_none())
                    .child(div().flex_1().h(px(3.)).bg(t.line).child(div().h_full().w(relative(frac)).bg(t.fg_muted)))
                    .child(mono(format!("{} W", format_watts(s.watts)), 11., t.fg, cx).w(px(44.)).flex().justify_end())
            });
            view = view.child(section("where it goes", Some(mono(format!("of {} W", format_watts(total)), 10.5, t.fg_muted, cx)), cx).children(rows));
        }

        if let Some(block) = self.profile_block("qs-bat-profile", cx) {
            view = view.child(section("power mode", None, cx).child(block));
        }

        let health = b.health_percent().map(|h| format!("health {h}%"));
        let cycles = b.cycle_count.map(|c| format!("{c} cycles"));
        let summary: Vec<String> = [health, cycles].into_iter().flatten().collect();
        if !summary.is_empty() {
            let capacity = match (b.energy_full_wh, b.energy_full_design_wh) {
                (Some(f), Some(d)) => Some(format!("holds {f:.1} of {d:.1} Wh when new")),
                _ => None,
            };
            view = view.child(
                section("battery", Some(mono(summary.join(" · "), 10.5, t.fg_muted, cx)), cx)
                    .children(capacity.map(|c| sans(c, 11.5, t.fg_muted, cx))),
            );
        }
        Some(view)
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_powerprofiles::Hold;

    use super::*;

    fn s(t_ms: u64, w: f32) -> PowerSample {
        PowerSample { t_ms, w }
    }

    #[test]
    fn chart_maps_time_and_breaks_at_gaps() {
        let now = 1_000_000;
        let samples = [s(now - 700_000, 5.0), s(now - 600_000, 10.0), s(now - 598_000, 5.0), s(now - 5_000, 20.0), s(now, 40.0)];
        let segs = chart_segments(&samples, now, VIEW_WINDOW_MS, 20.0);
        // the first sample is outside the window; a 588 s hole splits the line
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].len(), 2);
        assert_eq!(segs[0][0], (0.0, 0.5));
        assert!((segs[0][1].0 - 2.0 / 600.0).abs() < 1e-5 && segs[0][1].1 == 0.25);
        assert_eq!(segs[1].last(), Some(&(1.0, 1.0)), "clipped at the top");
        assert!(chart_segments(&[], now, VIEW_WINDOW_MS, 20.0).is_empty());
        assert_eq!(chart_scale(3.0), 10.0);
        assert_eq!(chart_scale(14.8), 20.0);
        assert_eq!(chart_scale(31.0), 50.0);
    }

    #[test]
    fn time_lines() {
        let b = BatteryInfo {
            percent: 47,
            status: BatteryStatus::Discharging,
            power_w: Some(6.0),
            energy_wh: Some(18.0),
            energy_full_wh: Some(38.45),
            energy_full_design_wh: Some(45.8),
            cycle_count: Some(251),
            ac_online: Some(false),
        };
        assert_eq!(time_text(&b, Some(6.0), false), "3h 00m left");
        assert_eq!(time_text(&b, Some(6.0), true), "3h 00m left at this rate · 38.5 Wh pack");
        assert_eq!(time_text(&b, None, false), "on battery");
        let c = BatteryInfo { status: BatteryStatus::Charging, power_w: Some(20.45), ac_online: Some(true), ..b.clone() };
        assert_eq!(time_text(&c, None, true), "charging at 20 W · full in 1h 00m");
        assert_eq!(time_text(&c, None, false), "full in 1h 00m");
        let held = BatteryInfo { status: BatteryStatus::Full, percent: 80, ..c.clone() };
        assert_eq!(time_text(&held, None, false), "on charger · not charging");
        assert_eq!(time_text(&BatteryInfo { percent: 100, ..held }, None, false), "on charger · full");
    }

    #[test]
    fn headline_prefers_the_draw() {
        let mut sys = SysinfoState::default();
        let b = BatteryInfo { status: BatteryStatus::Discharging, power_w: Some(6.2), ..Default::default() };
        assert_eq!(headline(&b, &sys), Some((6.2, "W now")));
        let c = BatteryInfo { status: BatteryStatus::Charging, power_w: Some(25.0), ..Default::default() };
        assert_eq!(headline(&c, &sys), Some((25.0, "W in")));
        sys.rapl = Some(ashd_svc_sysinfo::RaplPower { psys_w: Some(9.0), ..Default::default() });
        assert_eq!(headline(&c, &sys), Some((9.0, "W now")));
        assert_eq!(headline(&BatteryInfo::default(), &SysinfoState::default()), None);
    }

    #[test]
    fn profile_lines() {
        let mut st = PowerProfilesState { available: true, active: Some(Profile::Balanced), profiles: Profile::ALL.to_vec(), ..Default::default() };
        assert_eq!(profile_line(&st), Some((Profile::Balanced.meaning().to_string(), false)));
        st.active = Some(Profile::Performance);
        st.degraded = Some("lap-detected".into());
        assert_eq!(profile_line(&st), Some(("Performance limited: on a lap".to_string(), true)));
        st.holds = vec![Hold { profile: Some(Profile::Performance), application_id: "org.gnome.Builder".into(), reason: "Compiling".into() }];
        assert_eq!(profile_line(&st).unwrap().0, "Held by org.gnome.Builder: Compiling");
        assert_eq!(profile_line(&PowerProfilesState::default()), None);
    }
}
