//! Worst-case values for the status block, for screenshots and layout checks in the nested
//! session: `ASHD_BAR_FIXTURE=worst` (honoured only with `ASHD_NESTED=1`, never on a real
//! desktop; `worst-desktop` is the same without a battery). CPU 100 %, memory at its widest label, battery 100 % charging, volume 150 %,
//! an unread notification. The network readout comes from `ASHD_NET_MOCK` (`vpn` shows the
//! widest one: wired speed plus a VPN name), the layout chip from the nested niri config.
//!
//! The value is a comma-separated list: one readout set (`worst`, `worst-desktop`,
//! `worst-read`, `calm`) and any of `tray=N` (N Active tray items), `attention=N`
//! (NeedsAttention), `passive=N`; e.g. `calm,tray=4` or `worst,tray=4,passive=2`. The tray
//! items replace the real ones (no D-Bus needed): titles `Fixture 1` …, no icon file, so the
//! bar draws its generic application glyph.

use ashd_svc_sysinfo::{BatteryInfo, BatteryStatus, SysinfoState};
use ashd_svc_tray::{Status, TrayItem};

/// What to force.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fixture {
    /// Every readout at its widest value.
    Worst,
    /// The same on a machine without a battery.
    WorstDesktop,
    /// [`Fixture::Worst`] without the forced unread dot: a real notification flips it (the
    /// motion harness watches the dot pop in).
    WorstRead,
    /// The opposite: the narrowest readouts (`0%`, `1.2G`, volume 50, no battery, nothing
    /// unread), so the status block has room for tray items and the motion harness can watch
    /// them come and go.
    Calm,
}

/// Fake tray items to show instead of the real ones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayFixture {
    pub active: usize,
    pub attention: usize,
    pub passive: usize,
}

impl TrayFixture {
    pub fn is_empty(&self) -> bool {
        self.active + self.attention + self.passive == 0
    }

    /// The items, in registration order: Active, NeedsAttention, Passive.
    pub fn items(&self) -> Vec<TrayItem> {
        let statuses = std::iter::repeat_n(Status::Active, self.active)
            .chain(std::iter::repeat_n(Status::NeedsAttention, self.attention))
            .chain(std::iter::repeat_n(Status::Passive, self.passive));
        statuses
            .enumerate()
            .map(|(i, status)| TrayItem {
                id: format!("fixture-{}/StatusNotifierItem", i + 1),
                bus_name: format!("fixture-{}", i + 1),
                object_path: "/StatusNotifierItem".into(),
                app_id: format!("fixture-{}", i + 1),
                title: format!("Fixture {}", i + 1),
                status,
                ..TrayItem::default()
            })
            .collect()
    }
}

/// What `ASHD_BAR_FIXTURE` asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spec {
    pub readouts: Option<Fixture>,
    pub tray: TrayFixture,
}

/// The fixture requested by the environment (nothing outside the nested session).
pub fn from_env() -> Spec {
    let nested = std::env::var_os("ASHD_NESTED").is_some_and(|v| v == "1");
    parse(nested, std::env::var("ASHD_BAR_FIXTURE").ok().as_deref())
}

fn parse(nested: bool, value: Option<&str>) -> Spec {
    let mut spec = Spec::default();
    let Some(value) = value.filter(|_| nested) else { return spec };
    for word in value.split(',').map(str::trim) {
        let count = |key: &str| word.strip_prefix(key).and_then(|n| n.parse::<usize>().ok()).map(|n| n.min(MAX_TRAY));
        match word {
            "worst" => spec.readouts = Some(Fixture::Worst),
            "worst-desktop" => spec.readouts = Some(Fixture::WorstDesktop),
            "worst-read" => spec.readouts = Some(Fixture::WorstRead),
            "calm" => spec.readouts = Some(Fixture::Calm),
            _ => {
                if let Some(n) = count("tray=") {
                    spec.tray.active = n;
                } else if let Some(n) = count("attention=") {
                    spec.tray.attention = n;
                } else if let Some(n) = count("passive=") {
                    spec.tray.passive = n;
                }
            }
        }
    }
    spec
}

/// Most fake tray items of one kind.
const MAX_TRAY: usize = 24;

/// The forced readouts.
pub struct Forced {
    /// Volume percent and muted flag of the default sink.
    pub volume: (u32, bool),
    pub unread: bool,
}

impl Fixture {
    pub fn apply(self, sys: &mut SysinfoState) -> Forced {
        match self {
            Fixture::Calm => {
                sys.ready = true;
                sys.cpu = 0.0;
                sys.mem_total = 16 << 30;
                sys.mem_used = (1.2 * (1u64 << 30) as f64) as u64;
                sys.battery = None;
                Forced { volume: (50, false), unread: false }
            }
            Fixture::Worst | Fixture::WorstDesktop | Fixture::WorstRead => {
                sys.ready = true;
                sys.cpu = 1.0;
                // 99.9 GiB of 128: the widest memory label (`99.9G`)
                sys.mem_total = 128 << 30;
                sys.mem_used = ((99.9 * (1u64 << 30) as f64) as u64).min(sys.mem_total);
                sys.battery = (self != Fixture::WorstDesktop).then_some(BatteryInfo { percent: 100, status: BatteryStatus::Charging });
                Forced { volume: (150, false), unread: self != Fixture::WorstRead }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn readouts(nested: bool, value: Option<&str>) -> Option<Fixture> {
        parse(nested, value).readouts
    }

    #[test]
    fn only_in_the_nested_session() {
        assert_eq!(readouts(true, Some("worst")), Some(Fixture::Worst));
        assert_eq!(readouts(true, Some("worst-desktop")), Some(Fixture::WorstDesktop));
        assert_eq!(readouts(true, Some("worst-read")), Some(Fixture::WorstRead));
        assert_eq!(readouts(true, Some("calm")), Some(Fixture::Calm));
        assert_eq!(parse(false, Some("worst")), Spec::default());
        assert_eq!(parse(false, Some("calm,tray=4")), Spec::default());
        assert_eq!(parse(true, Some("nope")), Spec::default());
        assert_eq!(parse(true, None), Spec::default());
    }

    #[test]
    fn tray_items_are_part_of_the_value() {
        let s = parse(true, Some("calm,tray=4"));
        assert_eq!(s.readouts, Some(Fixture::Calm));
        assert_eq!(s.tray, TrayFixture { active: 4, attention: 0, passive: 0 });
        let s = parse(true, Some("worst, tray=3 ,passive=2,attention=1"));
        assert_eq!(s.readouts, Some(Fixture::Worst));
        assert_eq!(s.tray, TrayFixture { active: 3, attention: 1, passive: 2 });
        // tray items alone keep the real readouts
        let s = parse(true, Some("tray=2"));
        assert_eq!((s.readouts, s.tray.active), (None, 2));
        assert_eq!(parse(true, Some("tray=lots")).tray, TrayFixture::default());
        assert_eq!(parse(true, Some("tray=999")).tray.active, MAX_TRAY);
        let items = TrayFixture { active: 2, attention: 1, passive: 1 }.items();
        assert_eq!(items.iter().map(|i| i.status).collect::<Vec<_>>(), [Status::Active, Status::Active, Status::NeedsAttention, Status::Passive]);
        let mut ids: Vec<_> = items.iter().map(|i| i.id.clone()).collect();
        ids.dedup();
        assert_eq!(ids.len(), 4, "ids are unique");
        assert!(TrayFixture::default().items().is_empty());
    }

    #[test]
    fn worst_is_the_widest_label() {
        let mut sys = SysinfoState::default();
        let forced = Fixture::Worst.apply(&mut sys);
        assert_eq!(sys.mem_used_label(), "99.9G");
        assert_eq!(sys.cpu, 1.0);
        assert_eq!(forced.volume, (150, false));
        assert!(sys.battery.is_some());
        let mut desktop = SysinfoState::default();
        Fixture::WorstDesktop.apply(&mut desktop);
        assert!(desktop.battery.is_none());
        assert!(forced.unread);
        assert!(!Fixture::WorstRead.apply(&mut SysinfoState::default()).unread);
        let mut calm = SysinfoState::default();
        let forced = Fixture::Calm.apply(&mut calm);
        assert!(calm.battery.is_none() && !forced.unread);
        assert_eq!(calm.mem_used_label(), "1.2G");
    }
}
