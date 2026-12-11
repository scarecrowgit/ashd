//! Now-playing control (status area, between the layout chip and the bell): shown only while
//! the MPRIS service has an active player — music glyph + truncated title, accent while
//! playing. Click toggles the media popup (anchored here; the bar publishes the `media`
//! named anchor), middle click play/pause, wheel next / previous. It takes what the rest of
//! the row leaves ([`fit`]): the title shrinks, then disappears, down to the glyph. It fades
//! in and out with the player.

use std::time::Instant;

use gpui::{
    AnyElement, ClickEvent, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, ScrollDelta,
    ScrollEvent, Stateful, StatefulInteractiveElement as _, Styled as _, div, prelude::*, px,
};
use ashd_ipc::{PanelOp, Request};
use ashd_svc_mpris::MprisState;
use ashd_ui::{
    Icon, Theme,
    anim::{EASE_OUT_EXPO, EASE_OUT_QUAD, motion::timing},
    icon,
    presence::{PresenceList, Timing},
};

use crate::{BarPanel, caps, geom, hover_layer, ids, is_open, open_layer};

/// How the control fits the room the row leaves it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaFit {
    /// Only the music glyph (no room for a title).
    Glyph,
    /// Glyph + title, the title at most this wide (ellipsised).
    Title(f32),
}

/// The control for `room` px (the glyph always shows while a player is active; the title takes
/// what is left, and only from [`geom::NOW_PLAYING_TITLE_MIN`] up to [`geom::NOW_PLAYING_TITLE_MAX`]).
pub fn fit(room: f32) -> MediaFit {
    let leftover = room - geom::NOW_PLAYING_BOX - geom::NOW_PLAYING_TITLE_GAP;
    if leftover >= geom::NOW_PLAYING_TITLE_MIN {
        MediaFit::Title(leftover.min(geom::NOW_PLAYING_TITLE_MAX))
    } else {
        MediaFit::Glyph
    }
}

/// Width of the control drawn as `fit`.
pub fn width(fit: MediaFit) -> f32 {
    match fit {
        MediaFit::Glyph => geom::NOW_PLAYING_BOX,
        MediaFit::Title(w) => geom::NOW_PLAYING_BOX + geom::NOW_PLAYING_TITLE_GAP + w,
    }
}

/// The control as drawn: it keeps its last look while it fades out after the player went.
pub struct NowPlayingBar {
    presence: PresenceList<u8, (String, bool, MediaFit)>,
    /// The control is entering or leaving: the bar asks for frames.
    pub(crate) animating: bool,
}

impl NowPlayingBar {
    pub fn new() -> Self {
        // (a list's first `sync` only fills it: take that now, so the first player that ever
        // appears fades in)
        let mut presence = PresenceList::new(Timing::new(timing::ITEM_IN, EASE_OUT_EXPO), Timing::new(timing::ITEM_OUT, EASE_OUT_QUAD));
        presence.sync(Instant::now(), []);
        Self { presence, animating: false }
    }
}

/// What the control shows: the track title, else the player's name.
pub fn now_playing_label(state: &MprisState) -> Option<(String, bool)> {
    let p = state.active_player()?;
    let title = if p.track.title.trim().is_empty() { p.display_name().to_string() } else { p.track.title.trim().to_string() };
    Some((title, p.is_playing()))
}

impl BarPanel {
    pub(crate) fn has_now_playing(&self, cx: &gpui::App) -> bool {
        self.ctx.services.mpris.state.read(cx).active_player().is_some()
    }

    /// Is there anything for the control's place to show (a player, or its fade-out)?
    pub(crate) fn media_present(&self, cx: &gpui::App) -> bool {
        self.has_now_playing(cx) || !self.np.presence.is_empty()
    }

    /// Width the control takes when the row leaves it `room` px (0 without a player).
    pub(crate) fn media_width(&self, room: f32, cx: &gpui::App) -> f32 {
        if self.has_now_playing(cx) { width(fit(room)) } else { 0.0 }
    }

    /// The control (and, while it leaves, its last look) for `room` px, or `None` while there
    /// is nothing to show.
    pub(crate) fn media_section(&mut self, t: &Theme, room: f32, cx: &mut Context<Self>) -> Option<Div> {
        let now = Instant::now();
        let fit = fit(room);
        let label = now_playing_label(self.ctx.services.mpris.state.read(cx));
        self.np.presence.sync(now, label.map(|(title, playing)| (0u8, (title, playing, fit))));
        self.np.animating = self.np.presence.is_animating(now);
        if !self.has_now_playing(cx) {
            self.bounds.forget("media", cx);
        }
        let entries: Vec<_> = self.np.presence.entries(now).to_vec();
        if entries.is_empty() {
            return None;
        }
        let els: Vec<AnyElement> = entries
            .into_iter()
            .filter_map(|e| {
                let v = e.presence.value(now);
                let el = if e.is_present() {
                    self.now_playing(fit, t, cx).map(|el| el.into_any_element())
                } else {
                    let (title, playing, fit) = e.value;
                    Some(BarPanel::now_playing_ghost(title, playing, fit, t).into_any_element())
                };
                el.map(|el| div().flex_none().opacity(v).child(el).into_any_element())
            })
            .collect();
        Some(div().flex().flex_none().items_center().h(px(geom::NOW_PLAYING_BOX)).children(els))
    }

    /// The control for `fit`.
    fn now_playing(&mut self, fit: MediaFit, t: &Theme, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let Some((title, playing)) = now_playing_label(self.ctx.services.mpris.state.read(cx)) else {
            self.bounds.forget("media", cx);
            return None;
        };
        let open = is_open(ids::MEDIA, &self.ctx, cx);
        let color = if playing { t.accent } else { t.fg_muted };
        let el = div()
            .id("bar-now-playing")
            .relative()
            .flex_none()
            .h(px(geom::NOW_PLAYING_BOX))
            .min_w(px(geom::NOW_PLAYING_BOX))
            .px(px((geom::NOW_PLAYING_BOX - geom::NOW_PLAYING_ICON) / 2.))
            .flex()
            .items_center()
            .gap(px(geom::NOW_PLAYING_TITLE_GAP))
            .rounded(t.radius_control)
            .cursor_pointer()
            .child(open_layer(open, t))
            .when(!open, |d| d.child(hover_layer(t)))
            .child(icon(Icon::Music, geom::NOW_PLAYING_ICON).text_color(color))
            .when_some(if let MediaFit::Title(w) = fit { Some(w) } else { None }, |d, w| {
                d.child(
                    caps(title, geom::VALUE_SIZE, color, t)
                        .max_w(px(w))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis(),
                )
            })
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
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, _| this.media_scroll(ev)));
        Some(el)
    }

    /// The control as it was, for the moment it fades out after the player went (no
    /// handlers: it is already gone).
    fn now_playing_ghost(title: String, playing: bool, fit: MediaFit, t: &Theme) -> Div {
        let color = if playing { t.accent } else { t.fg_muted };
        div()
            .relative()
            .flex_none()
            .h(px(geom::NOW_PLAYING_BOX))
            .min_w(px(geom::NOW_PLAYING_BOX))
            .px(px((geom::NOW_PLAYING_BOX - geom::NOW_PLAYING_ICON) / 2.))
            .flex()
            .items_center()
            .gap(px(geom::NOW_PLAYING_TITLE_GAP))
            .child(icon(Icon::Music, geom::NOW_PLAYING_ICON).text_color(color))
            .when_some(if let MediaFit::Title(w) = fit { Some(w) } else { None }, |d, w| {
                d.child(caps(title, geom::VALUE_SIZE, color, t).max_w(px(w)).overflow_hidden().whitespace_nowrap().text_ellipsis())
            })
    }

    /// Wheel: one notch (or `NOW_PLAYING_SCROLL_PIXELS` of touchpad travel) = one track; up =
    /// previous, down = next.
    fn media_scroll(&mut self, ev: &ScrollEvent) {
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
    use ashd_svc_mpris::{PlaybackStatus, Player};

    use super::*;

    #[test]
    fn the_title_shrinks_first_then_the_glyph_stays() {
        let title_room = geom::NOW_PLAYING_BOX + geom::NOW_PLAYING_TITLE_GAP;
        // plenty of room: the full title
        assert_eq!(fit(500.0), MediaFit::Title(geom::NOW_PLAYING_TITLE_MAX));
        // less: the title is cut
        let r = fit(title_room + geom::NOW_PLAYING_TITLE_MIN + 5.0);
        assert!(matches!(r, MediaFit::Title(w) if w > geom::NOW_PLAYING_TITLE_MIN && w < geom::NOW_PLAYING_TITLE_MAX));
        // the least a title gets, and below it the glyph alone (never nothing)
        assert_eq!(fit(title_room + geom::NOW_PLAYING_TITLE_MIN), MediaFit::Title(geom::NOW_PLAYING_TITLE_MIN));
        assert_eq!(fit(title_room + geom::NOW_PLAYING_TITLE_MIN - 0.5), MediaFit::Glyph);
        assert_eq!(fit(0.0), MediaFit::Glyph);
        assert_eq!(width(MediaFit::Glyph), geom::NOW_PLAYING_BOX);
        assert_eq!(width(fit(500.0)), title_room + geom::NOW_PLAYING_TITLE_MAX);
    }

    #[test]
    fn label_is_the_title_else_the_player() {
        let mut p = Player { bus_name: "org.mpris.MediaPlayer2.mpd".into(), ..Default::default() };
        let mut s = MprisState { available: true, players: vec![p.clone()], active: None, pinned: None };
        assert_eq!(now_playing_label(&s), None, "no active player, no control");
        s.active = Some(p.bus_name.clone());
        assert_eq!(now_playing_label(&s), Some(("mpd".into(), false)));
        p.track.title = "Song".into();
        p.status = PlaybackStatus::Playing;
        s.players = vec![p];
        assert_eq!(now_playing_label(&s), Some(("Song".into(), true)));
    }
}
