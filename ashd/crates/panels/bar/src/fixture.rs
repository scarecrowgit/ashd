//! Worst-case values for the status block, for screenshots and layout checks in the nested
//! session: `ASHD_BAR_FIXTURE=worst` (honoured only with `ASHD_NESTED=1`, never on a real
//! desktop; `worst-desktop` is the same without a battery; `volume[:N]` forces only a sink, at 62 % or N %). CPU 100 %, memory at its widest label, battery 100 % charging at `100W`, volume 150 %,
//! unread notifications. `board`, `board-laptop`, `board-low` are the figures of Bar.png and
//! BarStates.png. The network readout comes from `ASHD_NET_MOCK`, the devices from
//! `ASHD_BT_MOCK`, a recording from `ASHD_RECORDING_FIXTURE`, the layout from the nested niri config.

use ashd_svc_sysinfo::{BatteryInfo, BatteryStatus, RaplPower, SysinfoState};

/// What to force.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fixture {
    /// Every readout at its widest value.
    Worst,
    /// The same on a machine without a battery.
    WorstDesktop,
    /// [`Fixture::Worst`] without the forced unread count: a real notification brings it (the
    /// motion harness watches the count come in).
    WorstRead,
    /// The opposite: the narrowest readouts (`0%`, `1.2G`, volume 50, no battery, nothing
    /// unread), so the status block has room for the now-playing control and the motion harness
    /// can watch it come and go.
    Calm,
    /// Only a sound sink, at 62 % (`volume`) or the given percent (`volume:45`; the nested
    /// session has no audio): every other readout is real, so the battery's states
    /// (`ASHD_POWER_SUPPLY_ROOT`) show next to the volume group.
    Volume(u32),
    /// Bar.png: 12 %, 6.7G, volume 62, 3 unread.
    Board,
    /// BarStates.png "Laptop": the same with 86 %, 6.2W.
    BoardLaptop,
    /// BarStates.png "Laptop, 38 minutes left": 9 %.
    BoardLow,
}

/// The fixture requested by the environment, if any.
pub fn from_env() -> Option<Fixture> {
    let nested = std::env::var_os("ASHD_NESTED").is_some_and(|v| v == "1");
    parse(nested, std::env::var("ASHD_BAR_FIXTURE").ok().as_deref())
}

/// `ASHD_BAR_WIFI=0..100` (nested session only): the signal strength of a connected Wi-Fi.
pub fn wifi_strength() -> Option<u8> {
    let nested = std::env::var_os("ASHD_NESTED").is_some_and(|v| v == "1");
    std::env::var("ASHD_BAR_WIFI").ok().filter(|_| nested)?.parse::<u8>().ok().map(|s| s.min(100))
}

fn parse(nested: bool, value: Option<&str>) -> Option<Fixture> {
    match (nested, value) {
        (true, Some("worst")) => Some(Fixture::Worst),
        (true, Some("worst-desktop")) => Some(Fixture::WorstDesktop),
        (true, Some("worst-read")) => Some(Fixture::WorstRead),
        (true, Some("calm")) => Some(Fixture::Calm),
        (true, Some("board")) => Some(Fixture::Board),
        (true, Some("board-laptop")) => Some(Fixture::BoardLaptop),
        (true, Some("board-low")) => Some(Fixture::BoardLow),
        (true, Some("volume")) => Some(Fixture::Volume(62)),
        (true, Some(v)) if v.starts_with("volume:") => v["volume:".len()..].parse::<u32>().ok().map(|p| Fixture::Volume(p.min(150))),
        _ => None,
    }
}

/// The forced readouts.
pub struct Forced {
    /// Volume percent and muted flag of the default sink.
    pub volume: (u32, bool),
    /// Unread notifications at least.
    pub unread: usize,
}

impl Fixture {
    pub fn apply(self, sys: &mut SysinfoState) -> Forced {
        match self {
            Fixture::Volume(percent) => Forced { volume: (percent, false), unread: 0 },
            Fixture::Calm => {
                sys.ready = true;
                sys.cpu = 0.0;
                sys.mem_total = 16 << 30;
                sys.mem_used = (1.2 * (1u64 << 30) as f64) as u64;
                sys.battery = None;
                Forced { volume: (50, false), unread: 0 }
            }
            Fixture::Board | Fixture::BoardLaptop | Fixture::BoardLow => {
                let gib = |g: f64| (g * (1u64 << 30) as f64) as u64;
                sys.ready = true;
                sys.cpu = 0.12;
                sys.mem_total = gib(if self == Fixture::Board { 32.0 } else { 15.6 });
                sys.mem_used = gib(6.7);
                sys.rapl = None;
                sys.power_history.clear();
                let (percent, energy) = if self == Fixture::BoardLow { (9, 3.93) } else { (86, 40.4) };
                sys.battery = (self != Fixture::Board).then_some(BatteryInfo {
                    percent,
                    status: BatteryStatus::Discharging,
                    power_w: Some(6.2),
                    energy_wh: Some(energy),
                    ..Default::default()
                });
                Forced { volume: (62, false), unread: 3 }
            }
            Fixture::Worst | Fixture::WorstDesktop | Fixture::WorstRead => {
                sys.ready = true;
                sys.cpu = 1.0;
                // 99.9 GiB of 128: the widest memory label (`99.9G`)
                sys.mem_total = 128 << 30;
                sys.mem_used = ((99.9 * (1u64 << 30) as f64) as u64).min(sys.mem_total);
                sys.battery = (self != Fixture::WorstDesktop).then_some(BatteryInfo { percent: 100, status: BatteryStatus::Charging, ..Default::default() });
                // the widest draw readout (`100W`, the platform counter on the charger)
                sys.rapl = sys.battery.is_some().then_some(RaplPower { t_ms: 0, package_w: 40.0, cores_w: 30.0, gpu_w: 5.0, psys_w: Some(99.9) });
                Forced { volume: (150, false), unread: if self == Fixture::WorstRead { 0 } else { 120 } }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_in_the_nested_session() {
        assert_eq!(parse(true, Some("worst")), Some(Fixture::Worst));
        assert_eq!(parse(true, Some("worst-desktop")), Some(Fixture::WorstDesktop));
        assert_eq!(parse(true, Some("worst-read")), Some(Fixture::WorstRead));
        assert_eq!(parse(true, Some("calm")), Some(Fixture::Calm));
        assert_eq!(parse(true, Some("board-low")), Some(Fixture::BoardLow));
        assert_eq!(parse(true, Some("volume")), Some(Fixture::Volume(62)));
        assert_eq!(parse(true, Some("volume:5")), Some(Fixture::Volume(5)));
        assert_eq!(parse(true, Some("volume:400")), Some(Fixture::Volume(150)));
        assert_eq!(parse(true, Some("volume:x")), None);
        assert_eq!(parse(false, Some("volume")), None);
        assert_eq!(parse(false, Some("worst")), None);
        assert_eq!(parse(true, Some("nope")), None);
        assert_eq!(parse(true, None), None);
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
        assert!(forced.unread > 99);
        assert_eq!(Fixture::WorstRead.apply(&mut SysinfoState::default()).unread, 0);
        let mut calm = SysinfoState::default();
        let forced = Fixture::Calm.apply(&mut calm);
        assert!(calm.battery.is_none() && forced.unread == 0);
        assert_eq!(calm.mem_used_label(), "1.2G");
        // the volume fixture leaves the machine's own readouts alone
        let mut real = SysinfoState { cpu: 0.25, ..Default::default() };
        let before = real.clone();
        let forced = Fixture::Volume(62).apply(&mut real);
        assert_eq!((forced.volume, forced.unread), ((62, false), 0));
        assert_eq!(real, before);
    }
}
