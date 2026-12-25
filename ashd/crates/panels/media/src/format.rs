//! Pure text/geometry helpers of the media card (unit-tested; no GPUI).

use std::time::Duration;

use ashd_svc_mpris::{Player, Track};

/// `m:ss`, or `h:mm:ss` from an hour on.
pub fn clock(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Track title, else the file name of its URL, else a placeholder.
pub fn title(track: &Track) -> String {
    if !track.title.is_empty() {
        return track.title.clone();
    }
    track.url.as_deref().and_then(file_name).unwrap_or_else(|| "Unknown track".to_string())
}

/// Last path segment of a URL, percent-decoded (`file:///m/a%20b.flac` → `a b.flac`).
fn file_name(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let last = path.trim_end_matches('/').rsplit('/').next().filter(|s| !s.is_empty())?;
    let bytes = last.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if let Some(byte) = last.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) => {
                out.push(byte);
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok().filter(|s| !s.is_empty())
}

/// The two lines under the title: who and from what; `None` for what the player does not say.
pub fn lines(track: &Track) -> (Option<String>, Option<String>) {
    let some = |s: String| Some(s).filter(|s| !s.is_empty());
    (some(track.artist_line()), some(track.album.clone()))
}

/// The right end of the time row: what is left, `-2:31`; `--:--` when the length is unknown.
pub fn remaining(elapsed: Duration, length: Option<Duration>) -> String {
    // In whole seconds, so that both ends change together and add up to the length.
    length.map_or_else(|| "--:--".to_string(), |len| format!("-{}", clock(Duration::from_secs(len.as_secs().saturating_sub(elapsed.as_secs())))))
}

/// The names in the row of players: what each calls itself ("Spotify"), else the end of its bus
/// name with a capital. Duplicates get ` 2`, ` 3`…
pub fn player_names(players: &[Player]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    players
        .iter()
        .map(|p| {
            let base = if p.identity.is_empty() {
                capital(p.short_name().split(".instance").next().unwrap_or_default())
            } else {
                capital(&p.identity)
            };
            let base = if base.is_empty() { "Player".to_string() } else { base };
            let n = seen.iter().filter(|s| **s == base).count() + 1;
            seen.push(base.clone());
            if n == 1 { base } else { format!("{base} {n}") }
        })
        .collect()
}

fn capital(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The rows under "Next": up to `max` tracks after the current one; none at the end of the list
/// or when the player does not say where it is.
pub fn upcoming(queue_len: usize, current: Option<usize>, max: usize) -> std::ops::Range<usize> {
    let start = current.map_or(queue_len, |c| c + 1).min(queue_len);
    start..(start + max).min(queue_len)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(bus: &str) -> Player {
        Player { bus_name: format!("org.mpris.MediaPlayer2.{bus}"), ..Default::default() }
    }

    #[test]
    fn clock_formats() {
        assert_eq!(clock(Duration::from_secs(0)), "0:00");
        assert_eq!(clock(Duration::from_secs(134)), "2:14");
        assert_eq!(clock(Duration::from_secs(400)), "6:40");
        assert_eq!(clock(Duration::from_secs(3599)), "59:59");
        assert_eq!(clock(Duration::from_secs(3600)), "1:00:00");
        assert_eq!(clock(Duration::from_secs(2710)), "45:10");
        assert_eq!(clock(Duration::from_millis(1999)), "0:01");
    }

    #[test]
    fn titles_fall_back_to_the_file_name() {
        let mut t = Track { title: "Song".into(), ..Default::default() };
        assert_eq!(title(&t), "Song");
        t.title.clear();
        t.url = Some("file:///music/a%20b.flac?x=1".into());
        assert_eq!(title(&t), "a b.flac");
        t.url = None;
        assert_eq!(title(&t), "Unknown track");
    }

    #[test]
    fn lines_are_there_when_the_player_says_them() {
        let mut t = Track::default();
        assert_eq!(lines(&t), (None, None));
        t.artists = vec!["A".into(), "B".into()];
        t.album = "Album".into();
        assert_eq!(lines(&t), (Some("A, B".into()), Some("Album".into())));
    }

    #[test]
    fn the_right_end_counts_down() {
        // Media.dc.html: 1:41 of 4:12 leaves 2:31
        let len = Some(Duration::from_secs(252));
        assert_eq!(remaining(Duration::from_secs(101), len), "-2:31");
        assert_eq!(remaining(Duration::from_millis(101_900), len), "-2:31");
        assert_eq!(remaining(Duration::from_secs(400), len), "-0:00");
        assert_eq!(remaining(Duration::from_secs(9), None), "--:--");
    }

    #[test]
    fn players_go_by_their_own_names() {
        let named = |identity: &str, bus: &str| Player { identity: identity.into(), ..player(bus) };
        let ps = [
            named("Spotify", "spotify"),
            named("Zen", "firefox.instance_1_2"),
            named("", "mpd"),
            named("Zen", "firefox.instance_9_9"),
            named("", "vlc.instance88"),
        ];
        assert_eq!(player_names(&ps), ["Spotify", "Zen", "Mpd", "Zen 2", "Vlc"]);
    }

    #[test]
    fn next_is_what_comes_after_the_current_track() {
        // Media.dc.html: three rows, without the current one
        assert_eq!(upcoming(6, Some(2), 3), 3..6);
        assert_eq!(upcoming(20, Some(4), 3), 5..8);
        assert_eq!(upcoming(6, Some(4), 3), 5..6);
        assert!(upcoming(6, Some(5), 3).is_empty(), "nothing follows the last one");
        assert!(upcoming(6, None, 3).is_empty() && upcoming(0, None, 3).is_empty());
    }
}
