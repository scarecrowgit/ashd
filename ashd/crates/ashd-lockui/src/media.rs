//! What is playing. The binary fills [`Media`] from MPRIS; the boards' face shows one line in
//! the foot, the classic one a card (`classic/media.rs`).

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use ashd_gfx::vello::peniko;

/// The track on the lock screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Only the classic card shows these: the others stay empty, so that nothing is redrawn
    /// for them.
    pub card: Option<Card>,
}

/// What the classic card shows beside title and artist.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub album: String,
    pub position: Option<Duration>,
    pub length: Option<Duration>,
    /// When `position` was read: while playing, the bar runs on from there.
    pub read_at: Option<Instant>,
    /// The cover (decoded by the binary), else the music glyph.
    pub art: Option<Art>,
}

/// Decoded cover pixels: straight-alpha RGBA8, row-major.
#[derive(Clone, Debug, PartialEq)]
pub struct Art(pub(crate) peniko::ImageData);

impl Art {
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
            return None;
        }
        Some(Self(peniko::ImageData {
            data: peniko::Blob::new(Arc::new(rgba)),
            format: peniko::ImageFormat::Rgba8,
            alpha_type: peniko::ImageAlphaType::Alpha,
            width,
            height,
        }))
    }
}

fn joined(parts: [&str; 2], by: &str) -> String {
    parts.into_iter().map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(by)
}

impl Media {
    /// "Night ferry, Halden"; either part may be missing.
    pub fn line(&self) -> String {
        let line = joined([&self.title, &self.artist], ", ");
        if line.is_empty() { "Unknown track".into() } else { line }
    }

    /// `artist · album` (either may be missing).
    pub(crate) fn subtitle(&self) -> String {
        joined([&self.artist, self.card.as_ref().map_or("", |c| &c.album)], " · ")
    }

    /// The position now (`now` past `read_at` while playing), at most the length.
    pub(crate) fn position_at(&self, now: Instant) -> Option<Duration> {
        let card = self.card.as_ref()?;
        let run = match (self.playing, card.read_at) {
            (true, Some(at)) => now.saturating_duration_since(at),
            _ => Duration::ZERO,
        };
        let p = card.position? + run;
        Some(card.length.map_or(p, |l| p.min(l)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_then_artist() {
        let m = |title: &str, artist: &str| Media { title: title.into(), artist: artist.into(), ..Media::default() }.line();
        assert_eq!(m("Night ferry", "Halden"), "Night ferry, Halden");
        assert_eq!(m("Night ferry", " "), "Night ferry");
        assert_eq!(m("", "Halden"), "Halden");
        assert_eq!(m("", ""), "Unknown track");
    }

    #[test]
    fn position_runs_while_playing_and_stops_at_the_end() {
        let t0 = Instant::now();
        let card = Card {
            album: "Die Lit".into(),
            position: Some(Duration::from_secs(10)),
            length: Some(Duration::from_secs(12)),
            read_at: Some(t0),
            art: None,
        };
        let mut m = Media { artist: "Playboi Carti".into(), playing: true, card: Some(card), ..Media::default() };
        assert_eq!(m.subtitle(), "Playboi Carti · Die Lit");
        assert_eq!(m.position_at(t0 + Duration::from_secs(1)), Some(Duration::from_secs(11)));
        assert_eq!(m.position_at(t0 + Duration::from_secs(9)), Some(Duration::from_secs(12)), "clamped to the length");
        m.playing = false;
        assert_eq!(m.position_at(t0 + Duration::from_secs(5)), Some(Duration::from_secs(10)), "paused: stands still");
        assert!(Art::from_rgba(2, 2, vec![0; 16]).is_some());
        assert!(Art::from_rgba(2, 2, vec![0; 15]).is_none());
    }
}
