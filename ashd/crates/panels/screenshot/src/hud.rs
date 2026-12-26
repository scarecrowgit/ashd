//! The passive half of the screenshot panel: what stays on screen *after* the capture overlay is
//! gone (boards CapRecord, CapSaved): the countdown, the frame around what is being filmed with
//! its pill, and the result card. The modal [`crate::ScreenshotPanel`] owns the state ([`Hud`],
//! an entity shared through a global, and shell-core's `recording`) and its timers; one
//! [`ScreenshotHudPanel`] per display draws the parts that belong to its output.

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, App, AppContext as _, Context, Div, Entity, EventEmitter, Global, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, Render, RenderImage, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Window, div, img, px,
};
use ashd_shell_core::{
    edges, hand::{self, Hand},
    Panel, PanelContext, PanelId, Placement, Spot,
    corner::{self, Seat},
    frame::bar_fit,
    hit_area,
    recording::{self, Recording, RecordingState},
};
use ashd_tokens::metrics::{self, popup, radius};
use ashd_ui::{
    Design, Icon,
    anim::{self, motion},
    fx::fade_slide,
    icon, kit,
    presence::{Entry, PresenceList, Timing},
    theme,
};

use crate::classic::ClassicHud;
use crate::capture::{Dim, Frame, Hold, PILL_H, PILL_NAME_MAX, PILL_OVER_BAR, Rect, clock, pill_pos, pill_width};

/// The countdown before a delayed capture.
#[derive(Clone, Debug, PartialEq)]
pub struct Countdown {
    pub output: String,
    pub left: u32,
    pub record: bool,
}

/// Figures of a saved file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facts {
    /// Pixels of a picture.
    pub dims: Option<(u32, u32)>,
    /// Length of a video.
    pub ran: Option<Duration>,
    pub bytes: u64,
}

/// What a card says.
#[derive(Clone)]
pub enum ToastBody {
    Saved {
        path: PathBuf,
        thumb: Option<Arc<RenderImage>>,
        video: bool,
        title: &'static str,
        /// The Classic card's picture.
        small: Option<Arc<RenderImage>>,
        /// Lumen's sentence.
        detail: String,
        /// The figures the Classic card lists.
        facts: Facts,
    },
    Failed { title: String, message: String },
}

#[derive(Clone)]
pub struct Toast {
    pub id: u64,
    pub output: String,
    pub body: ToastBody,
    pub stay: Stay,
}

/// How long a card still stays; the clock stands while the pointer is on it, once it has moved there
/// ([`Hand`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stay {
    total: Duration,
    /// Left when the clock was last started or stopped.
    left: Duration,
    /// Since when it runs; `None`: it stands.
    since: Option<Instant>,
}

impl Stay {
    pub fn new(total: Duration, now: Instant) -> Self {
        Self { total, left: total, since: Some(now) }
    }

    pub fn left(&self, now: Instant) -> Duration {
        self.since.map_or(self.left, |s| self.left.saturating_sub(now.saturating_duration_since(s)))
    }

    /// The part of the time that is left, 1 → 0.
    pub fn share(&self, now: Instant) -> f32 {
        self.left(now).as_secs_f32() / self.total.as_secs_f32().max(f32::EPSILON)
    }

    pub fn runs(&self) -> bool {
        self.since.is_some()
    }

    pub fn hold(&mut self, held: bool, now: Instant) {
        self.left = self.left(now);
        self.since = (!held).then_some(now);
    }
}

/// State shared by the capture controller and the per-display HUD panels.
#[derive(Default)]
pub struct Hud {
    pub countdown: Option<Countdown>,
    /// How long the recording ran when Stop was pressed: its clock stands from then on.
    pub stopped_at: Option<Duration>,
    pub toast: Option<Toast>,
    /// `ashd-fm` is installed: the card offers "Show in Files".
    pub files_app: bool,
}

/// What the HUD asks the controller to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HudEvent {
    StopRecording,
    CancelCountdown,
    /// The pointer came to the card or left it.
    ToastHeld,
    CloseToast,
}

impl EventEmitter<HudEvent> for Hud {}

impl Hud {
    /// Anything of its own to draw on `output`? (The recording is shell-core's.)
    pub fn visible_on(&self, output: &str) -> bool {
        self.countdown.as_ref().is_some_and(|c| c.output == output) || self.toast.as_ref().is_some_and(|t| t.output == output)
    }
}

struct HudGlobal(Entity<Hud>);

impl Global for HudGlobal {}

/// The shared [`Hud`] entity (created by whichever panel is built first).
pub fn shared(cx: &mut App) -> Entity<Hud> {
    if let Some(g) = cx.try_global::<HudGlobal>() {
        return g.0.clone();
    }
    let hud = cx.new(|_| Hud::default());
    cx.set_global(HudGlobal(hud.clone()));
    hud
}

/// What the HUD shows, kept while it leaves (the shared state is already `None`).
#[derive(Clone)]
pub(crate) enum HudItem {
    Rec(Recording),
    Countdown(Countdown),
    Toast(Toast),
}

fn paced_items(design: Design) -> PresenceList<&'static str, HudItem> {
    let (enter, exit) = match design {
        Design::Classic => (
            Timing::new(anim::timing::ITEM_IN, anim::EASE_OUT_EXPO),
            Timing::new(anim::timing::ITEM_OUT, anim::EASE_OUT_QUAD),
        ),
        Design::Lumen => {
            (Timing::new(motion::lumen::POPUP_IN, motion::EASE_MOVE), Timing::new(motion::lumen::INSTANT, motion::EASE_MOVE))
        }
    };
    PresenceList::new(enter, exit).animate_first()
}

/// Passive overlay panel: one per display.
pub struct ScreenshotHudPanel {
    pub(crate) ctx: PanelContext,
    pub(crate) hud: Entity<Hud>,
    rec: Entity<RecordingState>,
    /// What is drawn: each part fades in and out (the passive surface stays until the last
    /// one has left).
    items: PresenceList<&'static str, HudItem>,
    /// The design whose timings `items` has.
    paced: Design,
    pub(crate) classic: ClassicHud,
    /// The pointer, and the card (its id) it stands on.
    hand: Hand<u64>,
    /// The surface was live at the last render (to tell the host when the exit is over).
    was_live: bool,
}

impl ScreenshotHudPanel {
    /// The niri output name (else the display id) this instance lives on.
    fn output(&self, cx: &App) -> Option<String> {
        let d = self.ctx.display.as_ref()?;
        Some(self.ctx.shell.display(d.id, cx).unwrap_or_else(|| d.clone()).output_label())
    }
}

impl Panel for ScreenshotHudPanel {
    const ID: PanelId = PanelId("screenshot-hud");
    const PLACEMENT: Placement = Placement::Passive;

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let hud = shared(cx);
        cx.observe(&hud, |_, _, cx| cx.notify()).detach();
        let rec = recording::state(cx);
        cx.observe(&rec, |_, _, cx| cx.notify()).detach();
        let paced = theme(cx).design;
        Self { ctx, hud, rec, items: paced_items(paced), paced, classic: ClassicHud::default(), hand: Hand::default(), was_live: false }
    }

    fn is_live(&self, cx: &App) -> bool {
        // Parts that are still leaving keep the surface.
        !self.items.is_empty()
            || self.output(cx).is_some_and(|o| {
                self.hud.read(cx).visible_on(&o) || self.rec.read(cx).current.as_ref().is_some_and(|r| r.output == o)
            })
    }
}

impl Render for ScreenshotHudPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl ScreenshotHudPanel {
    /// The parts to draw now, the leaving ones too, for whichever face; `None`: no display.
    pub(crate) fn shown(&mut self, now: Instant, window: &Window, cx: &mut Context<Self>) -> Option<Vec<Entry<&'static str, HudItem>>> {
        let output = self.output(cx)?;
        let design = theme(cx).design;
        if self.paced != design && self.items.is_empty() {
            (self.items, self.paced) = (paced_items(design), design);
        }
        let hud = self.hud.read(cx);
        let mut current: Vec<(&'static str, HudItem)> = Vec::new();
        if let Some(r) = self.rec.read(cx).current.clone().filter(|r| r.output == output) {
            current.push(("rec", HudItem::Rec(r)));
        }
        if let Some(c) = hud.countdown.clone().filter(|c| c.output == output) {
            current.push(("countdown", HudItem::Countdown(c)));
        }
        if let Some(x) = hud.toast.clone().filter(|x| x.output == output) {
            current.push(("toast", HudItem::Toast(x)));
        }
        self.items.sync(now, current);
        let shown: Vec<_> = self.items.entries(now).to_vec();
        if self.items.is_animating(now) {
            window.request_animation_frame();
        }
        // The last part has left: tell the overlay host, which then drops the surface.
        let live = !shown.is_empty();
        if self.was_live && !live {
            self.ctx.shell.refresh_overlays(cx);
        }
        self.was_live = live;

        Some(shown)
    }

    /// Follows the pointer: one that moves on the card holds it.
    pub(crate) fn pointer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        hand::sights(move |at, cx| {
            this.update(cx, |this, cx| match at {
                Some(at) => {
                    if let Some(id) = this.hand.seen(at) {
                        this.hold(id, true, cx);
                    }
                }
                None => this.hand.left(),
            })
        })
    }

    pub(crate) fn card_hovered(&mut self, id: u64, over: bool, cx: &mut Context<Self>) {
        if self.hand.over(id, over) {
            self.hold(id, false, cx);
        }
    }

    pub(crate) fn render_lumen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let now = Instant::now();
        let Some(shown) = self.shown(now, window, cx) else { return div() };
        let mut root = div().size_full().relative().child(self.pointer(cx)).font_family(t.font_sans.clone()).text_color(t.fg);
        for entry in shown {
            let (fade, travel) = (entry.presence.value(now), entry.presence.movement(now));
            let rise = move |el: Div| fade_slide(el, fade, travel, motion::lumen::POPUP_RISE);
            match entry.value {
                HudItem::Rec(rec) => {
                    if let Some(b) = rec.rect {
                        // Just outside the filmed pixels; the pointer goes through it.
                        root = root.child(
                            div()
                                .absolute()
                                .left(b.left() - px(1.))
                                .top(b.top() - px(1.))
                                .w(b.size.width + px(2.))
                                .h(b.size.height + px(2.))
                                .border_1()
                                .border_color(t.light())
                                .opacity(fade),
                        );
                    }
                    root = root.child(self.rec_pill(&rec, rise, window, cx));
                }
                HudItem::Countdown(c) => {
                    // over a fullscreen window the bar is out of sight, and the pill goes down with it
                    let bar = self.ctx.display.as_ref().map_or(1., |d| edges::sight(d.id, cx).bar);
                    root = root.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom(t.bar_h * bar + px(PILL_OVER_BAR))
                            .flex()
                            .justify_center()
                            .child(rise(hit_area(self.countdown_pill(&c, cx)))),
                    );
                }
                HudItem::Toast(toast) => {
                    let Some(display) = self.ctx.display.as_ref().map(|d| d.id) else { continue };
                    if toast.stay.runs() && !anim::reduced_motion() {
                        window.request_animation_frame();
                    }
                    let place = self.ctx.shell.passive_place(display, Spot::Left, popup::TOAST_W, cx);
                    root = root.child(
                        place
                            .put(div())
                            .child(rise(hit_area(self.toast_card(&toast, now, cx))))
                            // The notification toasts stand on it.
                            .child(corner::seat(display, Seat::Capture)),
                    );
                }
            }
        }
        root
    }
}

/// The box of the two pills (`.s-tip`, 40 high).
fn pill(cx: &App) -> Div {
    let t = theme(cx);
    div()
        .h(px(PILL_H))
        .pl(px(12.))
        .pr(px(6.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .bg(t.surface)
        .border_1()
        .border_color(t.line_2)
        .rounded(px(radius::row()))
        .whitespace_nowrap()
        .occlude()
}

fn pill_button(id: &'static str, text: &'static str) -> kit::Button {
    kit::button(id, text).small().h(px(28.)).focusable(false)
}

impl ScreenshotHudPanel {
    /// Asks the controller for `ev`.
    pub(crate) fn emit(&self, ev: HudEvent) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        let hud = self.hud.clone();
        move |_, _, cx| hud.update(cx, |_, cx| cx.emit(ev.clone()))
    }

    /// Dot, clock, what is filmed, Stop; next to the filmed area (see [`pill_pos`]).
    fn rec_pill(&self, rec: &Recording, rise: impl Fn(Div) -> Div, window: &Window, cx: &App) -> Div {
        let t = theme(cx);
        let elapsed = self.hud.read(cx).stopped_at.unwrap_or_else(|| rec.started.elapsed());
        let time = clock(elapsed.as_secs());

        let size = window.viewport_size();
        let bounds = Dim::new(f32::from(size.width), f32::from(size.height));
        let area = rec.rect.map(|b| {
            Rect::new(f32::from(b.left()), f32::from(b.top()), f32::from(b.size.width), f32::from(b.size.height))
        });
        let scratch = self.ctx.shell.entity().is_some_and(|s| s.read(cx).scratch_visible);
        let frame = Frame {
            left: f32::from(t.rail_w),
            right: if scratch { metrics::SCRATCH_W } else { 0.0 },
            bottom: f32::from(t.bar_h),
            bar_free: self
                .ctx
                .display
                .as_ref()
                .and_then(|d| bar_fit(d.id, cx))
                .map(|f| (f.dock_left + f.dock, f.width - f.end)),
        };
        let (hold, top) = pill_pos(area, pill_width(&rec.name, &time), bounds, frame);

        let stop = pill_button("rec-stop", if rec.stopping { "Saving…" } else { "Stop" })
            .disabled(rec.stopping)
            .on_click(self.emit(HudEvent::StopRecording));
        let el = pill(cx)
            .child(div().size(px(8.)).flex_none().rounded_full().bg(t.light()))
            .child(kit::mono(time, cx).flex_none().text_color(t.strong))
            .child(kit::clip(kit::meta(rec.name.clone(), cx)).max_w(px(PILL_NAME_MAX)))
            .child(stop);
        let at = div().absolute().top(px(top));
        let at = match hold {
            Hold::Left(x) => at.left(px(x)),
            Hold::Right(x) => at.right(px(bounds.w - x)),
        };
        at.child(rise(hit_area(el)))
    }

    fn countdown_pill(&self, c: &Countdown, cx: &App) -> Div {
        let t = theme(cx);
        pill(cx)
            .child(kit::small(if c.record { "Recording in" } else { "Capture in" }, cx))
            .child(kit::mono(c.left.to_string(), cx).text_color(t.strong))
            .child(pill_button("countdown-cancel", "Cancel").on_click(self.emit(HudEvent::CancelCountdown)))
    }

    /// The clock of card `id` stands (`held`) or goes on.
    fn hold(&self, id: u64, held: bool, cx: &mut Context<Self>) {
        self.hud.update(cx, |h, cx| {
            // (asked at every move)
            let Some(x) = h.toast.as_mut().filter(|x| x.id == id && x.stay.runs() == held) else { return };
            x.stay.hold(held, Instant::now());
            cx.emit(HudEvent::ToastHeld);
            cx.notify();
        });
    }

    fn toast_card(&self, toast: &Toast, now: Instant, cx: &Context<Self>) -> kit::Toast {
        let id = SharedString::from(format!("shot-toast-{}", toast.id));
        let shot = toast.id;
        let held = cx.listener(move |this, over: &bool, _, cx| this.card_hovered(shot, *over, cx));
        // With reduced motion the line does not run.
        let left = if anim::reduced_motion() { 1.0 } else { toast.stay.share(now) };
        match &toast.body {
            ToastBody::Failed { title, message } => kit::toast(id, title.clone()).text(message.clone()).left(left).on_hover(held),
            ToastBody::Saved { path, thumb, video, title, detail, .. } => {
                // Runs `argv` and closes the card.
                let run = |argv: Vec<String>| {
                    let (shell, close) = (self.ctx.shell.clone(), self.emit(HudEvent::CloseToast));
                    move |ev: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                        shell.spawn(argv.clone(), cx);
                        close(ev, window, cx);
                    }
                };
                let file = path.to_string_lossy().into_owned();
                let open = vec!["xdg-open".to_string(), file.clone()];
                let show = ["ashd", "fm", "--", "--select", &file].map(String::from).to_vec();
                let card = kit::toast(id, *title)
                    .above(preview(thumb.clone(), *video, cx).on_click(run(open.clone())))
                    .text(detail.clone())
                    .action(kit::button("open", "Open").focusable(false).on_click(run(open)))
                    .left(left)
                    .on_hover(held);
                if self.hud.read(cx).files_app {
                    card.action(kit::button("show", "Show in Files").focusable(false).on_click(run(show)))
                } else {
                    card
                }
            }
        }
    }
}

/// The picture over the title, 186 high; a video has its icon there.
fn preview(thumb: Option<Arc<RenderImage>>, video: bool, cx: &App) -> gpui::Stateful<Div> {
    let t = theme(cx);
    let inside: AnyElement = match thumb {
        // Never enlarged: a small region stays sharp.
        Some(image) => img(image).size_full().object_fit(ObjectFit::ScaleDown).into_any_element(),
        None => icon(if video { Icon::Video } else { Icon::Image }, 24.).text_color(t.fg_muted).into_any_element(),
    };
    div()
        .id("preview")
        .w_full()
        .h(px(186.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .bg(t.bg)
        .border_1()
        .border_color(t.line_2)
        .cursor_pointer()
        .child(inside)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Board CapSaved: the line runs out in 5 s, and stands while the pointer is on the card.
    #[test]
    fn the_time_of_a_card_stands_under_the_pointer() {
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        let mut s = Stay::new(Duration::from_secs(5), t0);
        assert_eq!(s.share(t0), 1.0);
        assert!((s.share(at(1000)) - 0.8).abs() < 1e-3);
        s.hold(true, at(1000));
        assert!(!s.runs());
        assert_eq!(s.left(at(60_000)), Duration::from_secs(4), "however long it is held");
        s.hold(false, at(60_000));
        assert_eq!(s.left(at(61_000)), Duration::from_secs(3), "and goes on from there");
        assert_eq!(s.left(at(99_000)), Duration::ZERO);
        assert_eq!(s.share(at(99_000)), 0.0);
    }

    /// A card that comes up under a resting pointer goes on time; one the pointer moves on waits.
    #[test]
    fn only_a_moving_pointer_holds_the_card() {
        let t0 = Instant::now();
        let mut stay = Stay::new(Duration::from_secs(5), t0);
        let mut hand = Hand::default();
        assert!(!hand.over(1, true));
        assert_eq!((hand.seen((200., 900.)), hand.seen((200., 900.))), (None, None), "it rests there");
        assert_eq!(stay.left(t0 + Duration::from_secs(5)), Duration::ZERO);
        assert_eq!(hand.seen((201., 900.)), Some(1));
        stay.hold(true, t0 + Duration::from_secs(1));
        assert_eq!(stay.left(t0 + Duration::from_secs(60)), Duration::from_secs(4));
        assert!(hand.over(1, false), "going off lets it go");
    }

    #[test]
    fn visibility_is_per_output() {
        let mut h = Hud::default();
        assert!(!h.visible_on("DP-1"));
        h.countdown = Some(Countdown { output: "DP-1".into(), left: 3, record: false });
        assert!(h.visible_on("DP-1"));
        assert!(!h.visible_on("HDMI-A-1"));
        h.countdown = None;
        assert!(!h.visible_on("DP-1"));
    }
}
