//! Now-playing control (status area, between the layout chip and the bell): shown only while
//! the MPRIS service has an active player — music glyph + truncated title, accent while
//! playing. Click toggles the media popup (anchored here; the bar publishes the `media`
//! named anchor), middle click play/pause, wheel next / previous. It takes what the rest of
//! the row leaves ([`fit`]): the title shrinks, then disappears, down to the glyph. It fades
//! in and out with the player.

use std::time::Instant;

use gpui::{
    AnyElement, ClickEvent, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _,
    ScrollEvent, Stateful, StatefulInteractiveElement as _, Styled as _, div, prelude::*, px,
};
use ashd_ipc::{PanelOp, Request};
use ashd_ui::{
    Icon, Theme,
    anim::{EASE_OUT_EXPO, EASE_OUT_QUAD, motion::timing},
    icon,
    presence::{PresenceList, Timing},
};

use super::{caps, geom, hover_layer, open_layer};
use crate::{BarPanel, ids, is_open, nowplaying::now_playing_label};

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
pub(super) struct NowPlayingBar {
    presence: PresenceList<u8, (String, bool, MediaFit)>,
    /// The control is entering or leaving: the bar asks for frames.
    pub(super) animating: bool,
}

impl NowPlayingBar {
    pub(super) fn new() -> Self {
        // (a list's first `sync` only fills it: take that now, so the first player that ever
        // appears fades in)
        let mut presence = PresenceList::new(Timing::new(timing::ITEM_IN, EASE_OUT_EXPO), Timing::new(timing::ITEM_OUT, EASE_OUT_QUAD));
        presence.sync(Instant::now(), []);
        Self { presence, animating: false }
    }
}

impl BarPanel {
    pub(super) fn classic_has_now_playing(&self, cx: &gpui::App) -> bool {
        self.ctx.services.mpris.state.read(cx).active_player().is_some()
    }

    /// Is there anything for the control's place to show (a player, or its fade-out)?
    pub(super) fn classic_media_present(&self, cx: &gpui::App) -> bool {
        self.classic_has_now_playing(cx) || !self.classic.np.presence.is_empty()
    }

    /// Width the control takes when the row leaves it `room` px (0 without a player).
    pub(super) fn classic_media_width(&self, room: f32, cx: &gpui::App) -> f32 {
        match now_playing_label(self.ctx.services.mpris.state.read(cx)) {
            Some((title, _)) if title.is_empty() => width(MediaFit::Glyph),
            Some(_) => width(fit(room)),
            None => 0.0,
        }
    }

    /// The control (and, while it leaves, its last look) for `room` px, or `None` while there
    /// is nothing to show.
    pub(super) fn classic_media_section(&mut self, t: &Theme, room: f32, cx: &mut Context<Self>) -> Option<Div> {
        let now = Instant::now();
        let fit = fit(room);
        let label = now_playing_label(self.ctx.services.mpris.state.read(cx));
        self.classic.np.presence.sync(now, label.map(|(title, playing)| (0u8, (title, playing, fit))));
        self.classic.np.animating = self.classic.np.presence.is_animating(now);
        if !self.classic_has_now_playing(cx) {
            self.bounds.forget("media", cx);
        }
        let entries: Vec<_> = self.classic.np.presence.entries(now).to_vec();
        if entries.is_empty() {
            return None;
        }
        let els: Vec<AnyElement> = entries
            .into_iter()
            .filter_map(|e| {
                let v = e.presence.value(now);
                let el = if e.is_present() {
                    self.classic_now_playing(fit, t, cx).map(|el| el.into_any_element())
                } else {
                    let (title, playing, fit) = e.value;
                    Some(BarPanel::classic_now_playing_ghost(title, playing, fit, t).into_any_element())
                };
                el.map(|el| div().flex_none().opacity(v).child(el).into_any_element())
            })
            .collect();
        Some(div().flex().flex_none().items_center().h(px(geom::NOW_PLAYING_BOX)).children(els))
    }

    /// The control for `fit`.
    fn classic_now_playing(&mut self, fit: MediaFit, t: &Theme, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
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
            .when_some(if let MediaFit::Title(w) = fit { Some(w) } else { None }.filter(|_| !title.is_empty()), |d, w| {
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
    fn classic_now_playing_ghost(title: String, playing: bool, fit: MediaFit, t: &Theme) -> Div {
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
            .when_some(if let MediaFit::Title(w) = fit { Some(w) } else { None }.filter(|_| !title.is_empty()), |d, w| {
                d.child(caps(title, geom::VALUE_SIZE, color, t).max_w(px(w)).overflow_hidden().whitespace_nowrap().text_ellipsis())
            })
    }
}

#[cfg(test)]
mod tests {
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
}
