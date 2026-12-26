//! Quick settings before Lumen (det-06, det-12, det-13): one page, growing up from the status bar.
//!
//! Top to bottom: battery card and power mode (laptops), "Stay awake", the tile grid with the
//! section a tile unfolds under it, output volume, brightness, input volume, the audio-output list,
//! the theme row and the footer (avatar, `user@host`, uptime, Lock / Reboot / Shut down). Reboot
//! and Shut down turn the footer into the in-place countdown. A click on the battery card shows the
//! Battery view in the place of all that.
//!
//! State and services are the panel's own: the unfolded section is its [`Page`], so that opening
//! and leaving one scans, samples and searches as in Lumen. [`ClassicState`] has what only this
//! face needs.

use std::time::{Duration, Instant};

use gpui::{
    App, AppContext as _, Context, Div, ElementId, Entity, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::*, px,
};
use ashd_ipc::Request;
use ashd_shell_core::{Panel as _, PanelContext};
use ashd_svc_audio::{Device, Target};
use ashd_tokens::{LayoutVariant, metrics::{self, classic::{POPUP_GAP, QUICK_SETTINGS_W}}, motion};
use ashd_ui::{
    Icon, Look, anim, follow, hover_wash, icon, label, mix, presence::{Presence, Timing}, state_layer, theme,
};

use super::{
    identity,
    power::{power_button, session_button},
    themes,
};
use crate::{
    Page, QuickSettingsPanel, effective,
    identity::{Identity, read_proc_uptime},
    percent,
    power::{PowerCountdown, PowerKind},
};

/// What only the Classic face remembers.
pub(crate) struct ClassicState {
    lock_focus: FocusHandle,
    reboot_focus: FocusHandle,
    off_focus: FocusHandle,
    identity: Identity,
    /// `/proc/uptime`, used while the sysinfo service has not sampled yet.
    uptime: Option<Duration>,
    /// Night light settings unfolded, and how far (`fold`).
    pub night_open: bool,
    pub night_view: Option<Presence>,
    /// The section that was just closed and is folding away (it keeps being built).
    pub closing: Option<Page>,
    /// How far the section has unfolded.
    pub view: Option<Presence>,
    /// Sparkline scale, latched per view.
    pub scale: Option<f32>,
    /// How far the details of the open Bluetooth device have unfolded.
    pub bt_view: Option<Presence>,
    /// The Battery view replaces the main view.
    pub battery: bool,
    countdown: Entity<PowerCountdown>,
}

impl ClassicState {
    pub(crate) fn new(ctx: &PanelContext, cx: &mut Context<QuickSettingsPanel>) -> Self {
        let countdown = cx.new(|cx| PowerCountdown::wide(ctx.clone(), cx));
        // It hears of every window; only while it runs does the panel show it.
        let mut was = false;
        cx.observe(&countdown, move |_, c, cx| {
            let c = c.read(cx);
            let now = c.active() || c.holding().is_some();
            if now || was {
                cx.notify();
            }
            was = now;
        })
        .detach();
        Self {
            lock_focus: cx.focus_handle().tab_stop(true),
            reboot_focus: cx.focus_handle().tab_stop(true),
            off_focus: cx.focus_handle().tab_stop(true),
            identity: Identity::current(),
            uptime: None,
            night_open: false,
            night_view: None,
            closing: None,
            view: None,
            scale: None,
            bt_view: None,
            battery: false,
            countdown,
        }
    }

    /// The panel goes from page `from` to page `to`: a section that closes folds away; one that
    /// replaces another unfolds from nothing (the old one is gone at once).
    pub(crate) fn page_changed(&mut self, from: Page, to: Page) {
        let section = |p: Page| matches!(p, Page::Ethernet | Page::Wifi | Page::Bluetooth).then_some(p);
        let now = Instant::now();
        match (section(from), section(to)) {
            (Some(p), None) => {
                self.closing = Some(p);
                fold::set(&mut self.view, false, now);
            }
            (prev, Some(s)) if prev != Some(s) => {
                // Opened again while it was still folding away: turn around from there.
                if !(prev.is_none() && self.closing == Some(s) && self.view.is_some()) {
                    self.view = None;
                }
                self.closing = None;
                fold::set(&mut self.view, true, now);
            }
            _ => {}
        }
        self.scale = None;
        self.bt_view = None;
    }
}

fn volume_icon(volume: f32, muted: bool) -> Icon {
    if muted {
        Icon::VolumeMute
    } else if volume <= 0.001 {
        Icon::Volume0
    } else if volume < 0.5 {
        Icon::Volume1
    } else {
        Icon::Volume
    }
}

/// A section that unfolds when it opens and folds when it closes: 140 ms out-expo in,
/// 100 ms out-quad out, like the rest of the popup's motion.
pub(crate) mod fold {
    use std::time::Instant;

    use ashd_ui::{
        anim::{EASE_OUT_EXPO, EASE_OUT_QUAD},
        presence::{Presence, Timing},
    };

    use ashd_tokens::motion;

    /// The section was opened / closed now.
    pub(crate) fn set(view: &mut Option<Presence>, open: bool, now: Instant) {
        let p = view.get_or_insert_with(|| {
            let (enter, exit) = (
                Timing::new(motion::timing::PAGE, EASE_OUT_EXPO),
                Timing::new(motion::timing::ITEM_OUT, EASE_OUT_QUAD),
            );
            // Never animated before: it was either absent, or (closing) fully there.
            if open { Presence::absent(enter, exit, now) } else { Presence::present(enter, exit, now) }
        });
        p.set_present(open, now);
    }

    /// Still on screen: open, or on its way out.
    pub(crate) fn alive(open: bool, view: &Option<Presence>, now: Instant) -> bool {
        open || view.is_some_and(|v| !v.is_gone(now))
    }

    /// (height progress, fade) of a section; fully unfolded when it never animated.
    pub(crate) fn progress(view: &Option<Presence>, now: Instant) -> (f32, f32) {
        view.map_or((1.0, 1.0), |v| (v.movement(now), v.value(now)))
    }

    pub(crate) fn animating(view: &Option<Presence>, now: Instant) -> bool {
        view.is_some_and(|v| v.is_animating(now))
    }
}

/// What sits at the right end of a tile's content row, built with the tile's current text
/// colour.
pub(crate) type Trailing = Box<dyn FnOnce(gpui::Hsla) -> gpui::AnyElement>;

/// The glyph of a tile that opens a section (LT-Desktop tile: a 13 px chevron at 75 %),
/// pointing down while the section is open.
pub(crate) fn chevron_glyph(open: bool, fg: gpui::Hsla) -> gpui::AnyElement {
    icon(if open { Icon::ChevronDown } else { Icon::ChevronRight }, 13.).text_color(fg).opacity(0.75).into_any_element()
}

/// [`tile`]'s trailing chevron.
pub(crate) fn chevron(open: bool) -> Option<Trailing> {
    Some(Box::new(move |fg| chevron_glyph(open, fg)))
}

/// A tile of the 2-column grid (54 high; on = accent fill with on-accent text). Flipping
/// `on` cross-fades fill, border and text (120 ms). `trailing` (the chevron of a tile that
/// opens a section) is part of the tile's content row: anything appended to the tile itself
/// is laid out *under* that full-size row, outside the tile (the stray chevron on its own
/// line under the Wi-Fi tile).
pub(crate) fn tile(id: impl Into<ElementId>, ic: Icon, title: &str, sub: &str, on: bool, trailing: Option<Trailing>, cx: &App) -> Stateful<Div> {
    let t = theme(cx).clone();
    let (s2, accent, on_accent, line, fg_off) = (t.surface_2, t.accent, t.on_accent, t.line, t.fg);
    let clear = gpui::transparent_black();
    let (font_sans, font_mono) = (t.font_sans.clone(), t.font_mono.clone());
    let (title, sub) = (SharedString::from(title.to_string()), SharedString::from(sub.to_string()));
    let content = follow(
        "tile-content",
        if on { 1.0 } else { 0.0 },
        Timing::new(motion::timing::SWAP, anim::EASE_STANDARD),
        move |p| {
            let fg = mix(fg_off, on_accent, p);
            div()
                .size_full()
                .pl(px(12.))
                .pr(px(10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .text_color(fg)
                .child(icon(ic, 16.).text_color(fg))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .font_family(font_sans)
                                .text_size(px(metrics::type_scale::UI.0))
                                .font_weight(FontWeight::MEDIUM)
                                .child(title),
                        )
                        .child(div().truncate().font_family(font_mono).text_size(px(10.5)).opacity(0.8).child(sub)),
                )
                .when_some(trailing, |d, build| d.child(build(fg)))
        },
    )
    .fade();
    div()
        .id(id)
        .h(px(54.))
        .border_1()
        .border_color(clear)
        .rounded(t.radius_control)
        .cursor_pointer()
        .child(state_layer("tile-fx", on, Look::new(clear, line), Look::new(accent, accent), t.radius_control))
        .child(hover_wash(s2, None, t.radius_control))
        .child(content)
}

/// One radio row of the audio-output list (30 high, accent border when selected).
fn radio_row(ix: usize, device: &Device, cx: &App) -> Stateful<Div> {
    let t = theme(cx).clone();
    let selected = device.is_default;
    let s2 = t.surface_2;
    div()
        .id(ElementId::from(("sink", ix as u32)))
        .h(px(metrics::ROW_H))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(10.))
        .border_1()
        .border_color(gpui::transparent_black())
        .rounded(t.radius_control)
        .cursor_pointer()
        .child(state_layer(
            "sink-fx",
            selected,
            Look::new(gpui::transparent_black(), gpui::transparent_black()),
            Look::new(gpui::transparent_black(), t.accent),
            t.radius_control,
        ))
        .when(!selected, |d| d.child(hover_wash(s2, None, t.radius_control)))
        .child(
            div()
                .size(px(12.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(if selected { t.accent } else { t.fg_muted })
                .when(selected, |d| d.child(div().size(px(6.)).rounded_full().bg(t.accent))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(t.font_sans.clone())
                .text_size(px(metrics::type_scale::UI.0))
                .text_color(t.fg)
                .child(SharedString::from(device.description.clone())),
        )
        .when_some(device.port.clone(), |d, port| d.child(label(port, cx).text_size(px(10.))))
}

impl QuickSettingsPanel {
    /// The panel opened in this face.
    pub(crate) fn classic_open(&mut self, cx: &mut Context<Self>) {
        self.classic.identity = Identity::current();
        // The uptime fallback is read off the main thread.
        let task = cx.background_executor().spawn(async { read_proc_uptime() });
        cx.spawn(async move |this, cx| {
            let up = task.await;
            this.update(cx, |this, cx| {
                this.classic.uptime = up;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Back to the page the next opening starts with.
    pub(crate) fn classic_close(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.classic;
        c.countdown.update(cx, |c, cx| {
            if c.active() || c.holding().is_some() {
                c.reset(cx);
            }
        });
        (c.night_open, c.night_view) = (false, None);
        (c.closing, c.view, c.bt_view, c.scale) = (None, None, None, None);
        c.battery = false;
    }

    /// Unfold a section, fold the one that is open.
    pub(crate) fn toggle_section(&mut self, s: Page, cx: &mut Context<Self>) {
        let to = if self.state.page == s { Page::Main } else { s };
        self.enter(to, cx);
    }

    /// Lock is one click and never asks: the same request as `ashd lock`.
    fn lock(&mut self, cx: &mut Context<Self>) {
        if ashd_svc_logind::fake_power() {
            tracing::warn!(target: "ashd::power", "ASHD_FAKE_POWER: lock requested (nothing is done)");
        } else if let Some(shell) = self.ctx.shell.entity() {
            ashd_shell_core::dispatch(&shell.downgrade(), &Request::Lock, cx);
        }
        self.ctx.shell.close_modal(cx);
    }

    fn slider_row(
        &self,
        id: &'static str,
        ic: Icon,
        value: f32,
        muted: bool,
        on_icon: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        on_change: impl Fn(&mut Self, f32, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = theme(cx).clone();
        let slider_listener = cx.listener(move |this, v: &f32, _, cx| on_change(this, *v, cx));
        let slider = ashd_ui::slider(id, value.min(1.0), slider_listener, window, cx);
        let readout = if muted { "mute".to_string() } else { percent(value) };
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .id(ElementId::from((id, 1u32)))
                    .flex_none()
                    .cursor_pointer()
                    .child(icon(ic, 15.).text_color(if muted { t.fg_muted } else { t.fg }))
                    .on_click(cx.listener(move |this, _, _, cx| on_icon(this, cx))),
            )
            .child(div().flex_1().when(muted, |d| d.opacity(0.5)).child(slider))
            .child(
                div()
                    .w(px(30.))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .font_family(t.font_mono.clone())
                    .text_size(px(11.5))
                    .text_color(if muted { t.fg_muted } else { t.fg })
                    .child(readout),
            )
    }

    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let audio = self.ctx.services.audio.state.read(cx).clone();
        let dnd = self.ctx.services.notifications.state.read(cx).dnd;
        let logind = self.ctx.services.logind.state.read(cx).clone();
        let sysinfo_uptime = self.ctx.services.sysinfo.state.read(cx).uptime;
        let current_theme = ashd_ui::current_theme_name(cx);

        // The sections fold / unfold on the clock: frames only while one moves.
        let now = Instant::now();
        if fold::animating(&self.classic.night_view, now) || fold::animating(&self.classic.view, now) || fold::animating(&self.classic.bt_view, now) {
            window.request_animation_frame();
        }

        // ── placement: bottom = bar_h + POPUP_GAP, left from the anchor ──
        let anchor = self.ctx.shell.modal_anchor(Self::ID, cx);
        let output_w: f32 = self.ctx.shell.modal_display(cx).map(|d| d.size().width.into()).unwrap_or(1920.0);
        let margin = if t.layout == LayoutVariant::Floating { f32::from(t.gap) } else { 0.0 };
        let bottom = f32::from(t.bar_h) + margin + POPUP_GAP;
        let left = anchor.map(|a| f32::from(a.origin.x)).unwrap_or(margin);
        let left = left.min(output_w - QUICK_SETTINGS_W - margin).max(margin);

        // ── Battery view: replaces everything below (back returns to the main view) ──
        let battery_view = if self.classic.battery { self.classic_battery_view(cx) } else { None };
        if let Some(view) = battery_view {
            let panel = ashd_ui::overlay_panel(cx)
                .occlude()
                .track_focus(&self.state.focus)
                .key_context("QuickSettings")
                // Escape: `QuickSettingsPanel::on_escape`
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                    if ev.keystroke.key == "backspace" {
                        cx.stop_propagation();
                        this.open_battery_view(false, cx);
                    }
                }))
                .absolute()
                .left(px(left))
                .bottom(px(bottom))
                .w(px(QUICK_SETTINGS_W))
                .text_color(t.fg)
                .child(div().p(px(14.)).child(view));
            return div().size_full().relative().child(panel);
        }

        // ── tiles ──
        let mut tiles = div().grid().grid_cols(2).gap(px(6.)).child(
            tile("tile-dnd", Icon::Pause, "Do not disturb", if dnd { "on" } else { "off" }, dnd, None, cx).on_click({
                let notifications = self.ctx.services.notifications.handle.clone();
                move |_, _, _| notifications.set_dnd(!dnd)
            }),
        );
        if let Some(night) = self.night_light_tile(cx) {
            tiles = tiles.child(night);
        }
        // Network (+ Wi-Fi) and Bluetooth tiles come from their services (network.rs, bluetooth.rs).
        for t in self.network_tiles(cx) {
            tiles = tiles.child(t);
        }
        if let Some(bt) = self.bluetooth_tile(cx) {
            tiles = tiles.child(bt);
        }

        // ── audio ──
        let mut card = div().p(px(14.)).flex().flex_col().gap(px(12.));
        // laptops: the battery card and the power mode first (LT-Desktop main view); a
        // machine without a battery shows neither
        if let Some(battery) = self.battery_card(cx) {
            card = card.child(battery);
            if let Some(profiles) = self.profile_block("qs-profile", cx) {
                card = card.child(profiles);
            }
        }
        // not in 08ac11d: "Stay awake" (awake.rs), here so that nothing below it moves
        card = card.child(self.classic_awake_row(cx));
        card = card.child(tiles);
        if let Some(banner) = self.classic_apply_banner(window, cx) {
            card = card.child(banner);
        }
        if let Some(section) = self.connectivity_section(window, cx) {
            card = card.child(section);
        }
        if let Some(section) = self.night_light_section(window, cx) {
            card = card.child(section);
        }
        // Brightness rows go right after the output volume (det-06); without a sink they
        // follow the audio block.
        let mut brightness = Some(self.classic_brightness_rows(window, cx));
        if audio.available {
            if let Some(sink) = audio.default_sink() {
                let v = effective(sink.volume, self.state.pending_sink);
                let row = self.slider_row(
                    "qs-volume",
                    volume_icon(v, sink.muted),
                    v,
                    sink.muted,
                    |this, _| this.ctx.services.audio.handle.toggle_mute(Target::DefaultSink),
                    |this, v, cx| this.set_volume(false, v, cx),
                    window,
                    cx,
                );
                card = card.child(row);
                if let Some(rows) = brightness.take() {
                    card = card.children(rows);
                }
            }
            if let Some(src) = audio.default_source() {
                let v = effective(src.volume, self.state.pending_source);
                let row = self.slider_row(
                    "qs-input",
                    if src.muted { Icon::MicOff } else { Icon::Mic },
                    v,
                    src.muted,
                    |this, _| this.ctx.services.audio.handle.toggle_mute(Target::DefaultSource),
                    |this, v, cx| this.set_volume(true, v, cx),
                    window,
                    cx,
                );
                card = card.child(row);
            }
            if !audio.sinks.is_empty() {
                let rows = audio.sinks.iter().enumerate().map(|(ix, d)| {
                    let name = d.name.clone();
                    radio_row(ix, d, cx).on_click(cx.listener(move |this, _, _, _| {
                        this.ctx.services.audio.handle.set_default(Target::Sink(name.clone()));
                    }))
                });
                card = card.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(label("audio output", cx))
                        .children(rows),
                );
            }
        } else {
            card = card.child(
                div()
                    .h(px(metrics::ROW_H))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon(Icon::VolumeMute, 15.).text_color(t.fg_muted))
                    .child(label("audio unavailable · no pulse server", cx)),
            );
        }

        if let Some(rows) = brightness.take() {
            card = card.children(rows);
        }

        // ── theme row ──
        let shell = self.ctx.shell.clone();
        card = card.child(themes::theme_row(
            current_theme,
            crate::themes::select,
            move |cx| themes::open_switcher(&shell, cx),
            cx,
        ));

        // ── footer: identity + session buttons, or the countdown ──
        let countdown = self.classic.countdown.clone();
        let footer = if countdown.read(cx).active() {
            div().child(countdown.clone())
        } else {
            let up = if sysinfo_uptime > Duration::ZERO { Some(sysinfo_uptime) } else { self.classic.uptime };
            let id = &self.classic.identity;
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .size(px(28.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(t.accent)
                        .rounded(t.radius_control)
                        .text_color(t.accent)
                        .font_family(t.font_mono.clone())
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(identity::initial(id)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .truncate()
                                .font_family(t.font_sans.clone())
                                .text_size(px(metrics::type_scale::UI.0))
                                .text_color(t.fg)
                                .child(identity::label(id)),
                        )
                        .child(label(up.map(identity::uptime).unwrap_or_default(), cx).text_size(px(10.))),
                )
                .child(
                    session_button("qs-lock", Icon::Lock, None, false, Some(&self.classic.lock_focus), cx)
                        .on_click(cx.listener(|this, _, _, cx| this.lock(cx)))
                        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                            if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                                this.lock(cx);
                            }
                        })),
                )
                .child(power_button(
                    "qs-reboot",
                    PowerKind::Reboot,
                    logind.available && !logind.can_reboot,
                    Some(&self.classic.reboot_focus),
                    &countdown,
                    cx,
                ))
                .child(power_button(
                    "qs-off",
                    PowerKind::PowerOff,
                    logind.available && !logind.can_power_off,
                    Some(&self.classic.off_focus),
                    &countdown,
                    cx,
                ))
        };
        card = card.child(
            div().pt(px(12.)).border_t_1().border_color(t.line).child(footer),
        );

        // Never taller than the screen: the panel stops `POPUP_GAP` under the top edge and
        // its content scrolls (the Wi-Fi list keeps the wheel while it has more of its own).
        // The card is laid out at its natural height inside the scroll box; a flex column
        // squeezed into less room shrinks its rows and draws them over each other instead.
        // The modal surface covers the whole output: its viewport is the screen.
        let output_h = f32::from(window.viewport_size().height);
        let max_h = (output_h - bottom - margin - POPUP_GAP).max(200.0);
        let panel = ashd_ui::overlay_panel(cx)
            .occlude()
            .track_focus(&self.state.focus)
            .key_context("QuickSettings")
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "tab" {
                    if ev.keystroke.modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                }
            }))
            .absolute()
            .left(px(left))
            .bottom(px(bottom))
            .w(px(QUICK_SETTINGS_W))
            .max_h(px(max_h))
            .flex()
            .flex_col()
            .text_color(t.fg)
            .child(div().id("qs-scroll").min_h(px(0.)).overflow_y_scroll().flex().flex_col().child(card.flex_none()));
        div().size_full().relative().child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_icons_follow_level_and_mute() {
        assert_eq!(volume_icon(0.9, true), Icon::VolumeMute);
        assert_eq!(volume_icon(0.0, false), Icon::Volume0);
        assert_eq!(volume_icon(0.3, false), Icon::Volume1);
        assert_eq!(volume_icon(0.62, false), Icon::Volume);
    }
}
