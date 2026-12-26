//! The session menu before Lumen (det-09, det-13): 260 px, growing up from the bar's session button
//! over the 60 % dim. `user@host` and the uptime, Lock, Suspend, Log out, a separator, Reboot, Shut
//! down with their letters. What counts down takes the place of the whole menu
//! ([`PowerCountdown`](ashd_panel_quick_settings::power::PowerCountdown)). State, keys and actions
//! are the panel's own.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, Context, Div, ElementId, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px, relative,
};
use ashd_panel_quick_settings::{classic::identity, power::HOLD_MS};
use ashd_shell_core::Panel as _;
use ashd_tokens::{LayoutVariant, metrics::{self, classic::POPUP_GAP}};
use ashd_ui::{hline, icon, label, select_plate, theme};

use crate::{Item, SessionPanel, refused};

/// Menu width (det-13).
const MENU_W: f32 = 260.0;

impl SessionPanel {
    fn classic_row(&self, ix: usize, item: Item, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = theme(cx).clone();
        let selected = self.state.selected == ix;
        let off = refused(item, self.ctx.services.logind.state.read(cx));
        let danger = item == Item::PowerOff;
        let ink = if danger { t.err } else { t.fg };
        let icon_ink = if danger { t.err } else if selected { t.fg } else { t.fg_muted };
        let kind = item.power_kind().filter(|_| !off);
        let countdown = self.state.countdown.clone();
        let held = kind.and_then(|k| countdown.read(cx).holding().filter(|(hk, _)| *hk == k));
        let mut row = div()
            .id(ElementId::from(("session-item", ix as u32)))
            .relative()
            .h(px(36.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .border_l_2()
            .border_color(gpui::transparent_black())
            .text_color(ink)
            .when(off, |d| d.opacity(0.4))
            .when(!off, |d| d.cursor_pointer())
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered && this.state.selected != ix {
                    this.state.selected = ix;
                    cx.notify();
                }
            }))
            .child(select_plate(
                gpui::ElementId::NamedInteger("session-plate".into(), ix as u64),
                selected,
                t.surface_2,
                Some(t.accent),
            ))
            .child(icon(item.icon(), 15.).text_color(icon_ink))
            .child(
                div()
                    .flex_1()
                    .font_family(t.font_sans.clone())
                    .text_size(px(metrics::type_scale::BODY.0))
                    .child(item.title()),
            )
            .child(kbd(item.accelerator(), cx));
        if let Some((_, gen_)) = held {
            row = row.child(
                div().absolute().left_0().bottom_0().h(px(2.)).bg(if danger { t.err } else { t.accent }).with_animation(
                    SharedString::from(format!("session-hold-{gen_}")),
                    Animation::new(Duration::from_millis(HOLD_MS)),
                    |el, d| el.w(relative(d)),
                ),
            );
        }
        match kind {
            Some(kind) => {
                let (down, up, up_out, click) = (countdown.clone(), countdown.clone(), countdown.clone(), countdown);
                row.on_mouse_down(MouseButton::Left, move |_, _, cx| down.update(cx, |c, cx| c.press(kind, cx)))
                    .on_mouse_up(MouseButton::Left, move |_, _, cx| up.update(cx, |c, cx| c.release(cx)))
                    .on_mouse_up_out(MouseButton::Left, move |_, _, cx| up_out.update(cx, |c, cx| c.release(cx)))
                    .on_click(move |_, _, cx| click.update(cx, |c, cx| c.click(kind, cx)))
            }
            None => row.on_click(cx.listener(move |this, _, _, cx| this.activate(item, cx))),
        }
    }

    pub(crate) fn render_classic(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let sysinfo_uptime = self.ctx.services.sysinfo.state.read(cx).uptime;
        let up = if sysinfo_uptime > Duration::ZERO { Some(sysinfo_uptime) } else { self.state.uptime_fallback };

        // Grows up from the bar: right edge on the button's right edge, bottom above the bar.
        let anchor = self.ctx.shell.modal_anchor(Self::ID, cx);
        let output_w: f32 = self.ctx.shell.modal_display(cx).map(|d| d.size().width.into()).unwrap_or(1920.0);
        let margin = if t.layout == LayoutVariant::Floating { f32::from(t.gap) } else { 0.0 };
        let bottom = f32::from(t.bar_h) + margin + POPUP_GAP;
        let right_edge = anchor.map(|a| f32::from(a.origin.x + a.size.width)).unwrap_or(output_w - 16.0 - margin);
        let left = (right_edge - MENU_W).clamp(margin, (output_w - MENU_W - margin).max(margin));

        let countdown = self.state.countdown.clone();
        let body = if countdown.read(cx).active() {
            div().p(px(12.)).child(countdown)
        } else {
            let items = self.items(cx);
            let mut col = div().p(px(4.)).flex().flex_col().child(
                div()
                    .px(px(12.))
                    .pt(px(8.))
                    .pb(px(6.))
                    .flex()
                    .justify_between()
                    .child(label(identity::label(&self.state.identity), cx))
                    .child(label(up.map(identity::uptime).unwrap_or_default(), cx)),
            );
            for (ix, item) in items.iter().copied().enumerate() {
                if item == Item::Reboot {
                    col = col.child(div().py(px(4.)).child(hline(cx)));
                }
                col = col.child(self.classic_row(ix, item, cx));
            }
            col
        };

        let panel = ashd_ui::overlay_panel(cx)
            .occlude()
            .track_focus(&self.state.focus)
            .key_context("SessionMenu")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.on_key(ev, window, cx)))
            .absolute()
            .left(px(left))
            .bottom(px(bottom))
            .w(px(MENU_W))
            .text_color(t.fg)
            .child(body);
        div().size_full().relative().child(panel)
    }
}

/// kbd chip (det-13): 20 high, mono 10.5, 1 px line border with a 2 px bottom border.
fn kbd(text: &'static str, cx: &gpui::App) -> Div {
    let t = theme(cx);
    div()
        .h(px(20.))
        .min_w(px(20.))
        .px(px(6.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .border_1()
        .border_b_2()
        .border_color(t.line)
        .rounded(t.radius_control)
        .font_family(t.font_mono.clone())
        .text_size(px(10.5))
        .text_color(t.fg)
        .child(text)
}
