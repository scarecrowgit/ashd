//! What is playing, for the det-07 media card: the MPRIS service on the user's session bus
//! (read only: the lock screen never controls a player), turned into [`Media`] on a worker
//! thread, covers decoded there too (`image`), then handed to the event loop.

use std::{path::PathBuf, time::Instant};

use ashd_lockui::{Art, Media};
use ashd_svc_mpris::{MprisState, PlaybackStatus, Player};

/// Covers larger than this on a side are scaled down before they reach the GPU.
const MAX_ART: u32 = 256;

/// Start the worker; `send` gets every change (`None`: no card).
pub fn spawn(send: impl Fn(Option<Media>) + Send + 'static) {
    let spawned = std::thread::Builder::new().name("ashd-lock-media".into()).spawn(move || {
        let (_handle, rx) = ashd_svc_mpris::start();
        let mut art: Option<(PathBuf, Option<Art>)> = None;
        let mut last: Option<Media> = None;
        while let Ok(state) = rx.recv_blocking() {
            let media = media_of(&state, &mut art);
            if media != last {
                last = media.clone();
                send(media);
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("media: no worker thread: {e}");
    }
}

/// The player to show: the active one, if it is playing or paused and knows its track.
fn shown(state: &MprisState) -> Option<&Player> {
    let p = state.active_player()?;
    (p.status != PlaybackStatus::Stopped && !p.track.is_blank()).then_some(p)
}

fn media_of(state: &MprisState, art: &mut Option<(PathBuf, Option<Art>)>) -> Option<Media> {
    let p = shown(state)?;
    let t = &p.track;
    let subtitle = [t.artist_line(), t.album.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    let cover = t.art_path.as_ref().and_then(|path| {
        if art.as_ref().is_none_or(|(p, _)| p != path) {
            *art = Some((path.clone(), decode(path)));
        }
        art.as_ref().and_then(|(_, a)| a.clone())
    });
    Some(Media {
        title: t.title.clone(),
        subtitle,
        position: Some(p.position),
        length: t.length,
        playing: p.is_playing(),
        read_at: Some(Instant::now()),
        art: cover,
    })
}

fn decode(path: &std::path::Path) -> Option<Art> {
    let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let img = if img.width() > MAX_ART || img.height() > MAX_ART {
        img.resize(MAX_ART, MAX_ART, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    Art::from_rgba(w, h, rgba.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ashd_svc_mpris::Track;

    fn state(status: PlaybackStatus, title: &str) -> MprisState {
        let p = Player {
            bus_name: "org.mpris.MediaPlayer2.spotify".into(),
            status,
            track: Track { title: title.into(), artists: vec!["Playboi Carti".into()], album: "Die Lit".into(), ..Track::default() },
            ..Player::default()
        };
        MprisState { available: true, players: vec![p], active: Some("org.mpris.MediaPlayer2.spotify".into()), ..MprisState::default() }
    }

    #[test]
    fn a_card_while_playing_or_paused() {
        let mut art = None;
        let m = media_of(&state(PlaybackStatus::Playing, "Flex"), &mut art).unwrap();
        assert_eq!((m.title.as_str(), m.subtitle.as_str(), m.playing), ("Flex", "Playboi Carti · Die Lit", true));
        assert!(!media_of(&state(PlaybackStatus::Paused, "Flex"), &mut art).unwrap().playing);
        assert_eq!(media_of(&state(PlaybackStatus::Stopped, "Flex"), &mut art), None, "stopped: no card");
        assert_eq!(media_of(&MprisState::default(), &mut art), None);
    }

    #[test]
    fn covers_are_decoded_and_scaled() {
        let dir = std::env::temp_dir().join(format!("ashd-lock-art-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("c.png");
        image::RgbaImage::from_pixel(640, 640, image::Rgba([1, 2, 3, 255])).save(&p).unwrap();
        assert!(decode(&p).is_some());
        assert!(decode(&dir.join("missing.png")).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
