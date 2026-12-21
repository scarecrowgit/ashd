//! System battery from `/sys/class/power_supply` (level, state, watts, energy, health) and
//! the RAPL power split published by the root `ashd-power` helper.
//!
//! Test seams: `ASHD_POWER_SUPPLY_ROOT` replaces `/sys/class/power_supply` (a directory of
//! fake supplies, the same files as sysfs), `ASHD_POWER_RAPL` replaces
//! `/run/ashd-power/rapl.json`.

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BatteryStatus {
    Charging,
    Discharging,
    Full,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatteryInfo {
    /// 0..=100.
    pub percent: u8,
    pub status: BatteryStatus,
    /// Watts out of (discharging) or into (charging) the battery, when the kernel says.
    pub power_w: Option<f32>,
    /// Energy now / when full / when new, Wh.
    pub energy_wh: Option<f32>,
    pub energy_full_wh: Option<f32>,
    pub energy_full_design_wh: Option<f32>,
    pub cycle_count: Option<u32>,
    /// A `Mains` supply exists and is online (`None`: the machine reports no mains supply).
    pub ac_online: Option<bool>,
}

impl BatteryInfo {
    /// On the charger: a mains supply is online, or the battery says it is charging / full.
    pub fn plugged(&self) -> bool {
        self.ac_online.unwrap_or(matches!(self.status, BatteryStatus::Charging | BatteryStatus::Full))
    }

    pub fn charging(&self) -> bool {
        self.status == BatteryStatus::Charging
    }

    /// Full capacity against the design capacity, percent (`82`).
    pub fn health_percent(&self) -> Option<u8> {
        let (full, design) = (self.energy_full_wh?, self.energy_full_design_wh?);
        (design > 0.0 && full > 0.0).then(|| ((full / design) * 100.0).round().clamp(0.0, 100.0) as u8)
    }

    /// The machine's draw from the battery: the battery's watts while discharging.
    pub fn draw_w(&self) -> Option<f32> {
        (self.status == BatteryStatus::Discharging).then_some(self.power_w).flatten()
    }

    /// Time until empty (discharging) or full (charging) at `watts` (pass an average to keep
    /// the figure steady); `None` below a quarter watt or without energy figures.
    pub fn time_left(&self, watts: f32) -> Option<Duration> {
        if !watts.is_finite() || watts < 0.25 {
            return None;
        }
        let now = self.energy_wh?;
        let wh = match self.status {
            BatteryStatus::Discharging => now,
            BatteryStatus::Charging => (self.energy_full_wh? - now).max(0.0),
            _ => return None,
        };
        let secs = wh / watts * 3600.0;
        (secs.is_finite() && secs < 100.0 * 3600.0).then(|| Duration::from_secs(secs.round() as u64))
    }
}

/// `3h 05m`, `42m`, `0m`.
pub fn format_duration(d: Duration) -> String {
    let mins = (d.as_secs() + 30) / 60;
    let (h, m) = (mins / 60, mins % 60);
    if h > 0 { format!("{h}h {m:02}m") } else { format!("{m}m") }
}

/// Watts for a readout: one decimal under 10, whole watts above (`6.2`, `14`).
pub fn format_watts(w: f32) -> String {
    let w = if w.is_finite() { w.max(0.0) } else { 0.0 };
    if w < 9.95 { format!("{w:.1}") } else { format!("{:.0}", w.min(999.0)) }
}

fn read(dir: &Path, f: &str) -> Option<String> {
    fs::read_to_string(dir.join(f)).ok().map(|s| s.trim().to_string())
}

fn micro(dir: &Path, f: &str) -> Option<f64> {
    read(dir, f)?.parse::<f64>().ok().map(|v| v / 1e6)
}

/// Is the directory a system battery (`type == Battery`, not a peripheral, present)?
fn is_system_battery(dir: &Path) -> bool {
    read(dir, "type").as_deref() == Some("Battery") && read(dir, "scope").as_deref() != Some("Device") && read(dir, "present").as_deref() != Some("0")
}

fn supplies(root: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<_> = fs::read_dir(root).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    entries.sort();
    entries
}

/// The first system battery (supplies enumerated by `type`, never by name: `BAT0`, `BAT1`,
/// `CMB0` …; a wireless mouse with `scope == Device` is not the laptop battery).
pub fn sample_at(root: &Path) -> Option<BatteryInfo> {
    let all = supplies(root);
    let mains: Vec<bool> = all.iter().filter(|d| read(d, "type").as_deref() == Some("Mains")).map(|d| read(d, "online").as_deref() == Some("1")).collect();
    let ac_online = (!mains.is_empty()).then(|| mains.iter().any(|o| *o));
    all.iter().filter(|d| is_system_battery(d)).find_map(|dir| {
        let dir = dir.as_path();
        // voltage for the charge_* (µAh) / current_now (µA) variants
        let volts = micro(dir, "voltage_now").filter(|v| *v > 0.0);
        let energy = |e: &str, c: &str| micro(dir, e).or_else(|| Some(micro(dir, c)? * volts?)).map(|v| v as f32);
        let energy_wh = energy("energy_now", "charge_now");
        let energy_full_wh = energy("energy_full", "charge_full");
        let energy_full_design_wh = energy("energy_full_design", "charge_full_design");
        let percent = read(dir, "capacity").and_then(|c| c.parse::<u16>().ok()).map(|c| c.min(100) as u8).or_else(|| {
            let (now, full) = (energy_wh?, energy_full_wh?);
            (full > 0.0).then(|| ((now / full) * 100.0).round().clamp(0.0, 100.0) as u8)
        })?;
        let status = match read(dir, "status").as_deref() {
            Some("Charging") => BatteryStatus::Charging,
            Some("Discharging") => BatteryStatus::Discharging,
            // held at a charge limit on the charger: not discharging
            Some("Not charging") if ac_online == Some(true) => BatteryStatus::Full,
            Some("Not charging") => BatteryStatus::Discharging,
            Some("Full") => BatteryStatus::Full,
            _ => BatteryStatus::Unknown,
        };
        // some firmware reports a signed value (negative while discharging)
        let power_w = micro(dir, "power_now")
            .or_else(|| Some(micro(dir, "current_now")? * volts?))
            .map(|w| w.abs() as f32)
            .filter(|w| w.is_finite() && *w < 500.0);
        let cycle_count = read(dir, "cycle_count").and_then(|c| c.parse::<u32>().ok()).filter(|c| *c > 0);
        Some(BatteryInfo { percent, status, power_w, energy_wh, energy_full_wh, energy_full_design_wh, cycle_count, ac_online })
    })
}

/// `ASHD_POWER_SUPPLY_ROOT`, else `/sys/class/power_supply`.
pub fn supply_root() -> PathBuf {
    std::env::var_os("ASHD_POWER_SUPPLY_ROOT").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/sys/class/power_supply"))
}

pub fn sample() -> Option<BatteryInfo> {
    sample_at(&supply_root())
}

// ── RAPL split ───────────────────────────────────────────────────────────────────────────

/// Averaged RAPL watts from the root helper (`/run/ashd-power/rapl.json`):
/// `{"t_ms": <unix ms>, "package_w": f64, "cores_w": f64, "gpu_w": f64, "psys_w": f64|null}`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RaplPower {
    pub t_ms: u64,
    /// The whole CPU package (cores + GPU + the rest of the SoC).
    pub package_w: f32,
    pub cores_w: f32,
    /// `uncore` on Intel client parts: the integrated GPU.
    pub gpu_w: f32,
    /// The whole platform (`psys`), where the firmware has it.
    pub psys_w: Option<f32>,
}

/// Older than this, the file is treated as absent (the helper stopped).
pub const RAPL_STALE: Duration = Duration::from_secs(15);

/// `ASHD_POWER_RAPL`, else `/run/ashd-power/rapl.json`.
pub fn rapl_path() -> PathBuf {
    std::env::var_os("ASHD_POWER_RAPL").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/run/ashd-power/rapl.json"))
}

/// The number (or `null`) after `"key":` in a flat JSON object. Enough for the helper's
/// fixed format without a JSON dependency.
fn json_field(text: &str, key: &str) -> Option<Option<f64>> {
    let at = text.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = text[at..].trim_start().strip_prefix(':')?.trim_start();
    let end = rest.find([',', '}']).unwrap_or(rest.len());
    let v = rest[..end].trim();
    if v == "null" {
        return Some(None);
    }
    v.parse::<f64>().ok().filter(|x| x.is_finite()).map(Some)
}

/// No machine this shell runs on draws more from one RAPL domain. A sample above it is a
/// broken helper (one once reported the energy used since boot as watts), and showing
/// "979 W" is worse than showing nothing: the whole sample is dropped.
pub const RAPL_MAX_W: f32 = 500.0;

pub fn parse_rapl(text: &str) -> Option<RaplPower> {
    let num = |k: &str| json_field(text, k).flatten().map(|v| v.max(0.0) as f32);
    let r = RaplPower {
        t_ms: json_field(text, "t_ms").flatten()? as u64,
        package_w: num("package_w")?,
        cores_w: num("cores_w")?,
        gpu_w: num("gpu_w")?,
        psys_w: num("psys_w"),
    };
    let sane = [Some(r.package_w), Some(r.cores_w), Some(r.gpu_w), r.psys_w].into_iter().flatten().all(|w| w <= RAPL_MAX_W);
    sane.then_some(r)
}

/// The RAPL sample at `path`, if it exists and is fresh at `now_ms` (unix ms).
pub fn rapl_at(path: &Path, now_ms: u64) -> Option<RaplPower> {
    let r = parse_rapl(&fs::read_to_string(path).ok()?)?;
    (now_ms.abs_diff(r.t_ms) <= RAPL_STALE.as_millis() as u64).then_some(r)
}

pub fn unix_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// One row of "where it goes".
#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    pub label: &'static str,
    pub watts: f32,
}

/// What RAPL can say, in measured numbers only: CPU cores, GPU, the rest of the SoC
/// (package − cores − GPU) and, when the whole machine's draw is known (the battery's
/// discharge `draw_w`, which is the real figure and the one the view's headline shows; on
/// the charger `psys`, which reads about a tenth low on the Surface), everything outside
/// the package (screen, Wi-Fi, memory, SSD …), which RAPL cannot split further. The total
/// is the second value.
pub fn breakdown(rapl: &RaplPower, draw_w: Option<f32>) -> (Vec<Share>, f32) {
    let rest_soc = (rapl.package_w - rapl.cores_w - rapl.gpu_w).max(0.0);
    let mut rows = vec![
        Share { label: "CPU cores", watts: rapl.cores_w },
        Share { label: "GPU", watts: rapl.gpu_w },
        Share { label: "Rest of chip", watts: rest_soc },
    ];
    let total = draw_w.or(rapl.psys_w).filter(|t| *t > 0.0);
    if let Some(t) = total {
        rows.push(Share { label: "Screen and rest", watts: (t - rapl.package_w).max(0.0) });
    }
    (rows, total.unwrap_or(rapl.package_w).max(rapl.package_w))
}

// ── draw history ─────────────────────────────────────────────────────────────────────────

/// One draw sample: unix ms, watts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PowerSample {
    pub t_ms: u64,
    pub w: f32,
}

/// How far back the history goes (the board's chart: "10 min ago" … "now").
pub const HISTORY: Duration = Duration::from_secs(600);

/// Ring buffer of the machine's draw, kept by the service across samples.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PowerHistory {
    samples: VecDeque<PowerSample>,
}

impl PowerHistory {
    pub fn push(&mut self, t_ms: u64, w: f32) {
        if !w.is_finite() {
            return;
        }
        // a clock step backwards: start over rather than draw a loop
        if self.samples.back().is_some_and(|s| s.t_ms > t_ms) {
            self.samples.clear();
        }
        self.samples.push_back(PowerSample { t_ms, w });
        self.trim(t_ms);
    }

    /// Drop what is older than [`HISTORY`] at `now_ms`.
    pub fn trim(&mut self, now_ms: u64) {
        let keep = now_ms.saturating_sub(HISTORY.as_millis() as u64);
        while self.samples.front().is_some_and(|s| s.t_ms < keep) {
            self.samples.pop_front();
        }
    }

    pub fn samples(&self) -> Vec<PowerSample> {
        self.samples.iter().copied().collect()
    }
}

/// Mean and peak of `samples` newer than `since_ms`.
pub fn avg_peak(samples: &[PowerSample], since_ms: u64) -> Option<(f32, f32)> {
    let w: Vec<f32> = samples.iter().filter(|s| s.t_ms >= since_ms).map(|s| s.w).collect();
    (!w.is_empty()).then(|| (w.iter().sum::<f32>() / w.len() as f32, w.iter().copied().fold(0.0, f32::max)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(name: &str) -> (PathBuf, impl Fn(&str, &str, &str)) {
        let dir = std::env::temp_dir().join(format!("ashd-sysinfo-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let d = dir.clone();
        (dir, move |p: &str, f: &str, v: &str| {
            fs::create_dir_all(d.join(p)).unwrap();
            fs::write(d.join(p).join(f), format!("{v}\n")).unwrap();
        })
    }

    #[test]
    fn finds_system_battery_only() {
        let (dir, w) = tree("bat");
        w("AC", "type", "Mains");
        w("hidpp_battery_0", "type", "Battery");
        w("hidpp_battery_0", "scope", "Device");
        w("hidpp_battery_0", "capacity", "40");
        assert_eq!(sample_at(&dir), None);
        w("BAT0", "type", "Battery");
        w("BAT0", "capacity", "86");
        w("BAT0", "status", "Discharging");
        let b = sample_at(&dir).unwrap();
        assert_eq!((b.percent, b.status, b.ac_online, b.power_w), (86, BatteryStatus::Discharging, Some(false), None));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_the_surface_battery() {
        // the Surface Laptop 4 as found: BAT1 / ADP1, energy in µWh, power in µW
        let (dir, w) = tree("surface");
        w("ADP1", "type", "Mains");
        w("ADP1", "online", "0");
        for (f, v) in [
            ("type", "Battery"),
            ("status", "Discharging"),
            ("capacity", "47"),
            ("power_now", "6162000"),
            ("energy_now", "18071500"),
            ("energy_full", "38450000"),
            ("energy_full_design", "45800000"),
            ("cycle_count", "251"),
        ] {
            w("BAT1", f, v);
        }
        let b = sample_at(&dir).unwrap();
        assert_eq!(b.percent, 47);
        assert!((b.power_w.unwrap() - 6.162).abs() < 1e-4);
        assert_eq!(b.draw_w(), b.power_w);
        assert_eq!(b.health_percent(), Some(84));
        assert_eq!(b.cycle_count, Some(251));
        assert!(!b.plugged());
        // 18.07 Wh at 6.162 W: 2 h 56 min
        assert_eq!(b.time_left(6.162).map(format_duration).as_deref(), Some("2h 56m"));
        w("ADP1", "online", "1");
        w("BAT1", "status", "Charging");
        w("BAT1", "power_now", "20000000");
        let b = sample_at(&dir).unwrap();
        assert!(b.plugged() && b.charging());
        assert_eq!(b.draw_w(), None, "charge power is not the machine's draw");
        // (38.45 − 18.07) Wh at 20 W: 61 min
        assert_eq!(b.time_left(20.0).map(format_duration).as_deref(), Some("1h 01m"));
        w("BAT1", "status", "Not charging");
        assert_eq!(sample_at(&dir).unwrap().status, BatteryStatus::Full, "held on the charger");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn charge_and_current_variants() {
        let (dir, w) = tree("charge");
        for (f, v) in [
            ("type", "Battery"),
            ("status", "Discharging"),
            ("voltage_now", "12000000"),
            ("current_now", "-500000"),
            ("charge_now", "2000000"),
            ("charge_full", "4000000"),
        ] {
            w("CMB0", f, v);
        }
        let b = sample_at(&dir).unwrap();
        assert_eq!(b.percent, 50);
        assert!((b.power_w.unwrap() - 6.0).abs() < 1e-4);
        assert!((b.energy_wh.unwrap() - 24.0).abs() < 1e-4);
        assert_eq!(b.ac_online, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn time_left_edges() {
        let b = BatteryInfo { status: BatteryStatus::Discharging, energy_wh: Some(20.0), energy_full_wh: Some(40.0), ..Default::default() };
        assert_eq!(b.time_left(0.1), None);
        assert_eq!(b.time_left(f32::NAN), None);
        assert_eq!(b.time_left(10.0), Some(Duration::from_secs(7200)));
        assert_eq!(BatteryInfo { status: BatteryStatus::Full, ..b.clone() }.time_left(10.0), None);
        assert_eq!(format_duration(Duration::from_secs(42 * 60)), "42m");
        assert_eq!(format_watts(6.162), "6.2");
        assert_eq!(format_watts(14.8), "15");
        assert_eq!(format_watts(9.96), "10");
        assert_eq!(format_watts(-1.0), "0.0");
    }

    #[test]
    fn rapl_file_and_staleness() {
        let text = r#"{"t_ms": 1765950000000, "package_w": 3.5, "cores_w": 1.25, "gpu_w": 0.5, "psys_w": null}"#;
        let r = parse_rapl(text).unwrap();
        assert_eq!((r.package_w, r.cores_w, r.gpu_w, r.psys_w), (3.5, 1.25, 0.5, None));
        assert_eq!(parse_rapl(r#"{"t_ms":1,"package_w":2,"cores_w":1,"gpu_w":0.5,"psys_w":7.5}"#).unwrap().psys_w, Some(7.5));
        assert_eq!(parse_rapl(r#"{"t_ms": 1, "package_w": 2}"#), None, "fields missing");
        assert_eq!(parse_rapl("garbage"), None);
        assert_eq!(parse_rapl(r#"{"t_ms":1,"package_w":1486.135,"cores_w":1005.142,"gpu_w":68.071,"psys_w":2353.222}"#), None, "absurd watts are dropped");
        assert_eq!(parse_rapl(r#"{"t_ms":1,"package_w":28,"cores_w":20,"gpu_w":3,"psys_w":900}"#), None, "one absurd field drops the sample");
        let path = std::env::temp_dir().join(format!("ashd-rapl-{}.json", std::process::id()));
        fs::write(&path, text).unwrap();
        assert!(rapl_at(&path, 1765950000000 + 14_000).is_some());
        assert_eq!(rapl_at(&path, 1765950000000 + 16_000), None, "stale after 15 s");
        assert_eq!(rapl_at(Path::new("/nonexistent/rapl.json"), 0), None);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn breakdown_uses_measured_numbers_only() {
        let r = RaplPower { t_ms: 0, package_w: 3.5, cores_w: 1.25, gpu_w: 0.5, psys_w: Some(7.0) };
        let (rows, total) = breakdown(&r, Some(6.0));
        let w: Vec<(&str, f32)> = rows.iter().map(|s| (s.label, s.watts)).collect();
        assert_eq!(w, vec![("CPU cores", 1.25), ("GPU", 0.5), ("Rest of chip", 1.75), ("Screen and rest", 2.5)]);
        assert_eq!(total, 6.0, "the battery's draw wins over psys");
        // on the charger: psys is the total
        let (rows, total) = breakdown(&r, None);
        assert_eq!((rows[3].watts, total), (3.5, 7.0));
        // no psys: the battery's draw is the total
        let (rows, total) = breakdown(&RaplPower { psys_w: None, ..r }, Some(6.0));
        assert_eq!((rows[3].watts, total), (2.5, 6.0));
        // no psys, on the charger: nothing outside the package can be said
        let (rows, total) = breakdown(&RaplPower { psys_w: None, ..r }, None);
        assert_eq!((rows.len(), total), (3, 3.5));
        // inconsistent counters never go negative
        let (rows, _) = breakdown(&RaplPower { package_w: 1.0, cores_w: 1.0, gpu_w: 0.5, psys_w: Some(0.5), t_ms: 0 }, None);
        assert!(rows.iter().all(|s| s.watts >= 0.0));
    }

    #[test]
    fn history_keeps_ten_minutes() {
        let mut h = PowerHistory::default();
        for i in 0..400u64 {
            h.push(i * 2000, i as f32);
        }
        let s = h.samples();
        assert_eq!(s.last().unwrap().t_ms, 798_000);
        assert!(s.first().unwrap().t_ms >= 798_000 - 600_000);
        assert_eq!(s.len(), 301);
        let (avg, peak) = avg_peak(&s, 798_000 - 10_000).unwrap();
        assert_eq!((avg, peak), (396.5, 399.0));
        assert_eq!(avg_peak(&s, u64::MAX), None);
        h.push(1000, 1.0);
        assert_eq!(h.samples().len(), 1, "clock went back: start over");
        h.push(2000, f32::NAN);
        assert_eq!(h.samples().len(), 1);
    }
}
