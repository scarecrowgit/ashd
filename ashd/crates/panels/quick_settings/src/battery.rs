//! The Battery page (SettingsPages "Laptop battery") and its row on the first page; laptops only.
//!
//! How long it lasts, what the machine draws now and drew over the last ten minutes, where that
//! goes (RAPL, only when the root helper's file is fresh: the parts it can measure, under the names
//! of what they are; the display and the Wi-Fi are not among them), the power mode with who holds
//! it, health and capacity. No charge-limit control: the Surface exposes no
//! `charge_control_end_threshold`, and a control that does nothing is worse than none.

use std::time::Duration;

use gpui::{AnyElement, Context, IntoElement as _, ParentElement as _, Styled as _, Window, px};
use ashd_svc_powerprofiles::{PowerProfilesState, Profile};
use ashd_svc_sysinfo::{
    BatteryInfo, BatteryStatus, PowerSample, SysinfoState,
    power,
};
use ashd_ui::{kit, light_chart, theme};

use crate::{QuickSettingsPanel, identity, rows::{has_line, no_line_yet, sec, sec_label}};

/// The chart: ten minutes in steps of ten seconds.
pub const WINDOW_MS: u64 = 600_000;
const STEP_MS: u64 = 10_000;
/// Average used for time left: the last minute, so the figure does not jump with every sample.
pub const STEADY_MS: u64 = 60_000;

/// The draw as one mean per step, oldest first; `None` where nothing was measured (the machine
/// slept, or was on the charger without a platform counter).
pub fn ten_minutes(samples: &[PowerSample], now_ms: u64) -> Vec<Option<f32>> {
    let n = (WINDOW_MS / STEP_MS) as usize + 1;
    let mut sums = vec![(0f32, 0u32); n];
    for s in samples {
        let back = (now_ms.saturating_sub(s.t_ms) / STEP_MS) as usize;
        if s.t_ms <= now_ms && back < n {
            let slot = &mut sums[n - 1 - back];
            *slot = (slot.0 + s.w, slot.1 + 1);
        }
    }
    let mut out: Vec<Option<f32>> = sums.into_iter().map(|(w, k)| (k > 0).then(|| w / k as f32)).collect();
    // "now" is now, not a mean
    if let Some(last) = samples.last().filter(|s| now_ms.saturating_sub(s.t_ms) < STEP_MS) {
        out[n - 1] = Some(last.w);
    }
    out
}

/// `5 h 40 min`, to the nearest minute.
fn time(d: Duration) -> String {
    identity::duration(d + Duration::from_secs(30))
}

/// Steady draw for time left: the last minute's mean, else the battery's watts now.
pub fn steady_w(b: &BatteryInfo, sys: &SysinfoState) -> Option<f32> {
    let now = sys.power_history.last().map(|s| s.t_ms).unwrap_or(0);
    let draw = b.draw_w()?;
    Some(power::avg_peak(&sys.power_history, now.saturating_sub(STEADY_MS)).map_or(draw, |(avg, _)| avg))
}

/// "5 h 40 min left", "1 h 5 min to full", "Full": what the row and the page's headline say.
/// `None` when only the level is known.
pub fn lasts(b: &BatteryInfo, steady_w: Option<f32>) -> Option<String> {
    match b.status {
        BatteryStatus::Discharging => Some(format!("{} left", time(steady_w.and_then(|w| b.time_left(w))?))),
        BatteryStatus::Charging => Some(match b.power_w.filter(|w| *w > 0.25).and_then(|w| b.time_left(w)) {
            Some(d) => format!("{} to full", time(d)),
            None => "Charging".into(),
        }),
        BatteryStatus::Full if b.percent >= 99 => Some("Full".into()),
        BatteryStatus::Full => Some("Not charging".into()),
        BatteryStatus::Unknown => None,
    }
}

/// The row: "86%, 5 h 40 min left".
pub fn row_text(b: &BatteryInfo, steady_w: Option<f32>) -> String {
    match lasts(b, steady_w) {
        Some(s) if s.starts_with(|c: char| c.is_ascii_digit()) => format!("{}%, {s}", b.percent),
        Some(s) => format!("{}%, {}", b.percent, s.to_lowercase()),
        None => format!("{}%", b.percent),
    }
}

/// The sentence under the headline: "86%, using 6.2 W right now."
pub fn sentence(b: &BatteryInfo, draw_w: Option<f32>) -> String {
    let mut parts = vec![format!("{}%", b.percent)];
    match b.status {
        BatteryStatus::Charging => parts.push(match b.power_w.filter(|w| *w > 0.25) {
            Some(w) => format!("charging at {w:.1} W"),
            None => "charging".into(),
        }),
        BatteryStatus::Full => parts.push("on the charger".into()),
        _ => {}
    }
    if let Some(w) = draw_w {
        parts.push(format!("using {w:.1} W right now"));
    }
    parts.join(", ") + "."
}

/// What a power mode does, one sentence.
fn meaning(p: Profile) -> &'static str {
    match p {
        Profile::PowerSaver => "Slower and cooler, so the battery lasts longest.",
        Profile::Balanced => "Follows what you are doing.",
        Profile::Performance => "Full speed all the time, with more heat and less time on battery.",
    }
}

/// The line under the pick: who holds the mode, why performance is limited, or what it means.
pub fn mode_text(st: &PowerProfilesState) -> Option<String> {
    let active = st.active?;
    if let Some(h) = st.holds.first() {
        let who = if h.application_id.is_empty() { "an app" } else { h.application_id.as_str() };
        let why = if h.reason.is_empty() { String::new() } else { format!(": {}", h.reason) };
        return Some(format!("Held by {who}{why}."));
    }
    if active == Profile::Performance
        && let Some(why) = st.degraded_text()
    {
        return Some(format!("Performance is limited: {why}."));
    }
    Some(meaning(active).into())
}

/// "Health" and "Holds", as far as the battery tells.
pub fn facts(b: &BatteryInfo) -> Vec<(&'static str, String)> {
    let health: Vec<String> = b.health_percent().map(|h| format!("{h}%")).into_iter().chain(b.cycle_count.filter(|c| *c > 0).map(|c| format!("{c} cycles"))).collect();
    let mut out = Vec::new();
    if !health.is_empty() {
        out.push(("Health", health.join(", ")));
    }
    if let (Some(f), Some(d)) = (b.energy_full_wh, b.energy_full_design_wh) {
        out.push(("Holds", format!("{f:.1} of {d:.1} Wh")));
    }
    out
}

impl QuickSettingsPanel {
    pub(crate) fn battery_page(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let sys = self.ctx.services.sysinfo.state.read(cx).clone();
        let Some(b) = sys.battery.clone() else { return Vec::new() };
        let t = theme(cx).clone();
        let draw = b.draw_w().or_else(|| sys.rapl.and_then(|r| r.psys_w));
        let now_ms = sys.power_history.last().map(|s| s.t_ms).unwrap_or_else(power::unix_ms);
        let head = lasts(&b, steady_w(&b, &sys)).unwrap_or_else(|| format!("{}%", b.percent));
        let mut top = sec()
            .pt(px(4.))
            .child(kit::title(head, cx))
            .child(kit::body(sentence(&b, draw), cx).text_color(t.fg_muted).mt(px(4.)).mb(px(20.)));
        if let Some((avg, peak)) = power::avg_peak(&sys.power_history, now_ms.saturating_sub(WINDOW_MS)) {
            let points = ten_minutes(&sys.power_history, now_ms);
            top = if has_line(&points) {
                top.child(light_chart("battery-draw", points).unit("W").height(56.).ends("10 min ago", "now"))
                    .child(kit::meta(format!("{avg:.1} W on average, {peak:.1} W at most."), cx).mt(px(6.)))
            } else {
                // with the line of the average, which says nothing yet either
                top.child(no_line_yet("The shell has just begun to measure. The last ten minutes will stand here.", 56. + 24., cx))
            };
        }
        let mut out = vec![top.into_any_element()];

        if let Some(r) = sys.rapl.as_ref() {
            let (parts, total) = power::breakdown(r, b.draw_w());
            // Outside the chip RAPL sees only the rest as a whole: screen, Wi-Fi, memory, disk.
            let name = |label: &'static str| if label == "Screen and rest" { "Everything else" } else { label };
            let rows = parts.into_iter().map(|s| kit::usage(name(s.label), if total > 0. { s.watts / total } else { 0. }, format!("{:.1} W", s.watts), cx)).collect::<Vec<_>>();
            out.push(sec().child(sec_label("Where it goes", None, cx)).children(rows).into_any_element());
        }

        let st = self.ctx.services.power_profiles.state.read(cx).clone();
        if st.available && !st.profiles.is_empty() {
            let profiles = st.profiles.clone();
            // Nothing is chosen while the daemon has not said what is active.
            let at = st.active.and_then(|a| profiles.iter().position(|p| *p == a)).unwrap_or(usize::MAX);
            let pick = kit::pick("power-mode", at).items(profiles.iter().map(|p| p.short())).on_pick(cx.listener(move |this, i: &usize, _, cx| {
                if let Some(p) = profiles.get(*i) {
                    this.ctx.services.power_profiles.handle.set(*p);
                    cx.notify();
                }
            }));
            out.push(
                sec()
                    .child(sec_label("Power mode", None, cx))
                    .child(pick)
                    .children(mode_text(&st).map(|s| kit::meta(s, cx).mt(px(10.))))
                    .into_any_element(),
            );
        }

        let facts = facts(&b);
        if !facts.is_empty() {
            out.push(kit::facts(facts, cx).mx(px(20.)).mt(px(14.)).pt(px(10.)).border_t_1().border_color(t.line).into_any_element());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_powerprofiles::Hold;

    use super::*;

    fn s(t_ms: u64, w: f32) -> PowerSample {
        PowerSample { t_ms, w }
    }

    fn laptop() -> BatteryInfo {
        BatteryInfo {
            percent: 86,
            status: BatteryStatus::Discharging,
            power_w: Some(6.2),
            energy_wh: Some(35.13),
            energy_full_wh: Some(40.9),
            energy_full_design_wh: Some(44.9),
            cycle_count: Some(214),
            ac_online: Some(false),
        }
    }

    #[test]
    fn the_chart_keeps_its_gaps() {
        let now = 1_000_000;
        let v = ten_minutes(&[s(now - 700_000, 5.), s(now - 599_000, 10.), s(now - 595_000, 20.), s(now - 4_000, 30.), s(now, 40.)], now);
        assert_eq!(v.len(), 61);
        assert_eq!(v[1], Some(15.), "the mean of a step");
        assert!(v[2..60].iter().all(Option::is_none), "a hole stays one");
        assert_eq!(v[60], Some(40.), "now is not a mean");
        assert!(ten_minutes(&[], now).iter().all(Option::is_none));
    }

    #[test]
    fn as_on_the_board() {
        let b = laptop();
        assert_eq!(lasts(&b, Some(6.2)).as_deref(), Some("5 h 40 min left"), "SettingsPages");
        assert_eq!(row_text(&b, Some(6.2)), "86%, 5 h 40 min left");
        assert_eq!(sentence(&b, b.draw_w()), "86%, using 6.2 W right now.");
        assert_eq!(facts(&b), [("Health", "91%, 214 cycles".to_string()), ("Holds", "40.9 of 44.9 Wh".to_string())]);
    }

    #[test]
    fn on_the_charger_and_with_little_known() {
        let b = laptop();
        assert_eq!((lasts(&b, None), row_text(&b, None)), (None, "86%".into()));
        let c = BatteryInfo { status: BatteryStatus::Charging, power_w: Some(5.77), ..b.clone() };
        assert_eq!(lasts(&c, None).as_deref(), Some("1 h to full"));
        assert_eq!(sentence(&c, None), "86%, charging at 5.8 W.");
        let held = BatteryInfo { status: BatteryStatus::Full, percent: 80, ..c.clone() };
        assert_eq!(row_text(&held, None), "80%, not charging");
        assert_eq!(row_text(&BatteryInfo { percent: 100, ..held.clone() }, None), "100%, full");
        assert_eq!(sentence(&held, Some(9.)), "80%, on the charger, using 9.0 W right now.");
        assert!(facts(&BatteryInfo::default()).is_empty());
    }

    #[test]
    fn mode_lines() {
        let mut st = PowerProfilesState { available: true, active: Some(Profile::Balanced), profiles: Profile::ALL.to_vec(), ..Default::default() };
        assert_eq!(mode_text(&st).as_deref(), Some("Follows what you are doing."), "SettingsPages");
        st.active = Some(Profile::Performance);
        st.degraded = Some("lap-detected".into());
        assert_eq!(mode_text(&st).as_deref(), Some("Performance is limited: on a lap."));
        st.holds = vec![Hold { profile: Some(Profile::Performance), application_id: "org.gnome.Builder".into(), reason: "Compiling".into() }];
        assert_eq!(mode_text(&st).as_deref(), Some("Held by org.gnome.Builder: Compiling."));
        assert_eq!(mode_text(&PowerProfilesState::default()), None);
    }
}
