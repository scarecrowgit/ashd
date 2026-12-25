//! What is playing, for the foot row: the MPRIS service on the user's session bus, turned
//! into [`Media`] on a worker thread and handed to the event loop. The lock screen may pause
//! and resume it ([`Control`]); nothing else of the player can be reached from here.

use ashd_lockui::Media;
use ashd_svc_mpris::{Handle, MprisState, PlaybackStatus, Player};

/// Pause / resume, and only that.
pub struct Control(Handle);

impl Control {
    pub fn play_pause(&self) {
        self.0.play_pause();
    }
}

/// Start the worker; `send` gets every change (`None`: nothing plays).
pub fn spawn(send: impl Fn(Option<Media>) + Send + 'static) -> Control {
    let (handle, rx) = ashd_svc_mpris::start();
    // no progress is drawn here
    handle.set_position_polling(false);
    let spawned = std::thread::Builder::new().name("ashd-lock-media".into()).spawn(move || {
        let mut last: Option<Media> = None;
        while let Ok(state) = rx.recv_blocking() {
            let media = media_of(&state);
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
    Some(Media { title: p.track.title.clone(), artist: p.track.artist_line(), playing: p.is_playing() })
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
}
