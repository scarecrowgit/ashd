//! The Wi-Fi list of the quick-settings panel (det-06, LT-Desktop Wi-Fi view): one row per
//! network (the service merges access points of one network and leaves hidden ones out),
//! the connected one first. A row is signal bars | name | state | lock, each in its own
//! column, so a long name ends in an ellipsis and never moves the right-hand columns; an
//! inline masked password field opens under the row being connected. At most
//! [`MAX_ROWS`] rows are visible: the list scrolls inside that height, with a scrollbar
//! thumb while there is more. Needs NetworkManager (the service only reports Wi-Fi then).

use gpui::{
    Focusable as _,
    ClickEvent, Context, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, ScrollEvent, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::*, px,
};
use ashd_svc_network::{AccessPoint, WifiState};
use ashd_tokens::metrics;
use ashd_ui::{Icon, TextInput, TextInputEvent, hover_wash, icon, label, theme};

use crate::{
    QuickSettingsPanel,
    network::{Tone, caps, card_with, field, tiny_icon_button, tone_color},
};

/// Bar heights of the signal meter (px).
const BAR_H: [f32; 4] = [4., 7., 10., 13.];
/// Row of the LT-Desktop Wi-Fi view: 38 high, 10 px side padding, 10 px between columns.
pub(crate) const ROW_H: f32 = 38.0;
const ROW_PAD_X: f32 = 10.0;
const COL_GAP: f32 = 10.0;
/// Columns: the 4-bar meter (4 × 3 px + 3 × 2 px), the state ("CONNECTING" is 10 characters
/// of 10 px mono ≈ 60 px, plus slack for wider mono faces), the lock.
const BARS_W: f32 = 18.0;
const TAG_W: f32 = 66.0;
// "CONNECTING" at 10 px mono (0.6 em per character) fits the state column.
const _: () = assert!(10.0 * 10.0 * 0.6 <= TAG_W);
const LOCK_W: f32 = 12.0;
/// The list shows at most this many rows (the six networks of the LT-Desktop board) and
/// scrolls inside that height.
pub(crate) const MAX_ROWS: usize = 6;
const LIST_PAD_Y: f32 = 4.0;
pub(crate) const LIST_MAX_H: f32 = MAX_ROWS as f32 * ROW_H + 2.0 * LIST_PAD_Y;
/// The password block under a row (field + status line + paddings), for the scrollbar
/// before the first layout has measured it.
const PASSWORD_BLOCK_H: f32 = 74.0;
const THUMB_W: f32 = 2.0;
const THUMB_MIN: f32 = 18.0;
/// Width left for the network name in a row of the panel (panel padding 14 and the card's
/// 1 px border on each side, lib.rs / network.rs `card_with`).
#[cfg(test)]
fn name_w() -> f32 {
    const PANEL_PAD: f32 = 14.0;
    const CARD_BORDER: f32 = 1.0;
    metrics::QUICK_SETTINGS_W - 2.0 * (PANEL_PAD + CARD_BORDER + ROW_PAD_X) - BARS_W - TAG_W - LOCK_W - 3.0 * COL_GAP
}

/// The state column of a row: connected / connecting, else saved (a profile exists) or open.
pub(crate) fn row_tag(ap: &AccessPoint, connecting: bool) -> Option<(&'static str, Tone)> {
    if ap.active {
        Some(("connected", Tone::Accent))
    } else if connecting {
        Some(("connecting", Tone::Accent))
    } else if ap.known {
        Some(("saved", Tone::Muted))
    } else if !ap.secured() {
        Some(("open", Tone::Muted))
    } else {
        None
    }
}

/// The scrollbar thumb `(top, height)` over a viewport of `view` px showing `content` px
/// scrolled by `offset` px; `None` when everything fits.
pub(crate) fn scroll_thumb(view: f32, content: f32, offset: f32) -> Option<(f32, f32)> {
    if content <= view + 0.5 || view <= 0.0 {
        return None;
    }
    let h = (view * view / content).clamp(THUMB_MIN.min(view), view);
    let max = content - view;
    Some(((view - h) * (offset / max).clamp(0.0, 1.0), h))
}

/// Section title: `wi-fi · 5 networks`.
pub(crate) fn wifi_title(w: &WifiState) -> String {
    if !w.enabled {
        return "wi-fi · off".into();
    }
    match w.aps.len() {
        1 => "wi-fi · 1 network".into(),
        n => format!("wi-fi · {n} networks"),
    }
}

/// What a click on a row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowAction {
    Disconnect,
    Connect,
    AskPassword,
}

pub(crate) fn row_action(ap: &AccessPoint) -> RowAction {
    if ap.active {
        RowAction::Disconnect
    } else if ap.known || !ap.secured() {
        RowAction::Connect
    } else {
        RowAction::AskPassword
    }
}

impl QuickSettingsPanel {
    fn pick_network(&mut self, ap: &AccessPoint, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.ctx.services.network.handle.clone();
        match row_action(ap) {
            RowAction::Disconnect => handle.wifi_disconnect(),
            RowAction::Connect => {
                self.state.conn.wifi_pick = None;
                handle.wifi_connect(&ap.ssid, None);
            }
            RowAction::AskPassword => {
                let ssid = ap.ssid.clone();
                let input = cx.new(|cx| {
                    let mut i = TextInput::new("password", cx);
                    i.set_masked(true, cx);
                    i
                });
                let ssid2 = ssid.clone();
                cx.subscribe_in(&input, window, move |this: &mut Self, input, ev: &TextInputEvent, _, cx| match ev {
                    TextInputEvent::Submit => {
                        let secret = input.update(cx, |i, cx| i.take_secret(cx));
                        if !secret.is_empty() {
                            this.ctx.services.network.handle.wifi_connect(&ssid2, Some(secret));
                        }
                        cx.notify();
                    }
                    TextInputEvent::Cancel => {
                        this.state.conn.wifi_pick = None;
                        this.state.conn.wifi_input = None;
                        cx.notify();
                    }
                    _ => {}
                })
                .detach();
                input.focus_handle(cx).focus(window, cx);
                self.state.conn.wifi_pick = Some(ssid);
                self.state.conn.wifi_input = Some(input);
            }
        }
        cx.notify();
    }

    pub(crate) fn wifi_section(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let net = self.ctx.services.network.state.read(cx).clone();
        let w = net.wifi?;
        // Connected to the network the password field was open for: it has done its job.
        if let Some(pick) = self.state.conn.wifi_pick.clone()
            && w.active().is_some_and(|a| a.ssid == pick)
        {
            self.state.conn.wifi_pick = None;
            self.state.conn.wifi_input = None;
        }
        let t = theme(cx).clone();
        let s2 = t.surface_2;

        let toggle = ashd_ui::toggle("wifi-power", w.enabled, {
            let handle = self.ctx.services.network.handle.clone();
            move |on, _, _| handle.wifi_set_enabled(*on)
        }, cx);
        let right: gpui::AnyElement = if w.scanning {
            ashd_ui::spinner("wifi-scan-spin", 12., t.accent).into_any_element()
        } else if w.enabled {
            tiny_icon_button("wifi-scan", Icon::Refresh, t.fg_muted, cx)
                .on_click(cx.listener(|this, _: &ClickEvent, _, _| this.ctx.services.network.handle.wifi_scan()))
                .into_any_element()
        } else {
            div().into_any_element()
        };
        let header_right = div().flex().items_center().gap(px(10.)).child(right).child(toggle);

        let mut body = div().flex().flex_col();
        if !w.enabled {
            body = body.child(div().px(px(10.)).py(px(12.)).child(label("wi-fi is off", cx)));
        } else if w.aps.is_empty() {
            body = body.child(div().px(px(10.)).py(px(12.)).child(label(if w.scanning { "scanning…" } else { "no networks in range" }, cx)));
        }
        if w.enabled && !w.aps.is_empty() {
            // Rows never shrink: the list is a fixed-height scroll box, not a squeeze.
            let mut rows = div().flex().flex_col();
            let mut password_open = false;
            for (ix, ap) in w.aps.iter().enumerate() {
                let picked = self.state.conn.wifi_pick.as_deref() == Some(ap.ssid.as_str());
                let connecting = w.connecting.as_deref() == Some(ap.ssid.as_str());
                let bars = (0..4).fold(div().w(px(BARS_W)).h(px(14.)).flex_none().flex().items_end().gap(px(2.)), |d, i| {
                    d.child(div().w(px(3.)).h(px(BAR_H[i])).bg(if (i as u8) < ap.bars() { t.fg } else { t.line }))
                });
                let tag = row_tag(ap, connecting).map(|(text, tone)| caps(text, tone_color(&t, tone), cx).whitespace_nowrap());
                let ap_c = ap.clone();
                rows = rows.child(
                    div()
                        .id(ElementId::from(("wifi-ap", ix as u32)))
                        .relative()
                        .flex_none()
                        .h(px(ROW_H))
                        .px(px(ROW_PAD_X))
                        .flex()
                        .items_center()
                        .gap(px(COL_GAP))
                        .cursor_pointer()
                        .when(picked || ap.active, |d| d.bg(s2))
                        .when(!picked, |d| d.child(hover_wash(s2, None, t.radius_control)))
                        .child(bars)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_family(t.font_sans.clone())
                                .text_size(px(metrics::type_scale::UI.0))
                                .text_color(t.fg)
                                .child(ap.ssid.clone()),
                        )
                        .child(div().w(px(TAG_W)).flex_none().flex().justify_end().children(tag))
                        .child(
                            div()
                                .w(px(LOCK_W))
                                .flex_none()
                                .flex()
                                .justify_center()
                                .when(ap.secured(), |d| d.child(icon(Icon::Lock, LOCK_W).text_color(t.fg_muted))),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.pick_network(&ap_c, window, cx))),
                );
                if picked && let Some(input) = self.state.conn.wifi_input.clone() {
                    password_open = true;
                    let status: gpui::AnyElement = if connecting {
                        div().text_color(t.fg_muted).child(format!("Connecting to {}…", ap.ssid)).into_any_element()
                    } else if let Some(err) = &w.failed {
                        div().text_color(t.err).child(err.clone()).into_any_element()
                    } else {
                        div().text_color(t.fg_muted).child("Enter the password and press Enter").into_any_element()
                    };
                    let mut f = field(&input, cx);
                    if connecting {
                        f = f.child(ashd_ui::spinner("wifi-pw-spin", 12., t.accent));
                    }
                    rows = rows.child(
                        div()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .px(px(10.))
                            .pt(px(8.))
                            .pb(px(10.))
                            .bg(t.surface_2)
                            .child(f)
                            .child(div().font_family(t.font_sans.clone()).text_size(px(11.5)).child(status)),
                    );
                }
            }

            let scroll = self.state.conn.wifi_scroll.clone();
            let estimate = w.aps.len() as f32 * ROW_H + 2.0 * LIST_PAD_Y + if password_open { PASSWORD_BLOCK_H } else { 0.0 };
            let measured = f32::from(scroll.max_offset().y);
            let view = estimate.min(LIST_MAX_H);
            let content = if measured > 0.0 { view + measured } else { estimate };
            let overflows = content > view + 0.5;
            let thumb = scroll_thumb(view, content, -f32::from(scroll.offset().y));
            let list = div()
                .id("wifi-list")
                .max_h(px(LIST_MAX_H))
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .py(px(LIST_PAD_Y))
                .flex()
                .flex_col()
                .child(rows)
                // The wheel scrolls the list, not the panel around it, while there is more.
                .when(overflows, |d| d.on_scroll(|_: &ScrollEvent, _, cx| cx.stop_propagation()));
            let thumb_color = ashd_ui::alpha(t.fg_muted, 0.55);
            body = body.child(div().relative().child(list).children(thumb.map(|(top, h)| {
                div().absolute().right(px(2.)).top(px(top)).w(px(THUMB_W)).h(px(h)).rounded(px(THUMB_W / 2.0)).bg(thumb_color)
            })));
        }
        let c = card_with(wifi_title(&w), header_right, body, cx);
        Some(div().flex().flex_col().gap(px(6.)).child(c))
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_network::{Security, mock::scenario};

    use super::*;

    #[test]
    fn titles() {
        let s = scenario("wifi").unwrap();
        assert_eq!(wifi_title(s.wifi.as_ref().unwrap()), "wi-fi · 4 networks");
        let off = scenario("nm").unwrap();
        assert_eq!(wifi_title(off.wifi.as_ref().unwrap()), "wi-fi · off");
    }

    #[test]
    fn row_actions() {
        let w = scenario("wifi").unwrap().wifi.unwrap();
        assert_eq!(row_action(&w.aps[0]), RowAction::Disconnect);
        // studio-5G: secured and unknown → password field.
        assert_eq!(row_action(&w.aps[1]), RowAction::AskPassword);
        // cafe-guest: open → connect straight away.
        assert_eq!(w.aps[2].security, Security::Open);
        assert_eq!(row_action(&w.aps[2]), RowAction::Connect);
        let mut known = w.aps[1].clone();
        known.known = true;
        assert_eq!(row_action(&known), RowAction::Connect);
    }

    #[test]
    fn signal_bars_follow_strength() {
        let w = scenario("wifi").unwrap().wifi.unwrap();
        assert_eq!(w.aps.iter().map(|a| a.bars()).collect::<Vec<_>>(), vec![4, 3, 2, 1]);
    }

    #[test]
    fn state_column() {
        let w = scenario("wifi").unwrap().wifi.unwrap();
        let tags: Vec<_> = w.aps.iter().map(|a| row_tag(a, false).map(|t| t.0)).collect();
        assert_eq!(tags, vec![Some("connected"), None, Some("open"), None]);
        assert_eq!(row_tag(&w.aps[1], true), Some(("connecting", Tone::Accent)));
        let mut saved = w.aps[1].clone();
        saved.known = true;
        assert_eq!(row_tag(&saved, false), Some(("saved", Tone::Muted)));
    }

    #[test]
    fn row_columns_leave_the_name_its_room() {
        // The right-hand columns are fixed: the name gets what is left, a long one is cut
        // with an ellipsis there (32 bytes of SSID at 12.5 px are ~200 px).
        assert_eq!(name_w(), 400.0 - 2.0 * 25.0 - 18.0 - 66.0 - 12.0 - 30.0);
        assert!(name_w() >= 200.0, "{}", name_w());
    }

    #[test]
    fn many_networks_scroll_inside_six_rows() {
        assert_eq!(LIST_MAX_H, 6.0 * 38.0 + 8.0);
        let many = scenario("wifi-many").unwrap().wifi.unwrap();
        assert!(many.aps.len() > MAX_ROWS);
        let content = many.aps.len() as f32 * ROW_H + 8.0;
        let (top, h) = scroll_thumb(LIST_MAX_H, content, 0.0).unwrap();
        assert_eq!(top, 0.0);
        assert!((18.0..LIST_MAX_H).contains(&h), "{h}");
        // Scrolled to the end: the thumb touches the bottom.
        let (top, h2) = scroll_thumb(LIST_MAX_H, content, content - LIST_MAX_H).unwrap();
        assert!((top + h2 - LIST_MAX_H).abs() < 0.01 && h2 == h);
        // Three networks fit: no thumb.
        let few = scenario("wifi-few").unwrap().wifi.unwrap();
        assert_eq!(scroll_thumb(LIST_MAX_H.min(3.0 * ROW_H + 8.0), few.aps.len() as f32 * ROW_H + 8.0, 0.0), None);
        assert_eq!(wifi_title(&many), format!("wi-fi · {} networks", many.aps.len()));
    }
}
