//! Notification toasts (boards `Toasts`, `DeskToasts`): cards at x 76, 12 px above the bar.
//! Every card is wrapped in `ashd_shell_core::hit_area`; the rest of the passive overlay is
//! click-through.
//!
//! Owner: notifications. Contract: ARCHITECTURE.md "Panels" — `ToastsPanel` is registered by
//! `ashd-shell` with `reg.register::<ToastsPanel>()`.
//!
//! The queue logic lives in [`model`] (no GPUI, unit-tested); this file is the view: the cards
//! (`kit::toast`; white for what needs you now; one line for the network), the tail row
//! ("15 more": what the two-card limit pushed off), enter and exit, hover-to-pause, click
//! handling, and the timer task that wakes the queue when something is due.
//!
//! They stand 12 px over the bar and right of the rail; over a fullscreen window, where both are
//! hidden, in the corner of the screen (`ashd_shell_core::edges`).
//!
//! Toasts never take the lit frame, and hide while a popup is open ([`Hidden`]).
//!
//! There is no typing in a toast: the passive overlay has no keyboard. "Reply" opens the
//! notification centre on that note (`ashd_shell_core::notes`).

mod model;

use std::{
    collections::HashMap,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use ashd_ipc::{PanelOp, Request};
use ashd_shell_core::{
    Panel, PanelContext, PanelId, Placement, Spot,
    apps::{app_for_app_id, dock_glyph},
    corner::{self, Seat},
    edges,
    hit_area,
    notes::{self, NoteTarget},
};
use ashd_svc_notifications::{Notification, NotificationImage};
use ashd_tokens::{
    metrics::popup,
    motion::{EASE_MOVE, lumen, timing},
};
use ashd_ui::{Icon, anim, fx::{flip, follow}, icon, kit, light_line, presence::Timing, theme};
use gpui::{
    AnyElement, AnimationExt as _, App, DispatchPhase, MouseExitEvent, MouseMoveEvent, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, Render, RenderImage, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Task, TruncateFrom, Window, div, font, img, px,
};

use model::{Hand, Queue, Tail, Toast, time_label};

/// The ages ("now", "2 min") are refreshed at least this often while cards are up.
const AGE_REFRESH: Duration = Duration::from_secs(15);
/// Room for the title inside a card: 380 less the border and the padding of 16 on both sides.
const TITLE_W: f32 = popup::TOAST_W - 34.0;
/// A sender's picture (an avatar), above the title.
const PICTURE: f32 = 40.0;

/// Panel state (fm rule: everything this region needs lives here).
pub struct ToastsPanelState {
    queue: Queue,
    /// Decoded `image-data` pictures, by (id, seq).
    images: HashMap<(u32, u64), Arc<RenderImage>>,
    timer: Option<Task<()>>,
    /// The pointer, and the card it stands on.
    hand: Hand<Target>,
    /// What the log said last about the clocks.
    logged: Vec<(u32, Option<&'static str>)>,
}

/// What the pointer can hold.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Card(u32),
    Tail,
}

pub struct ToastsPanel {
    pub ctx: PanelContext,
    pub state: ToastsPanelState,
}

/// Why the toasts are out of sight.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hidden {
    No,
    /// Under the notification centre: its list shows them, so their time goes on.
    ByCentre,
    /// Under another popup: they wait, their time stands still.
    ByPopup,
}

impl Hidden {
    /// `modal` is the open popup. The overview is not one: windows and toasts stay in sight.
    fn by(modal: Option<PanelId>) -> Self {
        match modal {
            None | Some(PanelId("overview")) => Self::No,
            Some(PanelId("notification-center")) => Self::ByCentre,
            Some(_) => Self::ByPopup,
        }
    }
}

impl ToastsPanel {
    fn hidden(&self, cx: &App) -> Hidden {
        Hidden::by(self.ctx.shell.modal(cx).map(|m| m.panel))
    }

    fn on_state(&mut self, cx: &mut Context<Self>) {
        let was_live = !self.state.queue.is_empty();
        let st = self.ctx.services.notifications.state.read(cx).clone();
        self.state.queue.sync(&st, Instant::now());
        for t in &self.state.queue.toasts {
            let key = (t.n.id, t.n.seq);
            if let std::collections::hash_map::Entry::Vacant(slot) = self.state.images.entry(key)
                && let Some(NotificationImage::Rgba { width, height, data }) = &t.n.image
                && let Some(img) = render_image(*width, *height, data)
            {
                slot.insert(img);
            }
        }
        self.after_change(was_live, cx);
    }

    fn on_timer(&mut self, cx: &mut Context<Self>) {
        let was_live = !self.state.queue.is_empty();
        for id in self.state.queue.tick(Instant::now()) {
            self.ctx.services.notifications.handle.expire(id);
        }
        self.after_change(was_live, cx);
    }

    /// `target` came under the pointer or went from under it. Its clock stops only once the pointer
    /// moves there ([`Self::on_move`]).
    fn on_over(&mut self, target: Target, on: bool, cx: &mut Context<Self>) {
        if self.state.hand.over(target, on) {
            self.hold(target, false, cx);
        }
    }

    fn on_move(&mut self, at: (f32, f32), cx: &mut Context<Self>) {
        if let Some(target) = self.state.hand.seen(at) {
            self.hold(target, true, cx);
        }
    }

    fn hold(&mut self, target: Target, on: bool, cx: &mut Context<Self>) {
        let now = Instant::now();
        let changed = match target {
            Target::Card(id) => self.state.queue.set_hover(id, on, now),
            Target::Tail => self.state.queue.set_tail_hover(on, now),
        };
        if changed {
            self.after_change(true, cx);
        }
    }

    /// One debug line per card whose clock starts, stops or goes on, and why.
    fn log_clocks(&mut self, now: Instant) {
        let clocks = self.state.queue.clocks(now);
        for (id, why, left) in &clocks {
            if self.state.logged.contains(&(*id, *why)) {
                continue;
            }
            match why {
                None => tracing::debug!("toast {id}: the clock runs, {:.1} s left", left.as_secs_f32()),
                Some(why) => tracing::debug!("toast {id}: the clock stands, {why}, {:.1} s left", left.as_secs_f32()),
            }
        }
        self.state.logged = clocks.into_iter().map(|(id, why, _)| (id, why)).collect();
    }

    /// Close the tail; what it summed up is expired like timed-out cards (it stays in the
    /// centre). With `open`, the centre opens on the way.
    fn close_tail(&mut self, open: bool, cx: &mut Context<Self>) {
        for id in self.state.queue.close_tail(Instant::now()) {
            self.ctx.services.notifications.handle.expire(id);
        }
        if open {
            self.ctx.shell.request(Request::Notifications { op: PanelOp::Open }, None, cx);
        }
        self.after_change(true, cx);
    }

    /// The card was clicked: its default action, or just close it.
    fn activate(&mut self, id: u32, has_default: bool, cx: &mut Context<Self>) {
        let handle = &self.ctx.services.notifications.handle;
        if has_default {
            handle.invoke_action(id, "default");
        } else {
            handle.dismiss(id);
        }
        self.leave(id, cx);
    }

    fn invoke(&mut self, id: u32, key: &str, cx: &mut Context<Self>) {
        self.ctx.services.notifications.handle.invoke_action(id, key);
        self.leave(id, cx);
    }

    /// "Reply": the centre opens on this note with its field focused. The note is not expired:
    /// for the app it is still open, and a transient one would be gone from the list.
    fn reply(&mut self, id: u32, cx: &mut Context<Self>) {
        self.leave(id, cx);
        notes::open_on(&self.ctx.shell, NoteTarget { id, reply: true }, cx);
    }

    fn close(&mut self, id: u32, cx: &mut Context<Self>) {
        self.ctx.services.notifications.handle.dismiss(id);
        self.leave(id, cx);
    }

    fn leave(&mut self, id: u32, cx: &mut Context<Self>) {
        self.state.queue.begin_exit(id, Instant::now());
        self.after_change(true, cx);
    }

    /// Re-arm the timer, drop pictures nobody shows any more, wake the overlay host when
    /// the panel went from empty to showing (or back), repaint.
    fn after_change(&mut self, was_live: bool, cx: &mut Context<Self>) {
        let live = !self.state.queue.is_empty();
        let queue = &self.state.queue;
        self.state.images.retain(|(id, seq), _| queue.toasts.iter().any(|t| t.n.id == *id && t.n.seq == *seq));
        let now = Instant::now();
        self.log_clocks(now);
        let queue = &self.state.queue;
        self.state.timer = None;
        if live {
            let due = queue.next_deadline(now).unwrap_or(now + AGE_REFRESH).min(now + AGE_REFRESH);
            let wait = due.saturating_duration_since(now).max(Duration::from_millis(1));
            self.state.timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |this, cx| this.on_timer(cx)).ok();
            }));
        }
        if live != was_live {
            self.ctx.shell.refresh_overlays(cx);
        }
        cx.notify();
    }
}

impl Panel for ToastsPanel {
    const ID: PanelId = PanelId("toasts");
    const PLACEMENT: Placement = Placement::Passive;

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let seen = ctx.services.notifications.state.read(cx).last_seq;
        cx.observe(&ctx.services.notifications.state, |this, _, cx| this.on_state(cx)).detach();
        // A popup that opens hides the toasts, one that closes brings them back.
        if let Some(shell) = ctx.shell.entity() {
            let mut was = Hidden::No;
            cx.observe(&shell, move |this: &mut Self, _, cx| {
                let hidden = this.hidden(cx);
                if hidden != was {
                    was = hidden;
                    let live = !this.state.queue.is_empty();
                    // A card that is gone from under the pointer does not say so.
                    this.state.queue.clear_hover(Instant::now());
                    this.state.hand = Hand::default();
                    this.state.queue.set_paused(hidden == Hidden::ByPopup, Instant::now());
                    this.after_change(live, cx);
                    this.ctx.shell.refresh_overlays(cx);
                }
            })
            .detach();
        }
        Self {
            ctx,
            state: ToastsPanelState { queue: Queue::new(seen), images: HashMap::new(), timer: None, hand: Hand::default(), logged: Vec::new() },
        }
    }

    fn is_live(&self, cx: &App) -> bool {
        !self.state.queue.is_empty() && self.hidden(cx) == Hidden::No
    }
}

/// RGBA8 -> the BGRA frame GPUI draws.
fn render_image(width: u32, height: u32, rgba: &[u8]) -> Option<Arc<RenderImage>> {
    let mut bgra = rgba.to_vec();
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let buf = image::RgbaImage::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
}

/// Network events are one line (board Toasts, "network"): what happened and one short value.
/// An error is a sentence, and buttons need a card: those are ordinary toasts.
fn is_line(n: &Notification) -> bool {
    n.category.as_deref().is_some_and(|c| c.starts_with("network.") && c != "network.error")
        && !n.needs_you_now()
        && n.button_actions().next().is_none()
        && n.body.chars().count() <= 24
}

fn named_icon(name: &str) -> Option<Icon> {
    Icon::ALL.iter().copied().find(|ic| ic.path().strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg")) == Some(name))
}

/// A picture sent as an icon-theme file is the sender's icon, any other its picture.
fn is_theme_icon(p: &Path) -> bool {
    p.components().any(|c| matches!(c.as_os_str().to_str(), Some("icons" | "pixmaps")))
}

/// `text` cut with "…" to one line of a card's title: the kit's title wraps.
fn one_line(text: &str, cx: &App) -> SharedString {
    let line = SharedString::from(text.split_whitespace().collect::<Vec<_>>().join(" "));
    let mut face = font(theme(cx).font_sans.clone());
    face.weight = FontWeight::MEDIUM;
    let size = px(ashd_tokens::metrics::text::LEAD.0);
    cx.text_system().line_wrapper(face, size).truncate_line(line, px(TITLE_W), "…", &[], TruncateFrom::End).0
}

impl ToastsPanel {
    /// The sender's glyph: the one a shell notice names, the app's own line glyph, its colour
    /// icon, else a guess.
    fn sender_icon(&self, n: &Notification, size: f32, cx: &App) -> AnyElement {
        let t = theme(cx);
        let tint = if n.needs_you_now() { t.now_muted } else { t.fg_muted };
        let glyph = move |ic: Icon| icon(ic, size).text_color(tint).into_any_element();
        if let Some(NotificationImage::Name(name)) = &n.image
            && let Some(ic) = named_icon(name)
        {
            return glyph(ic);
        }
        let apps = &self.ctx.services.apps.state.read(cx).apps;
        let name = n.app_name.trim();
        let entry = n.desktop_entry.as_deref().unwrap_or(name);
        let app = app_for_app_id(apps, entry.strip_suffix(".desktop").unwrap_or(entry)).or_else(|| app_for_app_id(apps, entry)).or_else(|| app_for_app_id(apps, name));
        if let Some(ic) = dock_glyph(app, entry, name) {
            return glyph(ic);
        }
        let guess = named_icon(n.glyph_name()).unwrap_or(Icon::Chat);
        let sent = match &n.image {
            Some(NotificationImage::Path(p)) if is_theme_icon(p) => Some(p.clone()),
            _ => None,
        };
        match app.and_then(|a| a.icon_path.clone()).or(sent) {
            Some(path) => ashd_ui::theme_icon(path, size).with_fallback(move || glyph(guess)).into_any_element(),
            None => glyph(guess),
        }
    }

    /// What the app sent as a picture (an avatar, a screenshot).
    fn picture(&self, n: &Notification, cx: &App) -> Option<AnyElement> {
        let pic = match &n.image {
            Some(NotificationImage::Path(p)) if !is_theme_icon(p) => img(p.clone()),
            Some(NotificationImage::Rgba { .. }) => img(self.state.images.get(&(n.id, n.seq))?.clone()),
            _ => return None,
        };
        let edge = theme(cx).line_2;
        Some(
            div()
                .mt(px(10.))
                .size(px(PICTURE))
                .flex_none()
                .child(pic.size_full().object_fit(ObjectFit::Cover).rounded(px(8.)).border_1().border_color(edge))
                .into_any_element(),
        )
    }

    /// One line, 340×48.
    fn line(&self, toast: &Toast, left: Option<f32>, cx: &mut Context<Self>) -> AnyElement {
        let id = toast.n.id;
        let glyph = self.sender_icon(&toast.n, 20., cx);
        let has_default = toast.n.has_default_action();
        kit::toast_line(card_id(id), glyph, toast.n.summary.clone(), toast.n.body.clone(), left, cx)
            .cursor_pointer()
            .on_hover(cx.listener(move |this, on: &bool, _, cx| this.on_over(Target::Card(id), *on, cx)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.activate(id, has_default, cx)))
            .into_any_element()
    }

    fn card(&self, toast: &Toast, now: Instant, cx: &mut Context<Self>) -> AnyElement {
        // With reduced motion the line stands still, full.
        let left = toast.left(now).map(|l| if anim::reduced_motion() { 1. } else { l });
        let n = &toast.n;
        if is_line(n) {
            return self.line(toast, left, cx);
        }
        let (id, white, has_default) = (n.id, n.needs_you_now(), n.has_default_action());
        let app = n.app_name.trim();
        let app = if app.is_empty() { "Unknown" } else { app };
        let title = if n.summary.trim().is_empty() { app } else { n.summary.as_str() };
        let mut card = kit::toast(card_id(id), one_line(title, cx))
            .from(self.sender_icon(n, 18., cx), app.to_string())
            .time(time_label(n, toast.total.is_some(), chrono::Local::now()))
            .now(white)
            .on_hover(cx.listener(move |this, on: &bool, _, cx| this.on_over(Target::Card(id), *on, cx)))
            .on_close(cx.listener(move |this, _: &ClickEvent, _, cx| this.close(id, cx)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.activate(id, has_default, cx)));
        if let Some(left) = left {
            card = card.left(left);
        }
        if let Some(picture) = self.picture(n, cx) {
            card = card.above(picture);
        }
        if !n.body.trim().is_empty() || n.progress.is_some() {
            let t = theme(cx);
            let ink = if white { t.now_muted } else { t.fg_muted };
            let progress = n.progress.map(|p| {
                // The time line of the card is a light line too.
                let line = light_line(f32::from(p) / 100.).key("progress");
                div().mt(px(10.)).child(if white { line.on_white() } else { line })
            });
            let body = (!n.body.trim().is_empty())
                .then(|| div().text_color(ink).line_clamp(3).text_ellipsis().child(SharedString::from(n.body.clone())));
            card = card.below(div().children(body).children(progress));
        }
        // The first button of the white card is filled, all others are outlined alike.
        let mut first = white;
        let mut add = |card: kit::Toast, button: kit::Button| {
            let button = if std::mem::take(&mut first) { button.primary() } else { button };
            card.action(button.focusable(false))
        };
        if n.reply_placeholder.is_some() {
            let button = kit::button("reply", "Reply").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.reply(id, cx);
            }));
            card = add(card, button);
        }
        for (ix, a) in n.button_actions().enumerate() {
            let key = a.key.clone();
            let button = kit::button(("action", ix), a.label.clone()).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.invoke(id, &key, cx);
            }));
            card = add(card, button);
        }
        card.into_any_element()
    }

    /// "15 more" and "Show all", over the cards. The whole row opens the centre; the × (under
    /// the pointer) only takes the row away.
    fn tail(&self, tail: &Tail, cx: &mut Context<Self>) -> AnyElement {
        let close = kit::close_button("toast-tail-close").focusable(false).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.close_tail(false, cx);
        }));
        let shown = if tail.hovered { 1. } else { 0. };
        let close = follow("toast-tail-x", shown, Timing::new(lumen::HOVER, EASE_MOVE), move |p| div().opacity(p).child(close)).fade();
        let all = kit::link("toast-tail-all", "Show all").focusable(false).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.close_tail(true, cx);
        }));
        kit::toast_tail(format!("{} more", tail.len()), cx)
            .id("toast-tail")
            .cursor_pointer()
            .on_hover(cx.listener(|this, on: &bool, _, cx| this.on_over(Target::Tail, *on, cx)))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_tail(true, cx)))
            .child(div().flex().items_center().gap(px(8.)).child(close).child(all))
            .into_any_element()
    }
}

/// Tells the panel about the pointer. The move is taken after the cards had it (`on_hover`).
fn pointer(panel: gpui::Entity<ToastsPanel>) -> impl IntoElement {
    let left = panel.clone();
    gpui::canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                let panel = panel.clone();
                cx.defer(move |cx| {
                    panel.update(cx, |this, cx| match at.0 < 0. {
                        // The far-away move that the shell sends when the pointer is not here.
                        true => this.state.hand.left(),
                        false => this.on_move(at, cx),
                    })
                });
            });
            window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    left.update(cx, |this, _| this.state.hand.left());
                }
            });
        },
    )
    .absolute()
    .size_0()
}

fn card_id(id: u32) -> SharedString {
    format!("toast-card-{id}").into()
}

/// `.s-up`: a card comes in 180 ms and 8 px up, and leaves by fading, 120 ms. One that arrives
/// or leaves moves the ones above it: they glide.
fn placed(key: &str, card: AnyElement, exiting: bool) -> AnyElement {
    let frame = div().relative().child(hit_area(card));
    let frame = if exiting {
        frame
            .with_animation(SharedString::from(format!("toast-out-{key}")), anim::tween(timing::TOAST_OUT, EASE_MOVE), |el, p| {
                el.opacity(1.0 - p)
            })
            .into_any_element()
    } else {
        frame
            .with_animation(SharedString::from(format!("toast-in-{key}")), anim::tween(lumen::POPUP_IN, EASE_MOVE), |el, p| {
                el.opacity(p).top(px(lumen::POPUP_RISE * (1.0 - p)))
            })
            .into_any_element()
    };
    flip(SharedString::from(format!("toast-flip-{key}")), frame).into_any_element()
}

impl Render for ToastsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(display) = self.ctx.display.as_ref().map(|d| d.id) else { return div() };
        if self.hidden(cx) != Hidden::No || self.state.queue.is_empty() {
            return div();
        }
        let now = Instant::now();
        if self.state.queue.is_running() && !anim::reduced_motion() {
            window.request_animation_frame();
        }
        let tail = self.state.queue.tail.clone().map(|tail| placed("tail", self.tail(&tail, cx), tail.exiting()));
        let cards: Vec<Toast> = self.state.queue.display().into_iter().cloned().collect();
        let cards: Vec<AnyElement> =
            cards.iter().map(|t| placed(&t.n.id.to_string(), self.card(t, now, cx), t.exiting())).collect();

        // Over the capture's "saved" card when that one is up.
        let up = corner::lift(display, Seat::Toasts, cx);
        let place = self.ctx.shell.rest_place(display, Spot::Left, popup::TOAST_W, cx).raised(up);
        // Over a fullscreen window in the corner of the screen, next to the bar and the rail when
        // they come in: the stack moves as one, the cards keep their own glide in it.
        let this = cx.entity();
        div().size_full().relative().child(pointer(this)).child(edges::glide(
            display,
            Spot::Left,
            place
                .put(div())
                .flex()
                .flex_col()
                .items_start()
                .gap(px(popup::TOAST_GAP))
                .children(tail)
                .children(cards)
                .child(corner::seat(display, Seat::Toasts)),
        ))
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_notifications::Urgency;

    use super::*;

    fn note(category: Option<&str>, body: &str) -> Notification {
        Notification {
            id: 1,
            seq: 1,
            app_name: "Network".into(),
            summary: "Connected to Home".into(),
            body: body.into(),
            actions: vec![],
            urgency: Urgency::Normal,
            image: None,
            category: category.map(Into::into),
            desktop_entry: None,
            expire_timeout_ms: None,
            resident: false,
            transient: false,
            progress: None,
            reply_placeholder: None,
            expired: false,
            sync_tag: None,
            received: chrono::Local::now(),
        }
    }

    /// Board Toasts, "network": one line; an error or a long text is an ordinary card.
    #[test]
    fn network_events_are_one_line() {
        assert!(is_line(&note(Some("network.connected"), "1 Gb/s")));
        assert!(is_line(&note(Some("network.disconnected"), "")));
        assert!(!is_line(&note(Some("network.error"), "Sign in")));
        assert!(!is_line(&note(Some("network.connected"), "A sentence that has no room at the end")));
        assert!(!is_line(&note(Some("device.battery.critical"), "")) && !is_line(&note(None, "")));
    }

    /// The low-battery notice of the battery panel: the white card with the battery glyph.
    #[test]
    fn a_low_battery_is_a_white_card() {
        let n = Notification {
            app_name: "Battery".into(),
            summary: "10% left".into(),
            urgency: Urgency::Critical,
            image: Some(NotificationImage::Name("bat".into())),
            sync_tag: Some("battery-low".into()),
            ..note(Some("device.battery.critical"), "Plug it in.")
        };
        assert!(n.needs_you_now() && n.timeout().is_none() && !is_line(&n));
        assert_eq!(named_icon("bat"), Some(Icon::Battery));
    }

    /// Main: any popup hides the toasts, the overview does not. The time of a card stands still
    /// under a popup, but not under the centre, whose list shows it.
    #[test]
    fn popups_hide_toasts() {
        assert_eq!(Hidden::by(None), Hidden::No);
        assert_eq!(Hidden::by(Some(PanelId("overview"))), Hidden::No);
        assert_eq!(Hidden::by(Some(PanelId("launcher"))), Hidden::ByPopup);
        assert_eq!(Hidden::by(Some(PanelId("quick-settings"))), Hidden::ByPopup);
        assert_eq!(Hidden::by(Some(PanelId("notification-center"))), Hidden::ByCentre);
    }

    #[test]
    fn pictures_and_icons() {
        assert!(is_theme_icon(Path::new("/run/share/icons/hicolor/48x48/apps/foo.png")));
        assert!(!is_theme_icon(Path::new("/tmp/avatar.png")));
        assert_eq!(named_icon("ethernet_off"), Some(Icon::EthernetOff));
        assert_eq!(named_icon("nope"), None);
    }
}
