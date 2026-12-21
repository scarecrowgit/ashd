//! Kernel uevents for the charger.
//!
//! The sampler polls every couple of seconds, which is fine for a percentage but not for
//! "the charger went in": the bar's bolt and the plug sound came up to two seconds late. The
//! kernel says so the moment it happens, as a uevent of the `power_supply` subsystem, and an
//! unprivileged process may listen to those (netlink `NETLINK_KOBJECT_UEVENT`, group 1). This
//! thread asks the sampler for a sample when a mains supply changes; the sysfs files already
//! hold the new state when the event is sent. Battery events (several per minute while the
//! level moves) are left to the timer. Without the socket the service simply keeps polling.

use std::os::fd::AsRawFd;

use nix::sys::socket::{AddressFamily, MsgFlags, NetlinkAddr, SockFlag, SockProtocol, SockType, bind, recv, socket};

/// The kernel's own events (group 2 is udev's re-broadcast).
const KERNEL_GROUP: u32 = 1;

/// Is this uevent a change of a mains supply (`ACTION@devpath\0KEY=VALUE\0…`)?
pub fn is_mains_event(msg: &[u8]) -> bool {
    let mut power_supply = false;
    let mut mains = false;
    for field in msg.split(|b| *b == 0) {
        match field {
            b"SUBSYSTEM=power_supply" => power_supply = true,
            b"POWER_SUPPLY_TYPE=Mains" | b"POWER_SUPPLY_TYPE=USB" => mains = true,
            _ => {}
        }
    }
    power_supply && mains
}

/// Run `on_mains` for every mains uevent, on a thread of its own. Returns at once.
pub fn watch(on_mains: impl Fn() + Send + 'static) {
    let spawned = std::thread::Builder::new().name("ashd-svc-sysinfo-uevent".into()).spawn(move || {
        let fd = match socket(AddressFamily::Netlink, SockType::Datagram, SockFlag::SOCK_CLOEXEC, SockProtocol::NetlinkKObjectUEvent) {
            Ok(fd) => fd,
            Err(e) => return tracing::debug!("sysinfo: no uevent socket ({e}); the charger is polled"),
        };
        if let Err(e) = bind(fd.as_raw_fd(), &NetlinkAddr::new(0, KERNEL_GROUP)) {
            return tracing::debug!("sysinfo: cannot bind the uevent socket ({e}); the charger is polled");
        }
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            match recv(fd.as_raw_fd(), &mut buf, MsgFlags::empty()) {
                Ok(n) if is_mains_event(&buf[..n]) => on_mains(),
                Ok(_) => {}
                Err(nix::errno::Errno::EINTR | nix::errno::Errno::ENOBUFS) => {}
                Err(e) => return tracing::debug!("sysinfo: uevent socket closed ({e}); the charger is polled"),
            }
        }
    });
    if let Err(e) = spawned {
        tracing::debug!("sysinfo: no uevent thread ({e}); the charger is polled");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mains_supplies_count() {
        let adp = b"change@/devices/platform/MSHW0250:00/01:02:01:01:01/power_supply/ADP1\0ACTION=change\0DEVPATH=/devices/platform/MSHW0250:00/01:02:01:01:01/power_supply/ADP1\0SUBSYSTEM=power_supply\0POWER_SUPPLY_NAME=ADP1\0POWER_SUPPLY_TYPE=Mains\0POWER_SUPPLY_ONLINE=1\0SEQNUM=9001\0";
        assert!(is_mains_event(adp));
        let bat = b"change@/devices/platform/MSHW0250:00/01:02:01:01:00/power_supply/BAT1\0ACTION=change\0SUBSYSTEM=power_supply\0POWER_SUPPLY_NAME=BAT1\0POWER_SUPPLY_TYPE=Battery\0POWER_SUPPLY_STATUS=Charging\0";
        assert!(!is_mains_event(bat), "battery events are left to the timer");
        let other = b"add@/devices/pci0000:00/usb1\0ACTION=add\0SUBSYSTEM=usb\0POWER_SUPPLY_TYPE=Mains\0";
        assert!(!is_mains_event(other), "another subsystem");
        assert!(!is_mains_event(b""));
        assert!(!is_mains_event(b"libudev\0\xfe\xed\xca\xfe"), "udev's own framing");
    }
}
