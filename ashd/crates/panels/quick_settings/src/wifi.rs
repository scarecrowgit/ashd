//! The Wi-Fi page (SettingsPages "Wi-Fi", "Wi-Fi password"): one row per network (the service
//! merges the access points of one network and leaves hidden ones out), the connected one first.
//! A row is signal, name over its state and band, lock, so a long name ends in an ellipsis and
//! never moves the lock. The password field opens under the row it is for; for a saved network that
//! did not let us in as well, so that a wrong password can be put right. Under the pointer a saved
//! network has "Forget" in the place of its lock. At most [`MAX_ROWS`]
//! rows are seen at once; more scroll inside that height, with a thin thumb. Under the list:
//! "Looking for networks…" while a scan runs, and "Hidden network", which asks for a name.

use gpui::{AnyElement, ClickEvent, Context, Div, ElementId, Focusable as _, InteractiveElement as _, IntoElement as _, ParentElement as _, ScrollEvent, StatefulInteractiveElement as _, Styled as _, Window, div, prelude::*, px};
use ashd_svc_network::{AccessPoint, NetworkState, ProfileKind, Security, WifiState};
use ashd_shell_core::Panel as _;
use ashd_ui::{Design, Icon, icon, kit, theme};

use crate::{
    QuickSettingsPanel, network,
    rows::{self, foot, sec, text_field},
};

/// Row of the board: 52 high, 6 12 inside, in a list 8 px from the edge.
pub(crate) const ROW_H: f32 = 52.0;
const LIST_PAD_X: f32 = 8.0;
/// The list shows at most this many rows and scrolls inside that height.
pub(crate) const MAX_ROWS: usize = 6;
pub(crate) const LIST_MAX_H: f32 = MAX_ROWS as f32 * ROW_H;
/// The password block under a row, for the thumb before the first layout has measured it.
const PASSWORD_BLOCK_H: f32 = 124.0;
/// The end of a saved network's row: the lock, or "Forget" under the pointer.
const FORGET_W: f32 = 44.0;
const THUMB_W: f32 = 2.0;
const THUMB_MIN: f32 = 18.0;

/// The second line: "Connected, 5 GHz", "Saved, 5 GHz", "2.4 GHz", "Open", "Connecting…".
pub(crate) fn state_text(ap: &AccessPoint, connecting: bool) -> String {
    if connecting && !ap.active {
        return "Connecting…".into();
    }
    match (ap.active, ap.known, ap.secured()) {
        (true, ..) => format!("Connected, {}", ap.band()),
        (_, true, _) => format!("Saved, {}", ap.band()),
        (.., false) => "Open".into(),
        _ => ap.band().into(),
    }
}

/// Lit arcs of the glyph: the dot alone, one, two.
pub(crate) fn arcs(ap: &AccessPoint) -> u8 {
    match ap.bars() {
        0 | 1 => 0,
        2 => 1,
        _ => 2,
    }
}

/// Glyph and sentence of the row on the first page; none without a Wi-Fi device.
pub(crate) fn wifi_row(net: &NetworkState) -> Option<(Icon, String)> {
    let Some(w) = &net.wifi else {
        return network::wifi_link(net).map(|l| (Icon::Wifi, l.row_text()));
    };
    let text = match (w.enabled, &w.connecting, w.active()) {
        (false, ..) => "Off".into(),
        (_, _, Some(a)) => format!("{}, {}", a.ssid, a.band()),
        (_, Some(name), _) if !name.is_empty() => format!("Connecting to {name}…"),
        _ => match w.aps.len() {
            0 => "No networks nearby".into(),
            1 => "1 network nearby".into(),
            n => format!("{n} networks nearby"),
        },
    };
    Some((Icon::Wifi, text))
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

/// What a click on a row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowAction {
    Disconnect,
    Connect,
    AskPassword,
}

/// `refused`: the last attempt to join it failed. Its saved password is then asked for again;
/// a company network (802.1X) has more than a password, so its profile is only tried again.
pub(crate) fn row_action(ap: &AccessPoint, refused: bool) -> RowAction {
    if ap.active {
        RowAction::Disconnect
    } else if !ap.secured() || (ap.known && !(refused && ap.security != Security::Enterprise)) {
        RowAction::Connect
    } else {
        RowAction::AskPassword
    }
}

/// How the attempt to join the saved network `ssid` stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tried {
    Waiting,
    Joined,
    Refused,
}

pub(crate) fn tried(w: &WifiState, ssid: &str) -> Tried {
    if w.active().is_some_and(|a| a.ssid == ssid) {
        Tried::Joined
    } else if w.connecting.as_deref() != Some(ssid) && w.failure_of(ssid).is_some() {
        Tried::Refused
    } else {
        Tried::Waiting
    }
}

/// A saved network that is not in use can be forgotten from its row.
pub(crate) fn forgettable(ap: &AccessPoint) -> bool {
    ap.known && !ap.active
}

impl QuickSettingsPanel {
    pub(crate) fn pick_network(&mut self, ap: &AccessPoint, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.ctx.services.network.handle.clone();
        // A second click on the row closes its field.
        let again = self.state.conn.wifi_pick.as_deref() == Some(ap.ssid.as_str());
        self.close_password(window, cx);
        self.state.conn.wifi_tried = None;
        let refused = self.ctx.services.network.state.read(cx).wifi.as_ref().is_some_and(|w| w.failure_of(&ap.ssid).is_some());
        match row_action(ap, refused) {
            RowAction::Disconnect => handle.wifi_disconnect(),
            RowAction::Connect => {
                if ap.secured() && ap.security != Security::Enterprise {
                    self.state.conn.wifi_tried = Some(ap.ssid.clone());
                }
                handle.wifi_connect(&ap.ssid, None);
            }
            RowAction::AskPassword if again => {}
            RowAction::AskPassword => self.ask_password(&ap.ssid, window, cx),
        }
        cx.notify();
    }

    /// Open the password field under the row of `ssid`, with the keyboard in it.
    fn ask_password(&mut self, ssid: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.state.conn.hidden = None;
        let hint = match self.ctx.shell.face(Self::ID, cx) {
            Design::Classic => "password",
            Design::Lumen => "",
        };
        let input = self.text_input(hint, true, |this, window, cx| this.join(window, cx), |this, window, cx| this.close_password(window, cx), window, cx);
        input.focus_handle(cx).focus(window, cx);
        self.state.conn.wifi_pick = Some(ssid.into());
        self.state.conn.wifi_input = Some(input);
    }

    /// A saved network that was picked here did not let us in: ask for its password, once, and
    /// not over another field that was opened meanwhile.
    pub(crate) fn follow_attempt(&mut self, w: &WifiState, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ssid) = self.state.conn.wifi_tried.clone() else { return };
        let how = tried(w, &ssid);
        if how == Tried::Waiting {
            return;
        }
        self.state.conn.wifi_tried = None;
        if how == Tried::Refused && self.state.conn.wifi_pick.is_none() && self.state.conn.hidden.is_none() {
            self.ask_password(&ssid, window, cx);
        }
    }

    /// Drop the saved profile of a network, its password with it.
    pub(crate) fn forget_network(&mut self, ssid: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.conn.wifi_pick.as_deref() == Some(ssid) {
            self.close_password(window, cx);
        }
        let net = &self.ctx.services.network;
        for p in net.state.read(cx).profiles.iter().filter(|p| p.kind == ProfileKind::Wifi && p.id == ssid) {
            net.handle.forget_profile(&p.uuid);
        }
        cx.notify();
    }

    pub(crate) fn close_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.conn.wifi_pick = None;
        if self.state.conn.wifi_input.take().is_some() {
            self.state.focus.focus(window, cx);
        }
        cx.notify();
    }

    /// Connect with the password that was typed. The field stays (empty) until it worked, so
    /// that a wrong password can be typed again.
    fn join(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let (Some(ssid), Some(input)) = (self.state.conn.wifi_pick.clone(), self.state.conn.wifi_input.clone()) else { return };
        let secret = input.update(cx, |i, cx| i.take_secret(cx));
        if !secret.is_empty() {
            self.ctx.services.network.handle.wifi_connect(&ssid, Some(secret));
        }
        cx.notify();
    }

    pub(crate) fn open_hidden(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_password(window, cx);
        let mut field = |masked, cx: &mut Context<Self>| self.text_input("", masked, |this, window, cx| this.join_hidden(window, cx), |this, _, _| this.state.conn.hidden = None, window, cx);
        let fields = (field(false, cx), field(true, cx));
        fields.0.focus_handle(cx).focus(window, cx);
        self.state.conn.hidden = Some(fields);
        cx.notify();
    }

    fn join_hidden(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((name, password)) = &self.state.conn.hidden else { return };
        let ssid = name.read(cx).text().trim().to_string();
        if ssid.is_empty() {
            name.focus_handle(cx).focus(window, cx);
            return;
        }
        let secret = password.update(cx, |i, cx| i.take_secret(cx));
        self.ctx.services.network.handle.wifi_connect_hidden(&ssid, Some(secret).filter(|s| !s.is_empty()));
        self.state.conn.hidden = None;
        self.state.focus.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn wifi_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let net = self.ctx.services.network.state.read(cx).clone();
        let Some(w) = &net.wifi else {
            // No NetworkManager: no list, but the link itself.
            return match network::wifi_link(&net) {
                Some(link) => self.link_blocks(&net, &link, window, cx),
                None => Vec::new(),
            };
        };
        let t = theme(cx).clone();
        if !w.enabled {
            return vec![sec().pt(px(4.)).pb(px(20.)).child(kit::body("Turn it on to see the networks nearby.", cx).text_color(t.fg_muted)).into_any_element()];
        }
        // Connected to the network the field was open for: it has done its job.
        if self.state.conn.wifi_pick.is_some() && w.active().map(|a| &a.ssid) == self.state.conn.wifi_pick.as_ref() {
            self.close_password(window, cx);
        }
        self.follow_attempt(w, window, cx);
        let mut out = Vec::new();
        if w.aps.is_empty() {
            out.push(sec().pt(px(4.)).pb(px(12.)).child(kit::body("No networks nearby.", cx).text_color(t.fg_muted)).into_any_element());
        } else {
            out.push(self.network_list(&net, window, cx).into_any_element());
        }
        if let Some((name, password)) = self.state.conn.hidden.clone() {
            out.push(
                sec()
                    .pb(px(6.))
                    .child(div().flex().gap(px(12.)).child(text_field("Network name", &name, window, cx)).child(text_field("Password, if it has one", &password, window, cx)))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .mt(px(10.))
                            .child(kit::button("hidden-join", "Connect").primary().small().on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.join_hidden(window, cx))))
                            .child(kit::button("hidden-cancel", "Cancel").small().on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.state.conn.hidden = None;
                                this.state.focus.focus(window, cx);
                                cx.notify();
                            }))),
                    )
                    .into_any_element(),
            );
        }
        // A failure that has no open field to stand under, and a network that has no row.
        let unlisted = w.connecting.as_ref().filter(|n| !n.is_empty() && !w.aps.iter().any(|a| a.ssid == **n));
        let say = match (unlisted, w.failed.as_ref().filter(|_| self.state.conn.wifi_pick.is_none())) {
            (Some(name), _) => Some((format!("Connecting to {name}…"), t.fg_muted)),
            (None, Some(e)) => Some((failure(e), t.strong)),
            _ => None,
        };
        out.extend(say.map(|(text, ink)| div().px(px(20.)).pt(px(8.)).child(kit::small(text, cx).text_color(ink)).into_any_element()));
        let scan = if w.scanning {
            rows::looking("Looking for networks…", cx)
        } else {
            kit::link("wifi-scan", "Look again").on_click(cx.listener(|this, _: &ClickEvent, _, _| this.ctx.services.network.handle.wifi_scan())).into_any_element()
        };
        out.push(
            foot(cx)
                .mt(px(8.))
                .child(scan)
                .child(div().flex_1())
                .child(kit::link("wifi-hidden", "Hidden network").on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_hidden(window, cx))))
                .into_any_element(),
        );
        out
    }

    fn network_list(&mut self, net: &NetworkState, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let Some(w) = &net.wifi else { return div() };
        let scroll = self.state.conn.wifi_scroll.clone();
        let mut list = div().flex().flex_col().flex_none().px(px(LIST_PAD_X)).py(px(rows::OUTLINE));
        let mut field_open = false;
        for (ix, ap) in w.aps.iter().enumerate() {
            let connecting = w.connecting.as_deref() == Some(ap.ssid.as_str());
            let lit = [Icon::Wifi0, Icon::Wifi1, Icon::Wifi][usize::from(arcs(ap))];
            // The arcs that are out stay at 28 %.
            let signal = div()
                .relative()
                .size(px(20.))
                .flex_none()
                .child(div().absolute().top_0().left_0().opacity(0.28).child(icon(Icon::Wifi, 20.).text_color(t.fg_muted)))
                .child(div().absolute().top_0().left_0().child(icon(lit, 20.).text_color(t.fg_muted)));
            let name = kit::body(ap.ssid.clone(), cx).when(ap.active, |d| d.text_color(t.strong).font_weight(gpui::FontWeight::MEDIUM));
            let lock = ap.secured().then(|| icon(Icon::Lock, 16.).flex_none().text_color(t.fg_muted));
            let end = if forgettable(ap) {
                let ssid = ap.ssid.clone();
                let forget = kit::link(("wifi-forget", ix), "Forget").focusable(false).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.forget_network(&ssid, window, cx);
                }));
                let out = div().absolute().inset_0().flex().items_center().justify_end().invisible().group_hover("wifi-row", |s| s.visible()).child(forget);
                let lock = div().group_hover("wifi-row", |s| s.invisible()).children(lock);
                Some(div().relative().flex_none().w(px(FORGET_W)).h(px(20.)).flex().items_center().justify_end().child(lock).child(out).into_any_element())
            } else {
                lock.map(|l| l.into_any_element())
            };
            let ap_c = ap.clone();
            let row = kit::item(ElementId::from(("wifi-ap", ix)), false)
                .focusable(true)
                .min_h(px(ROW_H))
                .lead(signal)
                .child(div().flex_1().min_w(px(0.)).flex().flex_col().child(kit::clip(name)).child(kit::clip(kit::meta(state_text(ap, connecting), cx))))
                .children(end)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.pick_network(&ap_c, window, cx)));
            let mut entry = div().flex().flex_col().child(div().group("wifi-row").child(row));
            if self.state.conn.wifi_pick.as_deref() == Some(ap.ssid.as_str())
                && let Some(input) = self.state.conn.wifi_input.clone()
            {
                field_open = true;
                entry = entry.child(self.password_block(&input, ap, w.failure_of(&ap.ssid).filter(|_| !connecting), connecting, window, cx));
            }
            list = list.child(rows::in_view(("wifi-row", ix), entry, &scroll, window, cx));
        }

        let max_h = LIST_MAX_H + if field_open { PASSWORD_BLOCK_H } else { 0.0 };
        let estimate = w.aps.len() as f32 * ROW_H + if field_open { PASSWORD_BLOCK_H } else { 0.0 };
        let measured = f32::from(scroll.max_offset().y);
        let (max_h, estimate) = (max_h + 2. * rows::OUTLINE, estimate + 2. * rows::OUTLINE);
        let view = estimate.min(max_h);
        let content = if measured > 0.0 { view + measured } else { estimate };
        let thumb = scroll_thumb(view, content, -f32::from(scroll.offset().y));
        let body = div()
            .id("wifi-list")
            .max_h(px(max_h))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(list)
            // The wheel scrolls the list, not the page around it, while there is more.
            .when(thumb.is_some(), |d| d.on_scroll(|_: &ScrollEvent, _, cx| cx.stop_propagation()));
        div().relative().my(px(-rows::OUTLINE)).child(body).children(
            thumb.map(|(top, h)| div().absolute().right(px(3.)).top(px(top)).w(px(THUMB_W)).h(px(h)).rounded(px(ashd_tokens::metrics::radius::node(THUMB_W))).bg(t.line_3)),
        )
    }

    /// "Password", the field, Connect and Cancel, under the row they are for (4 12 14 44); Forget
    /// at the other end when the network is saved.
    fn password_block(&mut self, input: &gpui::Entity<ashd_ui::TextInput>, ap: &AccessPoint, failed: Option<&str>, connecting: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let strong = theme(cx).strong;
        div()
            .flex()
            .flex_col()
            .pt(px(4.))
            .pr(px(12.))
            .pb(px(14.))
            .pl(px(44.))
            .child(text_field("Password", input, window, cx))
            .children(failed.map(|e| kit::small(failure(e), cx).text_color(strong).mt(px(8.))))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .mt(px(10.))
                    .child(kit::button("wifi-join", "Connect").primary().small().disabled(connecting).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.join(window, cx))))
                    .child(kit::button("wifi-cancel", "Cancel").small().on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close_password(window, cx))))
                    .children(forgettable(ap).then(|| {
                        let ssid = ap.ssid.clone();
                        let forget = kit::link("wifi-forget-picked", "Forget").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.forget_network(&ssid, window, cx)));
                        div().flex_1().flex().justify_end().child(forget)
                    })),
            )
    }
}

/// The service's reason as a sentence.
fn failure(e: &str) -> String {
    let mut c = e.replace(" — ", ", ").chars().collect::<Vec<_>>();
    if let Some(f) = c.first_mut() {
        *f = f.to_ascii_uppercase();
    }
    let s: String = c.into_iter().collect();
    if s.ends_with(['.', '?', '!']) { s } else { s + "." }
}

#[cfg(test)]
mod tests {
    use ashd_svc_network::{Security, mock::scenario};

    use super::*;

    #[test]
    fn the_row_on_the_first_page() {
        let row = |n: &str| wifi_row(&scenario(n).unwrap()).map(|r| r.1);
        assert_eq!(row("wifi").as_deref(), Some("home, 5 GHz"), "QuickSettings on a laptop");
        assert_eq!(row("wifi-disconnected").as_deref(), Some("3 networks nearby"));
        assert_eq!(row("wifi-off").as_deref(), Some("Off"));
        assert_eq!(row("connected"), None, "no Wi-Fi device");
        let mut n = scenario("wifi-disconnected").unwrap();
        n.wifi.as_mut().unwrap().connecting = Some("cafe".into());
        assert_eq!(wifi_row(&n).unwrap().1, "Connecting to cafe…");
        n.wifi.as_mut().unwrap().connecting = None;
        n.wifi.as_mut().unwrap().aps.truncate(1);
        assert_eq!(wifi_row(&n).unwrap().1, "1 network nearby");
        // without NetworkManager the link itself
        let mut n = scenario("wifi").unwrap();
        n.wifi = None;
        assert_eq!(wifi_row(&n).unwrap().1, "home");
    }

    #[test]
    fn row_actions() {
        let w = scenario("wifi").unwrap().wifi.unwrap();
        assert_eq!(row_action(&w.aps[0], false), RowAction::Disconnect);
        // studio-5G: secured and unknown → password field.
        assert_eq!(row_action(&w.aps[1], false), RowAction::AskPassword);
        // cafe-guest: open → connect straight away.
        assert_eq!(w.aps[2].security, Security::Open);
        assert_eq!(row_action(&w.aps[2], false), RowAction::Connect);
        assert_eq!(row_action(&w.aps[2], true), RowAction::Connect, "no password to ask for");
        let mut known = w.aps[1].clone();
        known.known = true;
        assert_eq!(row_action(&known, false), RowAction::Connect);
        // Saved with a wrong password: the field again, not the same password again.
        assert_eq!(row_action(&known, true), RowAction::AskPassword);
        known.security = Security::Enterprise;
        assert_eq!(row_action(&known, true), RowAction::Connect);
    }

    #[test]
    fn a_saved_network_that_refuses_us_asks_for_its_password() {
        let mut w = scenario("wifi-refused").unwrap().wifi.unwrap();
        assert_eq!(tried(&w, "studio-5G"), Tried::Refused);
        assert_eq!(tried(&w, "home"), Tried::Joined);
        assert_eq!(tried(&w, "DIRECT-printer"), Tried::Waiting, "the failure is of another network");
        assert_eq!((w.failure_of("studio-5G").is_some(), w.failure_of("DIRECT-printer")), (true, None));
        w.connecting = Some("studio-5G".into());
        assert_eq!(tried(&w, "studio-5G"), Tried::Waiting);
        assert_eq!(w.aps.iter().map(forgettable).collect::<Vec<_>>(), [false, true, false, true]);
    }

    #[test]
    fn the_second_line_and_the_arcs() {
        let w = scenario("wifi").unwrap().wifi.unwrap();
        let text: Vec<_> = w.aps.iter().map(|a| state_text(a, false)).collect();
        assert_eq!(text, ["Connected, 5 GHz", "5 GHz", "Open", "2.4 GHz"], "SettingsPages");
        assert_eq!(state_text(&w.aps[1], true), "Connecting…");
        let mut saved = w.aps[1].clone();
        saved.known = true;
        assert_eq!(state_text(&saved, false), "Saved, 5 GHz");
        assert_eq!(w.aps.iter().map(arcs).collect::<Vec<_>>(), [2, 2, 1, 0]);
    }

    #[test]
    fn many_networks_scroll_inside_six_rows() {
        assert_eq!(LIST_MAX_H, 6.0 * 52.0);
        let many = scenario("wifi-many").unwrap().wifi.unwrap();
        assert!(many.aps.len() > MAX_ROWS);
        let content = many.aps.len() as f32 * ROW_H;
        let (top, h) = scroll_thumb(LIST_MAX_H, content, 0.0).unwrap();
        assert_eq!(top, 0.0);
        assert!((18.0..LIST_MAX_H).contains(&h), "{h}");
        // Scrolled to the end: the thumb touches the bottom.
        let (top, h2) = scroll_thumb(LIST_MAX_H, content, content - LIST_MAX_H).unwrap();
        assert!((top + h2 - LIST_MAX_H).abs() < 0.01 && h2 == h);
        // Three networks fit: no thumb.
        assert_eq!(scroll_thumb(3.0 * ROW_H, 3.0 * ROW_H, 0.0), None);
    }

    #[test]
    fn failures_are_sentences() {
        assert_eq!(failure("could not connect — wrong password?"), "Could not connect, wrong password?");
        assert_eq!(failure("connection timed out"), "Connection timed out.");
    }
}
