//! Media popup (board Media): the active MPRIS player's card.
//!
//! Owner: media. Contract: ARCHITECTURE.md "Panels" — `MediaPanel` is registered by
//! `ashd-shell` with `reg.register::<MediaPanel>()`.
//!
//! A 340 px card at the left, above the bar: the cover (88×88, a note when there is none), title,
//! artist and album, the light line with a node (drag to seek when the player can), elapsed and
//! remaining time, five round buttons (shuffle, previous, play / pause, next, repeat), the next
//! three tracks when the player has a `TrackList`, and the players by name when there are two or
//! more. Nothing playing: a sentence, and "Open Spotify" when Spotify is installed. Space toggles
//! play / pause, Left / Right skip, Escape closes.
//!
//! `Request::Media { op }` opens / closes the card; `Request::MediaControl` (media keys:
//! `ashd media play-pause|next|previous|stop`) is answered even while it is closed. The
//! service polls the playback position only while the card is open (see
//! [`ashd_svc_mpris::Handle::set_position_polling`]).

mod classic;
mod format;

use gpui::{
    AnyElement, Context, Div, ElementId, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    MouseMoveEvent, ObjectFit, ParentElement as _, Render, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, Window, div, img, prelude::*, px,
};
use ashd_ipc::{MediaControl, PanelOp, Request, Response};
use ashd_shell_core::{ModalStyle, Panel, PanelContext, PanelId, Placement, Spot, apps};
use ashd_svc_mpris::{MprisState, PlaybackStatus, Player, Repeat};
use ashd_tokens::metrics::{popup, radius};
use ashd_ui::{Icon, hover_wash, hovered, icon, kit, mix, theme};

/// Tracks under "Next".
const NEXT_ROWS: usize = 3;
/// The player offered when nothing plays: desktop id and name.
const MUSIC_APP: (&str, &str) = ("spotify", "Spotify");

/// The node of the seek line while it is held, and until the player answers.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Seek {
    /// Share of the track.
    at: f32,
    /// Released: the player was asked to go there.
    sent: bool,
}

/// Panel state (fm rule: everything this region needs lives here).
pub struct MediaPanelState {
    focus: FocusHandle,
    seek: Option<Seek>,
    classic: classic::ClassicState,
}

pub struct MediaPanel {
    pub ctx: PanelContext,
    pub state: MediaPanelState,
}

impl Panel for MediaPanel {
    const ID: PanelId = PanelId("media");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle::PLAIN);
    const ANCHORS: &'static [&'static str] = &[ashd_shell_core::anchors::names::MEDIA, ashd_shell_core::anchors::names::CLOCK];

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.services.mpris.state, |this, _, cx| {
            // The player answered: its own position counts again.
            if this.state.seek.is_some_and(|s| s.sent) {
                this.state.seek = None;
            }
            cx.notify();
        })
        .detach();
        cx.observe(&ctx.services.apps.state, |_, _, cx| cx.notify()).detach();
        // Nobody looks at the position while the card is closed: no polling until it opens.
        ctx.services.mpris.handle.set_position_polling(false);
        let state = MediaPanelState { focus: cx.focus_handle(), seek: None, classic: Default::default() };
        Self { ctx, state }
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        match request {
            Request::Media { op } => {
                let open = self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID);
                match (op, open) {
                    (PanelOp::Open, _) | (PanelOp::Toggle, false) => self.ctx.shell.open_modal(Self::ID, None, cx),
                    (PanelOp::Close, _) | (PanelOp::Toggle, true) => self.ctx.shell.close_modal(cx),
                }
                Some(Response::Ok)
            }
            Request::MediaControl(key) => {
                let state = self.ctx.services.mpris.state.read(cx);
                if state.active_player().is_none() {
                    return Some(Response::error("no active media player"));
                }
                let handle = &self.ctx.services.mpris.handle;
                match key {
                    MediaControl::PlayPause => handle.play_pause(),
                    MediaControl::Next => handle.next(),
                    MediaControl::Previous => handle.previous(),
                    MediaControl::Stop => handle.stop(),
                }
                Some(Response::Ok)
            }
            _ => None,
        }
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.seek = None;
        self.state.focus.focus(window, cx);
        self.ctx.services.mpris.handle.set_position_polling(true);
    }

    fn on_close(&mut self, _cx: &mut Context<Self>) {
        self.state.seek = None;
        self.ctx.services.mpris.handle.set_position_polling(false);
    }
}

// ── small view helpers ────────────────────────────────────────────────────────

/// A section of the card with a hairline above it.
fn section(cx: &gpui::App) -> Div {
    div().border_t_1().border_color(theme(cx).line)
}

/// A round control (`.ctl`): 40 px, `fg_muted`, strong under the pointer or when `on`; a mode that
/// is on has a dot under it as well. Without `enabled` it is dimmed and does nothing.
fn control(id: &'static str, ic: Icon, size: f32, on: bool, enabled: bool, cx: &gpui::App) -> Stateful<Div> {
    let t = theme(cx);
    let (rest, over) = (if on { t.strong } else { t.fg_muted }, t.strong);
    div()
        .id(id)
        .relative()
        .size(px(40.))
        .flex_none()
        .rounded(px(radius::round(40.)))
        .map(|d| if enabled { d.cursor_pointer() } else { d.opacity(0.4) })
        .child(hovered("glyph", move |p| {
            let p = if enabled { p } else { 0. };
            div().size_full().flex().items_center().justify_center().child(icon(ic, size).text_color(mix(rest, over, p)))
        }))
        .when(on, |d| {
            d.child(div().absolute().left(px(18.5)).bottom(px(3.)).size(px(3.)).rounded_full().bg(t.strong))
        })
}

/// The cover, or a note where there is none.
fn art(player: &Player, cx: &gpui::App) -> Div {
    let t = theme(cx);
    let muted = t.fg_muted;
    let note = move || {
        div().size_full().flex().items_center().justify_center().child(icon(Icon::Music, 26.).text_color(muted)).into_any_element()
    };
    let inner: AnyElement = match player.track.art_path.clone() {
        Some(path) => {
            img(path).size_full().rounded(px(radius::row() - 1.)).object_fit(ObjectFit::Cover).with_fallback(note).into_any_element()
        }
        None => note(),
    };
    div()
        .size(px(88.))
        .flex_none()
        .bg(t.bg)
        .border_1()
        .border_color(t.line_2)
        .rounded(px(radius::row()))
        .overflow_hidden()
        .child(inner)
}

impl MediaPanel {
    /// The seek line was let go: ask the player.
    fn end_seek(&mut self, at: f32, cx: &mut Context<Self>) {
        self.state.seek = None;
        if let Some(len) = self.ctx.services.mpris.state.read(cx).active_player().and_then(|p| p.track.length) {
            self.ctx.services.mpris.handle.seek_to(len.mul_f32(at));
            self.state.seek = Some(Seek { at, sent: true });
        }
        cx.notify();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let handle = &self.ctx.services.mpris.handle;
        let active = self.ctx.services.mpris.state.read(cx).active_player().cloned();
        let Some(p) = active else { return };
        match ev.keystroke.key.as_str() {
            "space" => handle.play_pause(),
            "left" if p.can_go_previous => handle.previous(),
            "right" if p.can_go_next => handle.next(),
            _ => {}
        }
    }

    fn header(&self, p: &Player, cx: &gpui::App) -> Div {
        let t = theme(cx);
        let (artist, album) = format::lines(&p.track);
        div()
            .flex()
            .items_center()
            .gap(px(16.))
            .pt(px(20.))
            .px(px(20.))
            .pb(px(14.))
            .child(art(p, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(kit::clip(kit::heading(format::title(&p.track), cx)))
                    .children(artist.map(|a| kit::clip(kit::body(a, cx)).text_color(t.fg_muted)))
                    .children(album.map(|a| kit::clip(kit::meta(a, cx)).mt(px(6.)))),
            )
    }

    fn progress(&self, p: &Player, cx: &mut Context<Self>) -> Div {
        let subtle = theme(cx).subtle;
        let length = p.track.length;
        let share = self.state.seek.map_or_else(|| p.progress(), |s| s.at);
        let elapsed = match (self.state.seek, length) {
            (Some(s), Some(len)) => len.mul_f32(s.at),
            _ => p.position.min(length.unwrap_or(p.position)),
        };
        div()
            .px(px(20.))
            .child(
                div().flex().child(
                    // The arrows skip tracks here: the line takes no keys.
                    kit::slider("media-seek", share)
                        .focusable(false)
                        .disabled(!p.can_seek || length.is_none())
                        .on_change(cx.listener(|this, at: &f32, _, cx| {
                            this.state.seek = Some(Seek { at: *at, sent: false });
                            cx.notify();
                        }))
                        .on_release(cx.listener(|this, at: &f32, _, cx| this.end_seek(*at, cx))),
                ),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    // Media.dc.html says -4, under an inline input whose line box is 6 px higher.
                    .mt(px(2.))
                    .child(kit::num(format::clock(elapsed), cx).text_color(subtle))
                    .child(kit::num(format::remaining(elapsed, length), cx).text_color(subtle)),
            )
    }

    fn controls(&self, p: &Player, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let playing = p.status == PlaybackStatus::Playing;
        let can_toggle = p.can_control && if playing { p.can_pause } else { p.can_play };
        let (shuffle_on, can_shuffle) = (p.shuffle == Some(true), p.can_control && p.shuffle.is_some());
        let (repeat, can_repeat) = (p.repeat.unwrap_or_default(), p.can_control && p.repeat.is_some());

        let shuffle = control("media-shuffle", Icon::Shuffle, 18., shuffle_on, can_shuffle, cx)
            .when(can_shuffle, |d| d.on_click(cx.listener(move |this, _, _, _| this.ctx.services.mpris.handle.set_shuffle(!shuffle_on))));
        let previous = control("media-prev", Icon::SkipBack, 20., false, p.can_go_previous, cx)
            .when(p.can_go_previous, |d| d.on_click(cx.listener(|this, _, _, _| this.ctx.services.mpris.handle.previous())));
        let main = div()
            .id("media-toggle")
            .relative()
            .size(px(48.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::round(48.)))
            .bg(t.light())
            .child(icon(if playing { Icon::Pause } else { Icon::Play }, 20.).text_color(t.on_accent))
            .map(|d| {
                if can_toggle {
                    d.cursor_pointer().on_click(cx.listener(|this, _, _, _| this.ctx.services.mpris.handle.play_pause()))
                } else {
                    d.opacity(0.4)
                }
            });
        let next = control("media-next", Icon::SkipForward, 20., false, p.can_go_next, cx)
            .when(p.can_go_next, |d| d.on_click(cx.listener(|this, _, _, _| this.ctx.services.mpris.handle.next())));
        let again = control("media-repeat", Icon::Repeat, 18., repeat != Repeat::Off, can_repeat, cx)
            .when(repeat == Repeat::One, |d| {
                d.child(kit::num("1", cx).absolute().top(px(3.)).right(px(5.)).text_size(px(10.)).line_height(px(12.)).text_color(t.strong))
            })
            .when(can_repeat, |d| d.on_click(cx.listener(move |this, _, _, _| this.ctx.services.mpris.handle.set_repeat(repeat.next()))));
        div()
            .flex()
            .items_center()
            .justify_between()
            .pt(px(8.))
            .px(px(14.))
            .pb(px(16.))
            .child(shuffle)
            .child(previous)
            .child(main)
            .child(next)
            .child(again)
    }

    /// The tracks after the current one; a click plays one.
    fn next_up(&self, p: &Player, cx: &mut Context<Self>) -> Option<Div> {
        let rows = format::upcoming(p.queue.len(), p.queue_index(), NEXT_ROWS);
        if !p.has_track_list || rows.is_empty() {
            return None;
        }
        let t = theme(cx).clone();
        let rows = rows.map(|i| {
            let track = &p.queue[i];
            div()
                .id(ElementId::from(("media-queue", i as u32)))
                .relative()
                .h(px(36.))
                .flex()
                .items_center()
                .gap(px(12.))
                // The plate under the pointer is 8 px wider than the text on both sides.
                .child(div().absolute().top_0().bottom_0().left(px(-8.)).right(px(-8.)).child(hover_wash(t.surface_2, None, px(radius::row()))))
                .child(kit::clip(kit::body(format::title(track), cx)).flex_1())
                .when(!track.artists.is_empty(), |d| d.child(kit::clip(kit::meta(track.artist_line(), cx)).max_w(px(120.))))
                .children(track.length.map(|l| kit::num(format::clock(l), cx).text_color(t.subtle)))
                .when_some(track.id.clone(), |d, id| {
                    d.cursor_pointer().on_click(cx.listener(move |this, _, _, _| this.ctx.services.mpris.handle.go_to(id.clone())))
                })
        });
        Some(section(cx).pt(px(12.)).px(px(20.)).pb(px(8.)).child(kit::label("Next", cx).mb(px(4.))).children(rows))
    }

    /// The players by name, when there is a choice. A click keeps one in front (a dot says so),
    /// a second click lets it go.
    fn players(&self, state: &MprisState, cx: &mut Context<Self>) -> Option<Div> {
        if state.players.len() < 2 {
            return None;
        }
        let t = theme(cx).clone();
        let names = state.players.iter().zip(format::player_names(&state.players)).enumerate().map(|(i, (p, name))| {
            let active = state.active.as_deref() == Some(p.bus_name.as_str());
            let pinned = active && state.pinned.is_some();
            let (rest, over) = (if active { t.strong } else { t.fg_muted }, t.strong);
            let name = SharedString::from(name);
            let bus = p.bus_name.clone();
            div()
                .id(ElementId::from(("media-player", i as u32)))
                .min_w_0()
                .cursor_pointer()
                .child(hovered("name", move |p| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(mix(rest, over, p))
                        .when(pinned, |d| d.child(div().size(px(5.)).flex_none().rounded_full().bg(over)))
                        .child(kit::clip(div()).max_w(px(140.)).child(name))
                }))
                .on_click(cx.listener(move |this, _, _, _| {
                    let handle = &this.ctx.services.mpris.handle;
                    if pinned { handle.unpin() } else { handle.set_active(bus.clone()) }
                }))
        });
        Some(section(cx).flex().flex_wrap().items_center().gap_x(px(18.)).gap_y(px(8.)).min_h(px(48.)).py(px(14.)).px(px(20.)).children(names))
    }

    /// Nothing plays: say so, and offer the music player if it is installed.
    fn nothing(&self, cx: &mut Context<Self>) -> Div {
        let t = theme(cx);
        let installed = apps::pin_app(&self.ctx.services.apps.state.read(cx).apps, MUSIC_APP.0).map(|a| a.id.clone());
        div()
            .flex()
            .flex_col()
            .items_start()
            .pt(px(28.))
            .px(px(20.))
            .pb(px(30.))
            .child(kit::title("Nothing playing", cx))
            .child(kit::body("Start something and it shows up here.", cx).mt(px(8.)).text_color(t.fg_muted))
            .children(installed.map(|id| {
                kit::button("media-open", format!("Open {}", MUSIC_APP.1)).mt(px(20.)).on_click(cx.listener(move |this, _, _, cx| {
                    this.ctx.shell.launch(&id, cx);
                    this.ctx.shell.close_modal(cx);
                }))
            }))
    }
}

impl Render for MediaPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl MediaPanel {
    pub(crate) fn render_lumen(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let state = self.ctx.services.mpris.state.read(cx).clone();
        let place = self.ctx.shell.popup_place(Spot::Left, popup::MEDIA_W, cx);
        let card = kit::focus_scope(kit::popup(cx))
            .track_focus(&self.state.focus)
            .key_context("Media")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| this.on_key(ev, cx)));
        let card = match state.active_player().filter(|p| !p.track.is_blank()) {
            Some(p) => card
                .child(self.header(p, cx))
                .child(self.progress(p, cx))
                .child(self.controls(p, cx))
                .children(self.next_up(p, cx)),
            None => card.child(self.nothing(cx)),
        };
        div()
            .size_full()
            .relative()
            // A button let go over another screen: the slider forgets the drag, and so does this.
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if ev.pressed_button != Some(MouseButton::Left) && this.state.seek.is_some_and(|s| !s.sent) {
                    this.state.seek = None;
                    cx.notify();
                }
            }))
            .child(place.put(card.children(self.players(&state, cx))))
    }
}
