//! The old passive half (det-08): the REC chip (30 high, `err` border, blinking 8 px dot, "REC
//! 00:14" mono, stop hint) and the countdown at the top, the result card at the right edge.

use std::time::{Duration, Instant};

use gpui::{
    ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Task, Window, div, img, px,
};
use ashd_shell_core::{
    hit_area,
    recording::Recording,
};
use ashd_tokens::metrics;
use ashd_ui::{Icon, fx::fade_slide, icon, label, theme};

use crate::{
    capture::clock,
    human_size,
    hud::{Countdown, Facts, HudEvent, HudItem, ScreenshotHudPanel, Toast, ToastBody},
};

/// The dot is lit for 600 ms, dim for 600 ms (the mockup's `1.2s steps(1)` keyframes).
const BLINK_MS: u64 = 600;

fn dot_lit(elapsed_ms: u128) -> bool {
    (elapsed_ms / u128::from(BLINK_MS)).is_multiple_of(2)
}

/// What only this face has.
#[derive(Default)]
pub(crate) struct ClassicHud {
    /// Wakes the panel for the dot's next step; asked for by a frame that shows the dot, so
    /// nothing runs without one.
    blink: Option<Task<()>>,
}

impl ScreenshotHudPanel {
    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let now = Instant::now();
        let Some(shown) = self.shown(now, window, cx) else { return div() };

        // The mockup parks the REC chip 20 px left of the scratchpad.
        let scratch = self.ctx.shell.entity().is_some_and(|s| s.read(cx).scratch_visible);
        let right = 20.0 + if scratch { metrics::SCRATCH_W } else { 0.0 };

        let mut root = div().size_full().relative().child(self.pointer(cx)).font_family(t.font_sans.clone()).text_color(t.fg);
        for entry in shown {
            let (fade, travel) = (entry.presence.value(now), entry.presence.movement(now));
            match entry.value {
                HudItem::Rec(rec) => {
                    self.blink(&rec, cx);
                    let chip = self.rec_chip(&rec, cx);
                    root = root.child(fade_slide(div().absolute().top(px(20.)).right(px(right)).child(hit_area(chip)), fade, travel, -6.0));
                }
                HudItem::Countdown(c) => {
                    let chip = self.countdown_chip(&c, cx);
                    root = root.child(fade_slide(
                        div().absolute().top(px(20.)).left_0().right_0().flex().justify_center().child(hit_area(chip)),
                        fade,
                        travel,
                        -6.0,
                    ));
                }
                HudItem::Toast(toast) => {
                    // (`fade_slide` sets the `top` of the two chips: they end at the very top)
                    // The result toast comes in from the right edge it sits at.
                    root = root.child(
                        div()
                            .absolute()
                            .right(px(right.max(14.0) - 16.0 * (1.0 - travel)))
                            .bottom(px(f32::from(t.bar_h) + 14.0))
                            .opacity(fade)
                            .child(hit_area(self.classic_card(&toast, cx))),
                    );
                }
            }
        }
        root
    }
}

impl ScreenshotHudPanel {
    /// One more frame when the dot changes.
    fn blink(&mut self, rec: &Recording, cx: &mut Context<Self>) {
        if rec.stopping {
            self.classic.blink = None;
            return;
        }
        let wait = BLINK_MS - rec.started.elapsed().as_millis() as u64 % BLINK_MS;
        self.classic.blink = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(wait.max(15))).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        }));
    }

    fn rec_chip(&self, rec: &Recording, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = theme(cx).clone();
        let elapsed = self.hud.read(cx).stopped_at.unwrap_or_else(|| rec.started.elapsed());
        let lit = dot_lit(elapsed.as_millis());
        let hud_entity = self.hud.clone();
        div()
            .id("rec-chip")
            .h(px(metrics::CONTROL_H))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(10.))
            .bg(t.surface)
            .border_1()
            .border_color(t.err)
            .rounded(t.radius_control)
            .cursor_pointer()
            .on_click(move |_: &ClickEvent, _, cx| hud_entity.update(cx, |_, cx| cx.emit(HudEvent::StopRecording)))
            .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(t.err).opacity(if lit && !rec.stopping { 1.0 } else { 0.2 }))
            .child(
                div()
                    .font_family(t.font_mono.clone())
                    .text_size(px(11.5))
                    .text_color(t.fg)
                    .child(SharedString::from(format!("REC {}", clock(elapsed.as_secs())))),
            )
            .child(label(if rec.stopping { "saving…" } else { "click to stop" }, cx))
    }

    fn countdown_chip(&self, c: &Countdown, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = theme(cx).clone();
        let hud_entity = self.hud.clone();
        div()
            .id("countdown-chip")
            .h(px(metrics::CONTROL_H))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(10.))
            .bg(t.surface)
            .border_1()
            .border_color(t.accent)
            .rounded(t.radius_control)
            .cursor_pointer()
            .on_click(move |_: &ClickEvent, _, cx| hud_entity.update(cx, |_, cx| cx.emit(HudEvent::CancelCountdown)))
            .child(icon(if c.record { Icon::Record } else { Icon::Camera }, metrics::icon_size::DENSE).text_color(t.accent))
            .child(
                div()
                    .font_family(t.font_mono.clone())
                    .text_size(px(16.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.fg)
                    .child(SharedString::from(c.left.to_string())),
            )
            .child(label(if c.record { "recording starts · click to cancel" } else { "capture · click to cancel" }, cx))
    }
}

impl ScreenshotHudPanel {
    fn classic_card(&self, toast: &Toast, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = theme(cx).clone();
        let failed = matches!(toast.body, ToastBody::Failed { .. });
        let shell = self.ctx.shell.clone();
        let id = toast.id;
        let close = self.emit(HudEvent::CloseToast);
        let card = div()
            .id(SharedString::from(format!("shot-toast-{}", toast.id)))
            .w(px(metrics::TOAST_W))
            .p(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .bg(t.surface)
            .border_1()
            .border_color(if failed { t.err } else { t.line })
            .rounded(t.radius_panel)
            .shadow(t.shadow_overlay())
            .on_hover(cx.listener(move |this, over: &bool, _, cx| this.card_hovered(id, *over, cx)));
        match &toast.body {
            ToastBody::Saved { path, thumb, video, facts, .. } => {
                let open_dir = path.parent().map(|p| p.to_string_lossy().into_owned());
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let dir = path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                let preview = div()
                    .w(px(64.))
                    .h(px(40.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .border_1()
                    .border_color(t.line)
                    .rounded(t.radius_control)
                    .child(match thumb {
                        Some(image) => img(image.clone()).size_full().object_fit(ObjectFit::Contain).into_any_element(),
                        None => icon(if *video { Icon::Video } else { Icon::Image }, 18.).text_color(t.fg_muted).into_any_element(),
                    });
                card.cursor_pointer()
                    .on_click(move |ev: &ClickEvent, window, cx| {
                        if let Some(dir) = &open_dir {
                            shell.spawn(["xdg-open".to_string(), dir.clone()], cx);
                        }
                        close(ev, window, cx);
                    })
                    .child(preview)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .flex_1()
                            .min_w_0()
                            .child(label(if *video { "recording saved" } else { "screenshot saved" }, cx))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.fg)
                                    .child(SharedString::from(name)),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .font_family(t.font_mono.clone())
                                    .text_size(px(10.5))
                                    .text_color(t.fg_muted)
                                    .child(SharedString::from(format!("{} · {dir}", facts_line(facts)))),
                            ),
                    )
            }
            ToastBody::Failed { title, message } => card
                .child(div().flex_none().child(icon(Icon::AlertTriangle, 18.).text_color(t.err)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .flex_1()
                        .min_w_0()
                        .child(label(title.clone(), cx))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .line_height(px(17.))
                                .text_color(t.fg)
                                .line_clamp(3)
                                .child(SharedString::from(message.clone())),
                        ),
                ),
        }
    }
}

/// `1920 × 1080 · 412 kB` of a picture, `00:14 · 3.5 MB` of a video.
fn facts_line(f: &Facts) -> String {
    let size = human_size(f.bytes);
    match (f.ran, f.dims) {
        (Some(ran), _) => format!("{} · {size}", clock(ran.as_secs())),
        (None, Some((w, h))) => format!("{w} × {h} · {size}"),
        (None, None) => size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_steps_every_600_ms() {
        assert_eq!([0, 599, 600, 1199, 1200].map(dot_lit), [true, true, false, false, true]);
    }

    #[test]
    fn what_a_card_says_about_its_file() {
        let shot = Facts { dims: Some((1920, 1080)), ran: None, bytes: 412 * 1024 };
        assert_eq!(facts_line(&shot), "1920 × 1080 · 412 kB");
        assert_eq!(facts_line(&Facts { dims: None, ran: Some(Duration::from_secs(14)), bytes: 7 << 19 }), "00:14 · 3.5 MB");
    }
}
