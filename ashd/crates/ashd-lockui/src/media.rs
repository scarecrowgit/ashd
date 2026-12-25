//! What is playing, one line in the foot of the lock screen. The binary fills [`Media`] from
//! MPRIS.

/// The track on the lock screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

impl Media {
    /// "Night ferry, Halden"; either part may be missing.
    pub fn line(&self) -> String {
        let parts: Vec<&str> = [self.title.trim(), self.artist.trim()].into_iter().filter(|s| !s.is_empty()).collect();
        if parts.is_empty() { "Unknown track".into() } else { parts.join(", ") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_then_artist() {
        let m = |title: &str, artist: &str| Media { title: title.into(), artist: artist.into(), playing: true }.line();
        assert_eq!(m("Night ferry", "Halden"), "Night ferry, Halden");
        assert_eq!(m("Night ferry", " "), "Night ferry");
        assert_eq!(m("", "Halden"), "Halden");
        assert_eq!(m("", ""), "Unknown track");
    }
}
