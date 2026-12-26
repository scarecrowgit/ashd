//! Now playing (kit/mock Bar.png, between the layout and the bell): a note and the track's title,
//! only while the MPRIS service has a player; the note alone while that one is stopped. Click toggles the media popup, middle click
//! play / pause, wheel next / previous. The title is cut at 92 px, and left out where the status block is
//! short of room (`geom::fit`). While paused it is a shade darker. It fades in and out with the
//! player.

use std::time::Instant;

use gpui::{
    AnyElement, ClickEvent, Context, Div, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, ScrollDelta, ScrollEvent,
    Stateful, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use ashd_ipc::{PanelOp, Request};
use ashd_svc_mpris::{MprisState, PlaybackStatus};
use ashd_tokens::metrics::text;
use ashd_ui::{
    Icon, Theme, icon, kit, open_line,
    presence::PresenceList,
};

use crate::{BarPanel, FADE, control, geom, ids, is_open, lights, line_up};

/// The control as drawn: it keeps its last look while it fades out after the player went.
pub struct NowPlayingBar {
    presence: PresenceList<u8, (String, bool)>,
}

impl NowPlayingBar {
    pub fn new() -> Self {
        // (a list's first `sync` only fills it: take that now, so the first player that ever
        // appears fades in)
        let mut presence = PresenceList::new(FADE, FADE);
        presence.sync(Instant::now(), []);
        Self { presence }
    }
}

/// What the control shows: the track's title, else the player's name; no text for a stopped player
/// (the note alone, BarStates.png "Laptop": nothing is on, but there is a player to go back to).
/// And whether it plays. `None` without a player: no control.
pub fn now_playing_label(state: &MprisState) -> Option<(String, bool)> {
    let p = state.active_player()?;
    let title = match p.track.title.trim() {
        _ if p.status == PlaybackStatus::Stopped => "",
        "" => p.display_name(),
        t => t,
    };
    Some((title.to_string(), p.is_playing()))
}

/// The note, and the title at most `title` wide.
fn content(name: String, title: Option<f32>, color: Hsla, t: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(geom::ICON_GAP))
        .child(icon(Icon::Music, geom::ICON).text_color(color))
        .children(title.filter(|_| !name.is_empty()).map(|max| {
            kit::clip(div())
                .max_w(px(max))
                // (18 px, not 16: half a pixel the other way, see `line_up`)
                .mt(px(-1.))
                .font_family(t.font_sans.clone())
                .text_size(px(text::SMALL.0))
                .line_height(px(text::SMALL.1))
                .text_color(color)
                .child(name)
        }))
}

fn rest_color(playing: bool, t: &Theme) -> Hsla {
    if playing { t.fg_muted } else { t.subtle }
}

impl BarPanel {
    /// The title there has to be room for: the player's, or that of the one fading out.
    pub(crate) fn media_title(&mut self) -> Option<String> {
        let now = Instant::now();
        self.np.presence.sync(now, self.look.media.clone().map(|l| (0u8, l)));
        self.np.presence.entries(now).first().map(|e| e.value.0.clone())
    }

    /// The control with the title at most `title` wide (and, while it leaves, its last look), or
    /// `None` while there is nothing to show. After [`Self::media_title`].
    pub(crate) fn media_section(&mut self, t: &Theme, title: Option<f32>, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let now = Instant::now();
        if self.np.presence.is_animating(now) {
            window.request_animation_frame();
        }
        let entry = self.np.presence.entries(now).first().map(|e| (e.presence.value(now), e.is_present(), e.value.clone()));
        let Some((shown, present, (name, playing))) = entry else {
            self.bounds.forget("media", cx);
            return None;
        };
        let el = if present {
            self.now_playing(name, playing, title, t, cx).into_any_element()
        } else {
            // it is already gone: no handlers
            self.bounds.forget("media", cx);
            line_up(div()).h(px(geom::BUTTON_H)).child(content(name, title, rest_color(playing, t), t)).into_any_element()
        };
        Some(div().flex_none().opacity(shown).child(el).into_any_element())
    }

    fn now_playing(&mut self, name: String, playing: bool, title: Option<f32>, t: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = is_open(ids::MEDIA, &self.ctx, cx);
        let tt = t.clone();
        control("bar-now-playing")
            .child(lights(open, rest_color(playing, t), t, move |c| content(name, title, c, &tt)))
            .child(open_line(open, cx))
            .child(self.bounds.track("media"))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                let anchor = this.bounds.anchor("media", &this.ctx, cx);
                this.ctx.shell.request(Request::Media { op: PanelOp::Toggle }, anchor, cx);
            }))
            .on_aux_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                if ev.is_middle_click() {
                    this.ctx.services.mpris.handle.play_pause();
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, _| this.media_scroll(ev)))
    }

    /// Wheel: one notch (or `NOW_PLAYING_SCROLL_PIXELS` of touchpad travel) = one track; up =
    /// previous, down = next.
    pub(crate) fn media_scroll(&mut self, ev: &ScrollEvent) {
        let notches = match ev.delta {
            ScrollDelta::Lines(l) => l.y,
            ScrollDelta::Pixels(p) => f32::from(p.y) / geom::NOW_PLAYING_SCROLL_PIXELS,
        };
        self.state.media_scroll += notches;
        let whole = self.state.media_scroll.trunc();
        if whole == 0.0 {
            return;
        }
        self.state.media_scroll -= whole;
        let mpris = &self.ctx.services.mpris.handle;
        if whole > 0.0 { mpris.previous() } else { mpris.next() }
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_mpris::Player;

    use super::*;

    #[test]
    fn label_is_the_title_else_the_player() {
        let mut p = Player { bus_name: "org.mpris.MediaPlayer2.mpd".into(), ..Default::default() };
        let mut s = MprisState { available: true, players: vec![p.clone()], active: None, pinned: None };
        assert_eq!(now_playing_label(&s), None, "no active player, no control");
        s.active = Some(p.bus_name.clone());
        p.track.title = "Song".into();
        s.players = vec![p.clone()];
        assert_eq!(p.status, PlaybackStatus::Stopped);
        assert_eq!(now_playing_label(&s), Some(("".into(), false)), "stopped: the note alone");
        p.status = PlaybackStatus::Paused;
        p.track.title = " ".into();
        s.players = vec![p.clone()];
        assert_eq!(now_playing_label(&s), Some(("mpd".into(), false)));
        p.track.title = "Song".into();
        p.status = PlaybackStatus::Playing;
        s.players = vec![p];
        assert_eq!(now_playing_label(&s), Some(("Song".into(), true)));
    }
}
