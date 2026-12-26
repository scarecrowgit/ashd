//! The toasts before Lumen (det-05, det-12): square cards 380 wide with a 32 px picture box, 10 px from
//! the left edge and above the bar; compact 340 px ones for the network; a red ring that pulses twice
//! for a critical one; the tail "+15 more" with one chip per app. The queue, its clocks and what a click
//! does are the panel's own.

use std::time::{Duration, Instant};

use ashd_shell_core::{
    Spot,
    corner::{self, Seat},
    edges, hit_area,
};
use ashd_svc_notifications::{Notification, NotificationImage, Urgency};
use ashd_tokens::{
    metrics,
    motion::{EASE_OUT_CUBIC, timing},
};
use ashd_ui::{Icon, anim, fx::{flip, follow, hover_wash}, icon, presence::Timing, progress, theme};
use gpui::{
    Animation, AnimationExt as _, BoxShadow, ClickEvent, Context, Div, FontWeight, IntoElement, ObjectFit, SharedString,
    Stateful, StyledImage as _, Window, div, img, point, prelude::*, px,
};

use super::tail::{age_label, tail_groups};
use crate::{
    Hidden, Target, ToastsPanel,
    model::{Tail, Toast},
};

/// Slide distance of the enter animation (`translateX(-16px)`).
const SLIDE: f32 = 16.0;
/// Margin between the status bar and the lowest card, and from the left edge.
const EDGE: f32 = 10.0;
/// One pulse cycle of a critical card (`pulse 2.4s ease-out 2`).
const PULSE_MS: u64 = 2400;
/// Ring around a critical card at the top of its pulse (`0 0 0 4px` at 35 %).
const PULSE_RING: f32 = 4.0;
const PULSE_ALPHA: f32 = 0.35;
/// Apps named in the tail row; the rest are summed up as "+N".
const TAIL_APPS: usize = 4;

/// Card width: the compact det-12 card for network notices, else the det-05 one.
pub fn toast_width(category: Option<&str>) -> f32 {
    if category.is_some_and(|c| c.starts_with("network")) { metrics::classic::TOAST_COMPACT_W } else { metrics::TOAST_W }
}

/// Freedesktop `*.error` / `*.warning` categories get the warn frame (det-12 "no internet").
pub fn is_warning(category: Option<&str>) -> bool {
    category.is_some_and(|c| c.ends_with(".error") || c.ends_with(".warning"))
}

/// Shell `*.critical` categories (a device battery at 10 %) get the err frame and glyph of a
/// critical notification, without its pulse and without staying above everything.
pub fn is_alarm(category: Option<&str>) -> bool {
    category.is_some_and(|c| c.ends_with(".critical"))
}

/// The glyph in the 32x32 box when the app sent no picture: a ashd icon named by the
/// notification (shell notices send `ethernet`, `wifi_off` …), else a guess.
fn fallback_icon(n: &Notification) -> Icon {
    if let Some(NotificationImage::Name(name)) = &n.image
        && let Some(ic) = Icon::ALL.iter().copied().find(|ic| ic.path().strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg")) == Some(name.as_str()))
    {
        return ic;
    }
    let hay = format!(
        "{} {} {}",
        n.app_name.to_lowercase(),
        n.category.as_deref().unwrap_or("").to_lowercase(),
        n.desktop_entry.as_deref().unwrap_or("").to_lowercase()
    );
    if hay.contains("battery") || hay.contains("power") {
        Icon::Battery
    } else if hay.contains("transfer") || hay.contains("download") {
        Icon::Download
    } else if hay.contains("network") || hay.contains("wifi") {
        Icon::Wifi
    } else if hay.contains("volume") || hay.contains("audio") || hay.contains("sound") {
        Icon::Volume
    } else {
        Icon::Chat
    }
}

/// Pulse envelope over one cycle: up in the first 10 %, held to 30 %, gone by 40 %.
fn pulse_ramp(t: f32) -> f32 {
    let ease = |x: f32| anim::ease_out_quad(x.clamp(0.0, 1.0));
    match t {
        t if t < 0.1 => ease(t / 0.1),
        t if t < 0.3 => 1.0,
        t if t < 0.4 => 1.0 - ease((t - 0.3) / 0.1),
        _ => 0.0,
    }
}

impl ToastsPanel {
    fn classic_card(&self, toast: &Toast, now: Instant, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = theme(cx).clone();
        let id = toast.n.id;
        let n = &toast.n;
        let critical = n.urgency == Urgency::Critical;
        let hovered = toast.hovered;
        let has_default = n.has_default_action();

        // Shell notices (det-12): compact width, warn frame for `*.error` categories.
        let warn = !critical && is_warning(n.category.as_deref());
        let alarm = critical || is_alarm(n.category.as_deref());
        // 32x32 icon box
        let tint = if alarm {
            t.err
        } else if warn {
            t.warn
        } else {
            t.fg
        };
        let glyph = icon(fallback_icon(n), 15.).text_color(tint).into_any_element();
        let picture = match &n.image {
            Some(NotificationImage::Path(p)) => Some(img(p.clone())),
            Some(NotificationImage::Rgba { .. }) => self.state.images.get(&(id, n.seq)).map(|i| img(i.clone())),
            _ => None,
        };
        let icon_box = div()
            .w(px(32.))
            .h(px(32.))
            .flex_none()
            .border_1()
            .border_color(t.line)
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .text_color(tint)
            .child(match picture {
                Some(pic) => {
                    let fallback = fallback_icon(n);
                    pic.size_full().object_fit(ObjectFit::Contain).with_fallback(move || icon(fallback, 15.).into_any_element()).into_any_element()
                }
                None => glyph,
            });

        // header: APP NAME ......... age (cross-fades to the close button on hover)
        let age = SharedString::from(age_label(n.received, chrono::Local::now()).to_uppercase());
        let on_close = cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.close(id, cx);
        });
        let (s2, muted, radius) = (t.surface_2, t.fg_muted, t.radius_control);
        let swap = follow(
            SharedString::from(format!("toast-swap-{id}")),
            if hovered { 1.0 } else { 0.0 },
            Timing::new(timing::SWAP, anim::EASE_STANDARD),
            move |p| {
                div()
                    .relative()
                    .flex_none()
                    .child(div().child(age).opacity(1.0 - p))
                    .child(
                        div()
                            .id(SharedString::from(format!("toast-close-{id}")))
                            .absolute()
                            .right(px(-4.))
                            .top(px(-2.))
                            .w(px(18.))
                            .h(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(radius)
                            .opacity(p)
                            .cursor_pointer()
                            .child(hover_wash(s2, None, radius))
                            .child(icon(Icon::Close, 11.).text_color(muted))
                            .on_click(on_close),
                    )
            },
        )
        .fade();
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .h(px(14.))
            .font_family(t.font_mono.clone())
            .text_size(px(metrics::type_scale::LABEL.0))
            .text_color(t.fg_muted)
            .child(div().flex_1().min_w_0().truncate().child(SharedString::from(n.app_name.to_uppercase())))
            .child(swap);

        let mut text = div().flex().flex_col().gap(px(4.)).flex_1().min_w_0().child(header);
        if !n.summary.is_empty() {
            text = text.child(
                div()
                    .font_family(t.font_sans.clone())
                    .text_size(px(13.))
                    .line_height(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.fg)
                    .truncate()
                    .child(SharedString::from(n.summary.clone())),
            );
        }
        if !n.body.is_empty() {
            text = text.child(
                div()
                    .font_family(t.font_sans.clone())
                    .text_size(px(12.5))
                    .line_height(px(12.5 * 1.45))
                    .text_color(t.fg_muted)
                    .line_clamp(3)
                    .text_ellipsis()
                    .child(SharedString::from(n.body.clone())),
            );
        }
        if let Some(p) = n.progress {
            text = text.child(div().mt(px(2.)).child(progress(p as f32 / 100.0, metrics::PROGRESS_MID, cx)));
        }
        let buttons: Vec<Stateful<Div>> = n
            .button_actions()
            .enumerate()
            .map(|(ix, a)| {
                let key = a.key.clone();
                div()
                    .id(SharedString::from(format!("toast-{id}-action-{ix}")))
                    .h(px(metrics::BUTTON_SM_H))
                    .px(px(12.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(if ix == 0 { t.line } else { gpui::transparent_black() })
                    .rounded(t.radius_control)
                    .font_family(t.font_sans.clone())
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.fg)
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .child(hover_wash(t.surface_2, None, t.radius_control))
                    .child(SharedString::from(a.label.clone()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.invoke(id, &key, cx);
                    }))
            })
            .collect();
        if !buttons.is_empty() {
            text = text.child(div().flex().gap(px(6.)).mt(px(6.)).children(buttons));
        }

        // timer bar (2px, shrinks linearly; frozen while hovered)
        let timer_bar = toast.left(now).map(|left| {
            div().w_full().h(px(metrics::PROGRESS_THIN)).bg(t.line).child(div().h_full().bg(t.accent).w(gpui::relative(left)))
        });

        let ring_base = t.shadow_overlay();
        let err = t.err;
        let card = div()
            .id(SharedString::from(format!("toast-card-{id}")))
            .w(px(toast_width(n.category.as_deref())))
            .bg(t.surface)
            .border_1()
            .border_color(if alarm {
                t.err
            } else if warn {
                t.warn
            } else {
                t.line
            })
            .rounded(t.radius_panel)
            .shadow(ring_base.clone())
            .overflow_hidden()
            .when(has_default, |d| d.cursor_pointer())
            .on_hover(cx.listener(move |this, on: &bool, _, cx| this.on_over(Target::Card(id), *on, cx)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.activate(id, has_default, cx)))
            .child(div().p(px(14.)).flex().gap(px(12.)).child(icon_box).child(text))
            .children(timer_bar);

        if critical && !toast.exiting() {
            // Exactly two pulses, then the plain card.
            card.with_animations(
                SharedString::from(format!("toast-pulse-{id}")),
                vec![Animation::new(Duration::from_millis(PULSE_MS)); 2],
                move |el, _, p| {
                    let ramp = pulse_ramp(p);
                    let mut shadows = ring_base.clone();
                    shadows.push(BoxShadow {
                        color: ashd_ui::alpha(err, PULSE_ALPHA * ramp),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(PULSE_RING * ramp),
                        inset: false,
                    });
                    el.shadow(shadows)
                },
            )
            .into_any_element()
        } else {
            card.into_any_element()
        }
    }
}

impl ToastsPanel {
    /// The tail row: "+15 MORE" over one chip per app (glyph, name, count), the most
    /// notifications first. Click: the centre; close (on hover): just the row.
    fn classic_tail(&self, tail: &Tail, now: Instant, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = theme(cx).clone();
        let label = |s: String| {
            div()
                .font_family(t.font_mono.clone())
                .text_size(px(metrics::type_scale::LABEL.0))
                .line_height(px(metrics::type_scale::LABEL.1))
                .child(SharedString::from(s.to_uppercase()))
        };
        let groups = tail_groups(&tail.items);
        let rest: usize = groups.iter().skip(TAIL_APPS).map(|g| g.count).sum();
        let mut chips: Vec<gpui::AnyElement> = groups
            .iter()
            .take(TAIL_APPS)
            .map(|g| {
                let app = if g.app.is_empty() { "app" } else { g.app };
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .text_color(t.fg_muted)
                    .child(icon(fallback_icon(g.latest), 13.).text_color(t.fg_muted))
                    .child(label(app.to_string()).max_w(px(120.)).truncate())
                    .child(label(g.count.to_string()).text_color(t.fg))
                    .into_any_element()
            })
            .collect();
        if rest > 0 {
            chips.push(label(format!("+{rest}")).text_color(t.fg).into_any_element());
        }

        let hovered = tail.hovered;
        let (s2, muted, radius) = (t.surface_2, t.fg_muted, t.radius_control);
        let on_close = cx.listener(|this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.close_tail(false, cx);
        });
        let open = label("open".into());
        let swap = follow(
            SharedString::from("toast-tail-swap"),
            if hovered { 1.0 } else { 0.0 },
            Timing::new(timing::SWAP, anim::EASE_STANDARD),
            move |p| {
                div()
                    .relative()
                    .flex_none()
                    .child(div().child(open).opacity(1.0 - p))
                    .child(
                        div()
                            .id("toast-tail-close")
                            .absolute()
                            .right(px(-4.))
                            .top(px(-2.))
                            .w(px(18.))
                            .h(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(radius)
                            .opacity(p)
                            .cursor_pointer()
                            .child(hover_wash(s2, None, radius))
                            .child(icon(Icon::Close, 11.).text_color(muted))
                            .on_click(on_close),
                    )
            },
        )
        .fade();
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .h(px(14.))
            .text_color(t.fg_muted)
            .child(label(format!("+{} more", tail.len())).text_color(t.fg))
            .child(swap);

        let timer_bar = tail.running_since.is_some().then(|| {
            div().w_full().h(px(metrics::PROGRESS_THIN)).bg(t.line).child(div().h_full().bg(t.accent).w(gpui::relative(tail.left(now))))
        });

        div()
            .id("toast-tail")
            .w(px(metrics::TOAST_W))
            .bg(t.surface)
            .border_1()
            .border_color(t.line)
            .rounded(t.radius_panel)
            .shadow(t.shadow_overlay())
            .overflow_hidden()
            .cursor_pointer()
            .on_hover(cx.listener(|this, on: &bool, _, cx| this.on_over(Target::Tail, *on, cx)))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_tail(true, cx)))
            .child(
                div()
                    .px(px(14.))
                    .py(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(header)
                    .child(div().flex().flex_wrap().gap_x(px(14.)).gap_y(px(6.)).children(chips)),
            )
            .children(timer_bar)
            .into_any_element()
    }
}

/// How an old card moves: in 180 ms from 16 px left of its place, out by fading, 120 ms. A card that
/// arrives or leaves moves the ones around it: they glide.
fn placed(key: &str, card: gpui::AnyElement, exiting: bool) -> gpui::AnyElement {
    let frame = div().relative().child(hit_area(card));
    let frame = if exiting {
        frame
            .with_animation(SharedString::from(format!("toast-out-{key}")), anim::tween(timing::TOAST_OUT, EASE_OUT_CUBIC), |el, p| {
                el.opacity(1.0 - p)
            })
            .into_any_element()
    } else {
        frame
            .with_animation(SharedString::from(format!("toast-in-{key}")), anim::tween(timing::TOAST_IN, EASE_OUT_CUBIC), |el, p| {
                el.opacity(p).left(px(-SLIDE * (1.0 - p)))
            })
            .into_any_element()
    };
    flip(SharedString::from(format!("toast-flip-{key}")), frame).into_any_element()
}

impl ToastsPanel {
    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let Some(display) = self.ctx.display.as_ref().map(|d| d.id) else { return div() };
        if self.hidden(cx) != Hidden::No || self.state.queue.is_empty() {
            return div();
        }
        let now = Instant::now();
        // A line is running: the cards' or the tail's.
        if self.state.queue.is_running() || self.state.queue.tail.as_ref().is_some_and(|t| t.running_since.is_some()) {
            window.request_animation_frame();
        }
        let tail = self.state.queue.tail.clone().map(|tail| placed("tail", self.classic_tail(&tail, now, cx), tail.exiting()));
        let cards: Vec<Toast> = self.state.queue.display().into_iter().cloned().collect();
        let cards: Vec<_> =
            cards.iter().map(|t| placed(&t.n.id.to_string(), self.classic_card(t, now, cx), t.exiting())).collect();

        // 10 px from the left edge, over the rail, and 10 px above the bar. Over a fullscreen window
        // the stack follows the bar as in the other design; the rail never moved it here.
        let up = corner::lift(display, Seat::Toasts, cx);
        let bottom = theme(cx).bar_h + px(EDGE) + up;
        div().size_full().relative().child(self.sights(cx)).child(edges::glide(
            display,
            Spot::Middle,
            div()
                .absolute()
                .left(px(EDGE))
                .bottom(bottom)
                // the widest card; compact cards keep their own width (left-aligned)
                .w(px(metrics::TOAST_W))
                .items_start()
                .flex()
                .flex_col()
                .gap(px(metrics::TOAST_GAP))
                .children(tail)
                .children(cards)
                .child(corner::seat(display, Seat::Toasts)),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_by_category() {
        assert!(is_warning(Some("network.error")) && is_warning(Some("device.battery.warning")));
        assert!(!is_warning(Some("device.battery.critical")));
        assert!(is_alarm(Some("device.battery.critical")));
        assert!(!is_alarm(Some("network.error")) && !is_alarm(None));
        assert_eq!(toast_width(Some("device.battery.critical")), metrics::TOAST_W);
    }
}
