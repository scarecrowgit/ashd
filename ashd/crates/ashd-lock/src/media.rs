//! What is playing: the MPRIS service on the user's session bus, turned into [`Media`] on a
//! worker thread and handed to the event loop. The boards' lock may pause and resume it
//! ([`Control`]); nothing else of the player can be reached from here. The classic lock only
//! shows it, on a card that also wants the cover (decoded here, `image`) and the position.

use std::{path::PathBuf, time::Instant};

use ashd_lockui::{Art, Card, Media};
use ashd_svc_mpris::{Handle, MprisState, PlaybackStatus, Player};

/// Covers larger than this on a side are scaled down before they reach the GPU.
const MAX_ART: u32 = 256;

/// The cover decoded last.
type Cover = Option<(PathBuf, Option<Art>)>;

/// Pause / resume, and only that.
pub struct Control(Handle);

impl Control {
    pub fn play_pause(&self) {
        self.0.play_pause();
    }
}

/// Start the worker; `send` gets every change (`None`: nothing plays). `card`: for the classic
/// card, whose position is polled; the other face shows none and asks for none.
pub fn spawn(card: bool, send: impl Fn(Option<Media>) + Send + 'static) -> Control {
    let (handle, rx) = ashd_svc_mpris::start();
    if !card {
        handle.set_position_polling(false);
    }
    let spawned = std::thread::Builder::new().name("ashd-lock-media".into()).spawn(move || {
        let mut cover = None;
        let mut last: Option<Media> = None;
        while let Ok(state) = rx.recv_blocking() {
            let mut media = media_of(&state);
            if card && let (Some(m), Some(p)) = (&mut media, shown(&state)) {
                m.card = Some(card_of(p, &mut cover));
            }
            if media != last {
                last = media.clone();
                send(media);
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("media: no worker thread: {e}");
    }
    Control(handle)
}

/// The player to show: the active one (the one `PlayPause` goes to), if it is playing or
/// paused and knows its track.
fn shown(state: &MprisState) -> Option<&Player> {
    let p = state.active_player()?;
    (p.status != PlaybackStatus::Stopped && !p.track.is_blank()).then_some(p)
}

fn media_of(state: &MprisState) -> Option<Media> {
    let p = shown(state)?;
    Some(Media { title: p.track.title.clone(), artist: p.track.artist_line(), playing: p.is_playing(), card: None })
}

fn card_of(p: &Player, cover: &mut Cover) -> Card {
    let t = &p.track;
    let art = t.art_path.as_ref().and_then(|path| {
        if cover.as_ref().is_none_or(|(p, _)| p != path) {
            *cover = Some((path.clone(), decode(path)));
        }
        cover.as_ref().and_then(|(_, a)| a.clone())
    });
    Card { album: t.album.clone(), position: Some(p.position), length: t.length, read_at: Some(Instant::now()), art }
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
    fn a_line_while_playing_or_paused() {
        let m = media_of(&state(PlaybackStatus::Playing, "Flex")).unwrap();
        assert_eq!((m.line().as_str(), m.playing), ("Flex, Playboi Carti", true));
        assert!(!media_of(&state(PlaybackStatus::Paused, "Flex")).unwrap().playing);
        assert_eq!(media_of(&state(PlaybackStatus::Stopped, "Flex")), None, "stopped: nothing");
        assert_eq!(media_of(&MprisState::default()), None);
    }

    #[test]
    fn the_card_adds_album_and_length() {
        let mut s = state(PlaybackStatus::Playing, "Flex");
        s.players[0].track.length = Some(std::time::Duration::from_secs(134));
        let card = card_of(shown(&s).unwrap(), &mut None);
        assert_eq!((card.album.as_str(), card.length, card.art), ("Die Lit", Some(std::time::Duration::from_secs(134)), None));
        assert_eq!(media_of(&s).unwrap().card, None, "nothing to redraw for where no card is shown");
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
