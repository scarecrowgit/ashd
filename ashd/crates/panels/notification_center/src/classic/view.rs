//! The notification centre before Lumen (det-05): 400 px, growing up from the bell in the status
//! bar. Top to bottom: header ("Notifications", "Clear all"), the do-not-disturb row (switch; click
//! the text to edit the schedule), then the history grouped by app, or "All caught up". State,
//! requests and the schedule are the panel's and the service's own.

use std::time::Instant;

use ashd_shell_core::Panel as _;
use ashd_svc_notifications::{Days, Notification, NotificationsState, Schedule, Tod, Urgency};
use ashd_tokens::{LayoutVariant, metrics};
use ashd_ui::{
    ButtonKind, FieldState, Icon, button_small, field, flip, hover_wash, icon, icon_button_sized, label, progress, reveal,
    theme, toggle,
};
use chrono::Local;
use gpui::{
    ClickEvent, Context, Div, ElementId, FontWeight, IntoElement, SharedString, Stateful, Window, div, prelude::*, px,
};

use super::groups::{age_label, group_icon};
use crate::{
    NotificationCenterPanel,
    groups::{Group, app_icon_path, group_by_app},
};

/// Group header: colour app icon, and the stroke glyph used when the app has none.
const GROUP_ICON: f32 = 16.;
const GROUP_GLYPH: f32 = 13.;
/// Height of the empty state.
const EMPTY_H: f32 = 170.0;
/// Space kept above the card.
const TOP_GAP: f32 = 12.0;
/// Time-of-day editing granularity.
const STEP_MINUTES: i32 = 30;

/// `scheduled 23:00 – 08:00`, and the days when it is not every day (the old schedule was).
fn scheduled(s: &Schedule) -> String {
    let window = format!("scheduled {} – {}", s.start.label(), s.end.label());
    match s.days {
        Days::ALL => window,
        days if days.is_empty() => "scheduled on no day".into(),
        days => format!("{window} · {}", days.label()),
    }
}

/// The line under "Do not disturb".
fn dnd_line(st: &NotificationsState) -> String {
    match (st.dnd, st.dnd_until) {
        (true, Some(end)) => format!("on until {}", end.label()),
        (true, None) => "on · until turned off".into(),
        (false, _) if st.schedule.enabled => scheduled(&st.schedule),
        (false, _) => "off · click to schedule".into(),
    }
}

/// Mono caps text (group names, counts) in `color`.
fn caps(text: &str, size: f32, color: gpui::Hsla, cx: &gpui::App) -> Div {
    let t = theme(cx);
    div()
        .flex_none()
        .font_family(t.font_mono.clone())
        .text_size(px(size))
        .line_height(px(size + 3.))
        .text_color(color)
        .child(SharedString::from(text.to_uppercase()))
}

impl NotificationCenterPanel {
    fn classic_header(&self, empty: bool, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(26.))
            .child(ashd_ui::title("Notifications", cx))
            .when(!empty, |d| {
                d.child(
                    button_small("nc-clear-all", "Clear all", ButtonKind::Ghost, cx).on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            this.ctx.services.notifications.handle.dismiss_all();
                            cx.notify();
                        },
                    )),
                )
            })
    }

    fn time_stepper(
        &self,
        id: &'static str,
        caption: &str,
        value: Tod,
        edit: fn(&mut Schedule, i32),
        cx: &mut Context<Self>,
    ) -> Div {
        let t = theme(cx).clone();
        let step = STEP_MINUTES;
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(label(caption, cx))
            .child(icon_button_sized(ElementId::from((id, 0u32)), Icon::Minus, 24., 12., cx).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.edit_schedule(|s| edit(s, -step), cx)),
            ))
            .child(
                div()
                    .w(px(40.))
                    .flex()
                    .justify_center()
                    .font_family(t.font_mono.clone())
                    .text_size(px(12.))
                    .text_color(t.fg)
                    .child(value.label()),
            )
            .child(icon_button_sized(ElementId::from((id, 1u32)), Icon::Plus, 24., 12., cx).on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.edit_schedule(|s| edit(s, step), cx)),
            ))
    }

    fn dnd_row(&self, dnd: bool, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let st = self.ctx.services.notifications.state.read(cx);
        let (schedule, line) = (st.schedule, dnd_line(st));
        let top = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .p(px(10.))
            .child(icon(Icon::Pause, 14.).text_color(if dnd { t.accent } else { t.fg }))
            .child(
                div()
                    .id("nc-dnd-text")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .cursor_pointer()
                    .child(
                        div()
                            .font_family(t.font_sans.clone())
                            .text_size(px(metrics::type_scale::UI.0))
                            .text_color(t.fg)
                            .child("Do not disturb"),
                    )
                    .child(label(line, cx))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_plan(cx))),
            )
            .child(toggle(
                "nc-dnd",
                dnd,
                {
                    let handle = self.ctx.services.notifications.handle.clone();
                    move |on, _, _| handle.set_dnd(*on)
                },
                cx,
            ));
        let mut row = div().mt(px(8.)).border_1().border_color(t.line).rounded(t.radius_control).child(top);
        let now = Instant::now();
        let view = self.state.schedule_view;
        if !view.is_gone(now) {
            let (fade, open) = (view.value(now), view.movement(now));
            let editor = {
                div()
                    .opacity(fade)
                    .p(px(10.))
                    .border_t_1()
                    .border_color(t.line)
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .font_family(t.font_sans.clone())
                                    .text_size(px(metrics::type_scale::UI.0))
                                    .text_color(t.fg)
                                    .child("Turn on automatically"),
                            )
                            .child(toggle(
                                "nc-schedule",
                                schedule.enabled,
                                cx.listener(|this, on: &bool, _, cx| {
                                    let on = *on;
                                    this.edit_schedule(|s| s.enabled = on, cx);
                                }),
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(self.time_stepper(
                                "nc-from",
                                "from",
                                schedule.start,
                                |s, d| s.start = s.start.shifted(d),
                                cx,
                            ))
                            .child(self.time_stepper("nc-to", "to", schedule.end, |s, d| s.end = s.end.shifted(d), cx)),
                    )
            };
            row = row.child(reveal("nc-schedule-reveal", open, move |_| editor));
        }
        row
    }

    /// One notification: title + age (a close button on hover), body, progress, actions.
    fn classic_item(&self, n: &Notification, first: bool, fade: f32, alive: bool, now: chrono::DateTime<Local>, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = theme(cx).clone();
        let id = n.id;
        let critical = n.urgency == Urgency::Critical;
        let group: SharedString = format!("nc-item-{id}").into();
        let s2 = t.surface_2;

        let age = div()
            .relative()
            .flex_none()
            .child(
                caps(&age_label(n.received, now), 10., t.fg_muted, cx).group_hover(group.clone(), |s| s.opacity(0.)),
            )
            .child(
                div()
                    .id(ElementId::from(("nc-close", id)))
                    .absolute()
                    .right(px(-4.))
                    .top(px(-3.))
                    .size(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(t.radius_control)
                    .opacity(0.)
                    .group_hover(group.clone(), |s| s.opacity(1.))
                    .cursor_pointer()
                    .child(hover_wash(t.line, None, t.radius_control))
                    .child(icon(Icon::Close, 11.).text_color(t.fg_muted))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.dismiss(id, cx);
                    })),
            );

        let mut el = div()
            .id(ElementId::from(("nc-item", id)))
            .group(group)
            .flex()
            .flex_col()
            .gap(px(3.))
            .px(px(10.))
            .py(px(8.))
            .rounded(t.radius_control)
            .when(first, |d| d.bg(s2))
            .when(!first, |d| d.child(hover_wash(s2, None, t.radius_control)))
            .when(critical, |d| d.border_l_2().border_color(t.err))
            .opacity(fade)
            .cursor_pointer()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(t.font_sans.clone())
                            .text_size(px(metrics::type_scale::UI.0))
                            .line_height(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if critical { t.err } else { t.fg })
                            .child(SharedString::from(if n.summary.is_empty() { n.app_name.clone() } else { n.summary.clone() })),
                    )
                    .child(age),
            );
        if !n.body.is_empty() {
            el = el.child(
                div()
                    .font_family(t.font_sans.clone())
                    .text_size(px(12.))
                    .line_height(px(12. * 1.4))
                    .text_color(t.fg_muted)
                    .line_clamp(3)
                    .text_ellipsis()
                    .child(SharedString::from(n.body.clone())),
            );
        }
        if let Some(p) = n.progress {
            el = el.child(div().mt(px(2.)).child(progress(f32::from(p) / 100.0, metrics::PROGRESS_MID, cx)));
        }
        let mut buttons: Vec<Stateful<Div>> = Vec::new();
        if let Some(placeholder) = n.reply_placeholder.clone() {
            buttons.push(
                button_small(
                    ElementId::from(SharedString::from(format!("nc-{id}-reply"))),
                    "Reply",
                    ButtonKind::Secondary,
                    cx,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.begin_reply(id, &placeholder, window, cx);
                })),
            );
        }
        let action_buttons: Vec<_> = n
            .button_actions()
            .enumerate()
            .map(|(ix, a)| {
                let key = a.key.clone();
                button_small(
                    ElementId::from(SharedString::from(format!("nc-{id}-action-{ix}"))),
                    a.label.clone(),
                    if ix == 0 && n.reply_placeholder.is_none() { ButtonKind::Secondary } else { ButtonKind::Ghost },
                    cx,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.invoke(id, &key, cx);
                }))
            })
            .collect();
        buttons.extend(action_buttons);
        if !buttons.is_empty() {
            el = el.child(div().flex().gap(px(6.)).mt(px(6.)).children(buttons));
        }
        if self.state.reply_for == Some(id) {
            // Clicks inside the field must not reach the item (that would dismiss it).
            el = el.child(
                div()
                    .id(ElementId::from(("nc-reply", id)))
                    .mt(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_default()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(field(FieldState::Focus, cx).flex_1().min_w_0().child(div().flex_1().child(self.state.reply.clone())))
                    .child(
                        button_small(
                            ElementId::from(SharedString::from(format!("nc-{id}-send"))),
                            "Send",
                            ButtonKind::Primary,
                            cx,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.send_reply(cx);
                        })),
                    ),
            );
        }
        let n = n.clone();
        el.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            // A row that is fading out is already gone.
            if alive {
                this.activate(&n, cx)
            }
        }))
    }

    /// The app's own colour icon (installed app / icon-theme `app_icon`), else the stroke
    /// glyph guessed from the app name. Both sit in the same box so titles line up.
    fn classic_group_icon(&self, group: &Group, cx: &mut Context<Self>) -> gpui::AnyElement {
        let muted = theme(cx).fg_muted;
        let glyph = group.items.first().map_or(Icon::Chat, group_icon);
        let fallback = move || icon(glyph, GROUP_GLYPH).text_color(muted).into_any_element();
        let apps = self.ctx.services.apps.state.read(cx).apps.clone();
        let path = group.items.iter().find_map(|n| app_icon_path(&apps, n));
        let inner = match path {
            Some(path) => ashd_ui::theme_icon(path, GROUP_ICON).with_fallback(fallback).into_any_element(),
            None => fallback(),
        };
        div().size(px(GROUP_ICON)).flex_none().flex().items_center().justify_center().child(inner).into_any_element()
    }

    fn classic_group(&self, ix: usize, group: &Group, last: bool, fades: &std::collections::HashMap<u32, (f32, bool)>, now: chrono::DateTime<Local>, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let ids: Vec<u32> = group.items.iter().map(|n| n.id).collect();
        let title = group.title().to_string();
        let header = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(4.))
            .pb(px(6.))
            .child(self.classic_group_icon(group, cx))
            .child(caps(&title, 10.5, t.fg, cx))
            .child(caps(&group.items.len().to_string(), 10., t.fg_muted, cx))
            .child(div().flex_1())
            .child(
                div()
                    .id(ElementId::from(("nc-clear-group", ix as u32)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(20.))
                    .rounded(t.radius_control)
                    .cursor_pointer()
                    .child(hover_wash(t.surface_2, None, t.radius_control))
                    .child(icon(Icon::Trash, 13.).text_color(t.fg_muted))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.clear_group(&ids, cx))),
            );
        let mut col = div().flex().flex_col().gap(px(2.)).py(px(12.)).child(header);
        if !last {
            col = col.border_b_1().border_color(t.line);
        }
        for (i, n) in group.items.iter().enumerate() {
            let (fade, alive) = fades.get(&n.id).copied().unwrap_or((1.0, true));
            // The rows below glide up when this one is gone.
            col = col.child(flip(ElementId::from(("nc-flip", n.id)), self.classic_item(n, i == 0, fade, alive, now, cx)));
        }
        col
    }
}

impl NotificationCenterPanel {
    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.keep_keyboard(window, cx);
        let t = theme(cx).clone();
        let st = self.ctx.services.notifications.state.read(cx).clone();
        let dnd = st.dnd;
        let tick = Instant::now();
        self.state.items.sync(tick, st.notifications.iter().map(|n| (n.id, n.clone())));
        if self.state.items.is_animating(tick) || self.state.schedule_view.is_animating(tick) {
            window.request_animation_frame();
        }
        // Present and still-leaving rows (the latter fade out in place).
        let shown: Vec<_> = self.state.items.entries(tick).to_vec();
        let fades: std::collections::HashMap<u32, (f32, bool)> =
            shown.iter().map(|e| (e.key, (e.presence.value(tick), e.is_present()))).collect();
        let displayed: Vec<Notification> = shown.iter().map(|e| e.value.clone()).collect();
        let groups = group_by_app(&displayed);
        // (only asked for by a toast's "Reply", which these toasts do not have)
        self.state.reveal_note = None;
        let empty = st.notifications.is_empty() && displayed.is_empty();
        let now = Local::now();

        // ── placement: bottom = bar_h + POPUP_GAP, right edge on the bell ──
        let anchor = self.ctx.shell.modal_anchor(Self::ID, cx);
        let display = self.ctx.shell.modal_display(cx).map(|d| d.size());
        let output_w: f32 = display.map(|s| s.width.into()).unwrap_or(1920.0);
        let output_h: f32 = display.map(|s| s.height.into()).unwrap_or(1080.0);
        let margin = if t.layout == LayoutVariant::Floating { f32::from(t.gap) } else { 0.0 };
        let bottom = f32::from(t.bar_h) + margin + metrics::classic::POPUP_GAP;
        let width = metrics::classic::NOTIFICATION_CENTER_W;
        let right_edge = anchor
            .map(|a| f32::from(a.origin.x) + f32::from(a.size.width))
            .unwrap_or(margin + metrics::classic::STATUS_W - 90.0);
        let left = (right_edge - width).min(output_w - width - margin).max(margin);
        let max_h = (output_h - bottom - TOP_GAP - margin).max(200.0);

        let list = if empty {
            let (ic, hint) = if dnd {
                (Icon::Pause, "Do not disturb is on — new notifications arrive silently.")
            } else {
                (Icon::Check, "Nothing new. Notifications from your apps show up here.")
            };
            div()
                .h(px(EMPTY_H))
                .flex_none()
                .child(ashd_ui::empty_state(ic, "All caught up", hint, Vec::new(), cx))
                .into_any_element()
        } else {
            let count = groups.len();
            let mut col = div().px(px(16.)).pb(px(4.)).flex().flex_col();
            for (ix, g) in groups.iter().enumerate() {
                col = col.child(flip(SharedString::from(format!("nc-group-{}", g.title())), self.classic_group(ix, g, ix + 1 == count, &fades, now, cx)));
            }
            div().id("nc-list").min_h(px(0.)).overflow_y_scroll().track_scroll(&self.state.scroll).child(col).into_any_element()
        };

        let panel = ashd_ui::overlay_panel(cx)
            .occlude()
            .track_focus(&self.state.focus)
            .key_context("NotificationCenter")
            .absolute()
            .left(px(left))
            .bottom(px(bottom))
            .w(px(width))
            .max_h(px(max_h))
            .flex()
            .flex_col()
            .overflow_hidden()
            .text_color(t.fg)
            .child(
                div()
                    .flex_none()
                    .px(px(16.))
                    .pt(px(16.))
                    .pb(px(if empty { 0. } else { 4. }))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(self.classic_header(empty, cx))
                    .child(self.dnd_row(dnd, cx)),
            )
            .child(list);
        div().size_full().relative().child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_words_under_do_not_disturb() {
        let mut st = NotificationsState::default();
        assert_eq!(dnd_line(&st), "off · click to schedule");
        st.dnd = true;
        assert_eq!(dnd_line(&st), "on · until turned off");
        st.schedule = Schedule { enabled: true, days: Days::ALL, ..Schedule::default() };
        st.dnd_until = Some(Tod::new(8, 0));
        assert_eq!(dnd_line(&st), "on until 08:00");
        (st.dnd, st.dnd_until) = (false, None);
        assert_eq!(dnd_line(&st), "scheduled 23:00 – 08:00");
        st.schedule.days = Days::WEEKDAYS;
        assert_eq!(dnd_line(&st), "scheduled 23:00 – 08:00 · Mon–Fri");
        st.schedule.days = Days::NONE;
        assert_eq!(dnd_line(&st), "scheduled on no day");
    }
}
