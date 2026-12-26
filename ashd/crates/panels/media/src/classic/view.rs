//! The media card before Lumen (det-11): 72 px cover, title and a CAPS line, a 3 px bar, three
//! square buttons, the queue from the current track on, a chip per player. It stands over the bar's
//! now-playing item (or the clock).

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, Bounds, Context, Div, ElementId, FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement as _, Pixels, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, Window, canvas, div, img, prelude::*, px, relative,
};
use ashd_shell_core::Panel as _;
use ashd_svc_mpris::{MprisState, PlaybackStatus, Player};
use ashd_tokens::metrics::{self, MEDIA_W as CARD_W};
use ashd_ui::{Icon, hover_wash, icon, label, theme};

use super::format;
use crate::{MediaPanel, Seek};

/// Queue rows shown ("up next", starting at the current track).
const QUEUE_ROWS: usize = 5;

/// What only this face remembers.
#[derive(Default)]
pub(crate) struct ClassicState {
    /// Where the progress bar was last laid out (window coordinates), for pointer maths.
    bar: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// Which kind of transport button.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ghost,
    Primary,
}

/// A 32×32 transport button; disabled ones are dimmed and inert (no `on_click` should be
/// added by the caller when `enabled` is false).
fn transport_button(id: &'static str, ic: Icon, kind: Kind, enabled: bool, cx: &gpui::App) -> Stateful<Div> {
    let t = theme(cx).clone();
    let (fg, hover_bg) = match kind {
        Kind::Primary => (t.on_accent, t.accent),
        Kind::Ghost => (t.fg, t.surface_2),
    };
    div()
        .id(id)
        .size(px(metrics::ICON_BUTTON))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(t.radius_control)
        .border_1()
        .border_color(if kind == Kind::Primary { t.accent } else { gpui::transparent_black() })
        .when(kind == Kind::Primary, |d| d.bg(t.accent))
        .when(!enabled, |d| d.opacity(0.4))
        .when(enabled, |d| {
            let wash = if kind == Kind::Primary { ashd_ui::mix(t.accent, gpui::black(), 0.12) } else { hover_bg };
            d.cursor_pointer().child(hover_wash(wash, None, t.radius_control))
        })
        .child(icon(ic, 14.).text_color(fg))
}

/// The art cell: the cover if there is a local file, else the music glyph. 72×72, 1px line.
fn art(player: Option<&Player>, cx: &gpui::App) -> Div {
    let t = theme(cx).clone();
    let muted = t.fg_muted;
    let placeholder = move || icon(Icon::Music, 26.).text_color(muted).into_any_element();
    let inner: AnyElement = match player.and_then(|p| p.track.art_path.clone()) {
        Some(path) => img(path)
            .size_full()
            .object_fit(ObjectFit::Cover)
            .with_fallback(move || div().size_full().flex().items_center().justify_center().child(placeholder()).into_any_element())
            .into_any_element(),
        None => div().size_full().flex().items_center().justify_center().child(placeholder()).into_any_element(),
    };
    div()
        .size(px(72.))
        .flex_none()
        .border_1()
        .border_color(t.line)
        .rounded(t.radius_control)
        .overflow_hidden()
        .text_color(t.fg_muted)
        .child(inner)
}

/// Mono time readout (11 px, muted).
fn time_text(text: String, cx: &gpui::App) -> Div {
    let t = theme(cx);
    div().font_family(t.font_mono.clone()).text_size(px(11.)).text_color(t.fg_muted).child(SharedString::from(text))
}

/// A truncating CAPS label that may shrink (`ashd_ui::label` is `flex_none`).
fn subtitle_label(text: String, cx: &gpui::App) -> Div {
    label(text, cx).flex_shrink(1.).min_w_0().max_w_full().truncate()
}

impl MediaPanel {
    fn classic_seek_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if let Some(b) = self.state.classic.bar.get() {
            let at = format::fraction_at(f32::from(x), f32::from(b.left()), f32::from(b.size.width));
            self.state.seek = Some(Seek { at, sent: false });
            cx.notify();
        }
    }

    /// Mouse down on the bar: start dragging if the active player can seek.
    fn classic_begin_seek(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let state = self.ctx.services.mpris.state.read(cx);
        if state.active_player().is_some_and(|p| p.can_seek && p.track.length.is_some()) {
            self.classic_seek_to(x, cx);
        }
    }

    fn classic_drag_to(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.state.seek.is_none_or(|s| s.sent) {
            return;
        }
        if ev.pressed_button == Some(MouseButton::Left) {
            self.classic_seek_to(ev.position.x, cx);
        } else {
            // let go over another screen
            self.state.seek = None;
            cx.notify();
        }
    }

    /// Mouse released: send the seek.
    fn classic_end_seek(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.state.seek.filter(|s| !s.sent) {
            self.end_seek(s.at, cx);
        }
    }

    fn classic_header(&self, player: Option<&Player>, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let (title, subtitle, muted) = match player {
            Some(p) if !p.track.is_blank() => (crate::format::title(&p.track), format::subtitle(p), false),
            Some(p) => ("Nothing playing".to_string(), p.display_name().to_string(), true),
            None => ("Nothing playing".to_string(), "no player running".to_string(), true),
        };
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .child(art(player, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .truncate()
                            .font_family(t.font_sans.clone())
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if muted { t.fg_muted } else { t.fg })
                            .child(SharedString::from(title)),
                    )
                    .child(subtitle_label(subtitle, cx)),
            )
    }

    fn classic_progress(&self, p: &Player, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let length = p.track.length;
        let can_seek = p.can_seek && length.is_some();
        let fraction = self.state.seek.map_or_else(|| p.progress(), |s| s.at);
        let elapsed = match (self.state.seek, length) {
            (Some(s), Some(len)) => len.mul_f32(s.at),
            _ => p.position.min(length.unwrap_or(p.position)),
        };
        let bar = self.state.classic.bar.clone();
        let track = div()
            .relative()
            .w_full()
            .h(px(metrics::PROGRESS_MID))
            .bg(t.line)
            .child(div().h_full().w(relative(fraction)).bg(t.accent))
            .child(canvas(move |bounds, _, _| bar.set(Some(bounds)), |_, _, _, _| {}).absolute().size_full());
        // The hit area is taller than the 3 px bar: easier to grab.
        let hit = div()
            .id("media-seek")
            .w_full()
            .h(px(11.))
            .flex()
            .items_center()
            .when(can_seek, |d| d.cursor_pointer())
            .child(track)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| this.classic_begin_seek(ev.position.x, cx)),
            );
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(hit)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(time_text(crate::format::clock(elapsed), cx))
                    .child(time_text(length.map_or_else(|| "--:--".to_string(), crate::format::clock), cx)),
            )
    }

    fn classic_controls(&self, p: &Player, cx: &mut Context<Self>) -> Div {
        let playing = p.status == PlaybackStatus::Playing;
        let can_toggle = p.can_control && if playing { p.can_pause } else { p.can_play };
        let mut prev = transport_button("media-prev", Icon::SkipBack, Kind::Ghost, p.can_go_previous, cx);
        if p.can_go_previous {
            prev = prev.on_click(cx.listener(|this, _, _, _| this.ctx.services.mpris.handle.previous()));
        }
        let mut toggle = transport_button(
            "media-toggle",
            if playing { Icon::Pause } else { Icon::Play },
            Kind::Primary,
            can_toggle,
            cx,
        );
        if can_toggle {
            toggle = toggle.on_click(cx.listener(|this, _, _, _| this.ctx.services.mpris.handle.play_pause()));
        }
        let mut next = transport_button("media-next", Icon::SkipForward, Kind::Ghost, p.can_go_next, cx);
        if p.can_go_next {
            next = next.on_click(cx.listener(|this, _, _, _| this.ctx.services.mpris.handle.next()));
        }
        div().flex().justify_center().gap(px(10.)).child(prev).child(toggle).child(next)
    }

    fn queue(&self, p: &Player, cx: &mut Context<Self>) -> Option<Div> {
        if !p.has_track_list || p.queue.is_empty() {
            return None;
        }
        let t = theme(cx).clone();
        let current = p.queue_index();
        let (start, count) = format::queue_window(p.queue.len(), current, QUEUE_ROWS);
        let rows = p.queue.iter().enumerate().skip(start).take(count).map(|(i, track)| {
            let is_current = Some(i) == current;
            let s2 = t.surface_2;
            let id = track.id.clone();
            let mut row = div()
                .id(ElementId::from(("media-queue", i as u32)))
                .h(px(28.))
                .flex()
                .items_center()
                .gap(px(10.))
                .font_family(t.font_sans.clone())
                .text_size(px(metrics::type_scale::UI.0))
                .text_color(if is_current { t.accent } else { t.fg })
                .child(hover_wash(s2, None, t.radius_control))
                .child(
                    div()
                        .font_family(t.font_mono.clone())
                        .text_size(px(10.5))
                        .text_color(t.fg_muted)
                        .child(SharedString::from(format::index_label(i))),
                )
                .child(div().flex_1().min_w_0().truncate().child(SharedString::from(crate::format::title(track))))
                .child(time_text(track.length.map_or_else(String::new, crate::format::clock), cx));
            if let Some(id) = id {
                row = row.cursor_pointer().on_click(cx.listener(move |this, _, _, _| this.ctx.services.mpris.handle.go_to(id.clone())));
            }
            row
        });
        Some(
            div()
                .flex()
                .flex_col()
                .pt(px(10.))
                .border_t_1()
                .border_color(t.line)
                .child(label(format!("queue · {}", chip_name(p)), cx))
                .children(rows),
        )
    }

    fn chips(&self, state: &MprisState, cx: &mut Context<Self>) -> Option<Div> {
        if state.players.len() < 2 {
            return None;
        }
        let t = theme(cx).clone();
        let labels = format::chip_labels(&state.players);
        let chips = state.players.iter().zip(labels).enumerate().map(|(i, (p, text))| {
            let active = state.active.as_deref() == Some(p.bus_name.as_str());
            let pinned = active && state.pinned.is_some();
            let (fg, border) = if active { (t.accent, t.accent) } else { (t.fg_muted, t.line) };
            let hover_fg = t.fg;
            let bus = p.bus_name.clone();
            div()
                .id(ElementId::from(("media-chip", i as u32)))
                .h(px(22.))
                .px(px(8.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(5.))
                .border_1()
                .border_color(border)
                .rounded(t.radius_control)
                .font_family(t.font_mono.clone())
                .text_size(px(10.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .cursor_pointer()
                .when(!active, |d| d.hover(move |s| s.text_color(hover_fg)))
                .when(pinned, |d| d.child(div().size(px(5.)).flex_none().rounded_full().bg(fg)))
                .child(SharedString::from(text))
                .on_click(cx.listener(move |this, _, _, _| {
                    let handle = &this.ctx.services.mpris.handle;
                    // Clicking the pinned, active chip lets go of the pin.
                    if active && pinned { handle.unpin() } else { handle.set_active(bus.clone()) }
                }))
        });
        Some(div().flex().flex_wrap().gap(px(6.)).children(chips))
    }
}

/// `mpd` for the "queue · mpd" label.
fn chip_name(p: &Player) -> String {
    format::chip_labels(std::slice::from_ref(p)).remove(0)
}

impl MediaPanel {
    pub(crate) fn render_classic(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let state = self.ctx.services.mpris.state.read(cx).clone();
        let player = state.active_player().cloned();

        // ── placement: bottom = bar_h + POPUP_GAP above the status bar, left from the anchor ──
        let anchor = self.ctx.shell.modal_anchor(Self::ID, cx);
        let output_w: f32 = self.ctx.shell.modal_display(cx).map(|d| d.size().width.into()).unwrap_or(1920.0);
        let bottom = f32::from(t.bar_h) + metrics::classic::POPUP_GAP;
        let left = anchor.map(|a| f32::from(a.origin.x)).unwrap_or(0.0);
        let left = left.min(output_w - CARD_W).max(0.0);

        let mut body = div().p(px(16.)).flex().flex_col().gap(px(14.)).child(self.classic_header(player.as_ref(), cx));
        if let Some(p) = &player {
            body = body.child(self.classic_progress(p, cx)).child(self.classic_controls(p, cx));
            if let Some(queue) = self.queue(p, cx) {
                body = body.child(queue);
            }
        }
        if let Some(chips) = self.chips(&state, cx) {
            body = body.child(chips);
        }

        let card = ashd_ui::overlay_panel(cx)
            .occlude()
            .track_focus(&self.state.focus)
            .key_context("Media")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| this.on_key(ev, cx)))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| this.classic_drag_to(ev, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.classic_end_seek(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.classic_end_seek(cx)))
            .absolute()
            .left(px(left))
            .bottom(px(bottom))
            .w(px(CARD_W))
            .font_family(t.font_sans.clone())
            .text_color(t.fg)
            .child(body);
        // The root also follows a drag that leaves the card.
        div()
            .size_full()
            .relative()
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| this.classic_drag_to(ev, cx)))
            .child(card)
    }
}

