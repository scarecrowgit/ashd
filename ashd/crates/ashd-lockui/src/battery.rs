//! The battery level for the foot row: `/sys/class/power_supply/*` with `type` = Battery and
//! `scope` ≠ Device. Cheap enough to read once a minute; the binaries put it into
//! [`crate::LockUi::battery`].

use std::path::Path;

/// Percent of the first battery; `None` on a machine without one.
pub fn read() -> Option<u32> {
    read_from(Path::new("/sys/class/power_supply"))
}

fn read_from(root: &Path) -> Option<u32> {
    let mut caps: Vec<(String, u32)> = Vec::new();
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let p = entry.path();
        let get = |f: &str| std::fs::read_to_string(p.join(f)).map(|s| s.trim().to_string()).ok();
        if get("type").as_deref() != Some("Battery") || get("scope").as_deref() == Some("Device") {
            continue;
        }
        if let Some(c) = get("capacity").and_then(|c| c.parse().ok()) {
            caps.push((entry.file_name().to_string_lossy().into_owned(), c));
        }
    }
    caps.sort();
    caps.first().map(|(_, c)| *c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_battery_and_skips_peripherals() {
        let dir = std::env::temp_dir().join(format!("ashd-lock-ps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (name, ty, scope, cap) in [("BAT0", "Battery", None, "86"), ("hidpp_battery_0", "Battery", Some("Device"), "40"), ("AC", "Mains", None, "")] {
            let d = dir.join(name);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("type"), ty).unwrap();
            if let Some(s) = scope {
                std::fs::write(d.join("scope"), s).unwrap();
            }
            std::fs::write(d.join("capacity"), cap).unwrap();
        }
        assert_eq!(read_from(&dir), Some(86));
        std::fs::remove_dir_all(dir.join("BAT0")).unwrap();
        assert_eq!(read_from(&dir), None, "a mouse is not the machine");
        assert_eq!(read_from(&dir.join("missing")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
