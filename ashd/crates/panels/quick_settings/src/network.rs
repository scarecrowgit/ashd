//! The Ethernet page (SettingsPages "Ethernet", "No cable", "New address") and the white
//! "Keep these network settings?" card, which stands on every page while it asks. The Wi-Fi page
//! is in [`crate::wifi`]; on a machine without NetworkManager it shows this file's link details.
//!
//! Everything that decides *what* to show is a plain function (unit-tested); the
//! `impl QuickSettingsPanel` blocks only lay it out. Controls that need NetworkManager
//! (switches, profiles, Disconnect, All settings, the static editor, Retry DHCP) render only when
//! the service says `can_configure`; on a host without it the page is information.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, ClickEvent, Context, Div, ElementId, Entity, Focusable as _, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, linear_color_stop, linear_gradient, prelude::*, px,
};
use ashd_svc_network::{Duplex, IfKind, Interface, IpMethod, LinkStatus, NetworkState, Profile, ProfileKind, Sample, StaticConfig, StepStatus, Vpn, fmt, nm::parse_cidr, speed_text};
use ashd_tokens::metrics::{popup, radius};
use ashd_shell_core::Panel as _;
use ashd_ui::{Design, Icon, TextInput, icon, kit, light_chart, light_line, theme};

use crate::{
    Page, QuickSettingsPanel,
    identity::duration,
    rows::{self, foot, sec, sec_label, text_field},
};

/// Static-profile editor fields.
pub(crate) struct Editor {
    pub name: Entity<TextInput>,
    pub address: Entity<TextInput>,
    pub gateway: Entity<TextInput>,
    pub dns: Entity<TextInput>,
    pub error: Option<String>,
}

/// What is open on the network and Bluetooth pages; a page change drops it.
#[derive(Default)]
pub(crate) struct ConnState {
    /// SSID whose password field is open.
    pub wifi_pick: Option<String>,
    pub wifi_input: Option<Entity<TextInput>>,
    /// SSID of a saved network that was asked to connect from here: when it does not let us in,
    /// its password field opens.
    pub wifi_tried: Option<String>,
    /// "Hidden network": name and password.
    pub hidden: Option<(Entity<TextInput>, Entity<TextInput>)>,
    /// Scroll position of the Wi-Fi list.
    pub wifi_scroll: gpui::ScrollHandle,
    pub editor: Option<Editor>,
    /// The value that was just copied (shows a check for a moment).
    pub copied: Option<(&'static str, Instant)>,
    /// Bluetooth: device path whose row is unfolded.
    pub bt_open: Option<String>,
    /// Bluetooth: PIN / passkey field of a pairing prompt.
    pub bt_input: Option<Entity<TextInput>>,
    /// Bluetooth: the pairing question that was seen last.
    pub asked: Option<u64>,
}

impl ConnState {
    pub(crate) fn inputs(&self) -> impl Iterator<Item = &Entity<TextInput>> {
        let editor = self.editor.iter().flat_map(|e| [&e.name, &e.address, &e.gateway, &e.dns]);
        let hidden = self.hidden.iter().flat_map(|(a, b)| [a, b]);
        self.wifi_input.iter().chain(self.bt_input.iter()).chain(hidden).chain(editor)
    }
}

pub(crate) const COPIED_MS: u64 = 1300;
/// The chart does not blow the whisper of an idle link up to its full height (bytes/s).
const CHART_FLOOR: f32 = 125_000.0;

// ── pure decisions ────────────────────────────────────────────────────────────

/// One physical link and what is known about it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Link<'a> {
    pub iface: &'a Interface,
    pub status: LinkStatus,
    pub profile: Option<&'a str>,
    /// The machine's traffic goes over it: throughput and steps are about this one.
    pub primary: bool,
}

/// The cable: the one in use, else one that is plugged in, else the first port.
pub(crate) fn wired(net: &NetworkState) -> Option<Link<'_>> {
    if let Some(p) = net.primary.as_ref().filter(|p| p.kind != IfKind::Wifi)
        && let Some(iface) = net.primary_interface()
    {
        return Some(Link { iface, status: p.status, profile: p.profile.as_deref(), primary: true });
    }
    let ports = || net.interfaces.iter().filter(|i| i.kind == IfKind::Wired);
    let iface = ports().find(|i| i.has_carrier()).or_else(|| ports().next())?;
    let profile = net.profiles.iter().find(|p| p.kind == ProfileKind::Wired && p.active && p.ifname.as_deref().is_none_or(|n| n == iface.name));
    let status = if !iface.has_carrier() {
        LinkStatus::Unplugged
    } else if iface.global_ipv4().is_some() || iface.global_ipv6().is_some() {
        LinkStatus::Connected
    } else {
        LinkStatus::Disconnected
    };
    Some(Link { iface, status, profile: profile.map(|p| p.id.as_str()), primary: false })
}

/// Wi-Fi as a plain link, where there is no NetworkManager to list networks.
pub(crate) fn wifi_link(net: &NetworkState) -> Option<Link<'_>> {
    let p = net.primary.as_ref().filter(|p| p.kind == IfKind::Wifi)?;
    Some(Link { iface: net.primary_interface()?, status: p.status, profile: p.profile.as_deref(), primary: true })
}

impl Link<'_> {
    /// `(on, may be changed)` of the switch; none where nothing can be configured. Without a
    /// cable the port waits for one (on), and there is nothing to switch.
    pub(crate) fn switch(&self, net: &NetworkState) -> Option<(bool, bool)> {
        net.can_configure.then_some((self.status != LinkStatus::Disconnected, !matches!(self.status, LinkStatus::Unplugged | LinkStatus::Unknown)))
    }

    /// "Home, 1 Gb/s".
    pub(crate) fn row_text(&self) -> String {
        match self.status {
            LinkStatus::Connected => {
                let name = self.profile.unwrap_or(&self.iface.name);
                self.iface.speed_text().map_or_else(|| name.to_string(), |s| format!("{name}, {s}"))
            }
            LinkStatus::Connecting => "Connecting…".into(),
            LinkStatus::Limited => "No internet".into(),
            LinkStatus::Unplugged if self.iface.kind == IfKind::Wifi => "Not connected".into(),
            LinkStatus::Unplugged => "No cable".into(),
            LinkStatus::Disconnected => "Off".into(),
            LinkStatus::Unknown => "…".into(),
        }
    }

    /// "Connected for 4 d 6 h, 1 Gb/s full duplex." without the parts nobody knows.
    pub(crate) fn sentence(&self) -> String {
        let mut s = String::from("Connected");
        if let Some(up) = self.iface.link_up_secs.filter(|s| *s >= 60) {
            s.push_str(&format!(" for {}", duration(Duration::from_secs(up))));
        }
        let duplex = self.iface.duplex.map(|d| if d == Duplex::Full { "full duplex" } else { "half duplex" });
        let link: Vec<String> = self.iface.speed_mbps.map(speed_text).into_iter().chain(duplex.map(Into::into)).collect();
        if !link.is_empty() {
            s.push_str(&format!(", {}", link.join(" ")));
        }
        s + "."
    }
}

/// Glyph and sentence of the row. A laptop has no such row until a cable is in it.
pub(crate) fn ethernet_row(net: &NetworkState, laptop: bool) -> Option<(Icon, String)> {
    if !net.available {
        return None;
    }
    let Some(link) = wired(net) else {
        // No port at all is worth a row only when there is no Wi-Fi either.
        return (net.wifi.is_none() && wifi_link(net).is_none()).then(|| (Icon::EthernetOff, "No network interface".into()));
    };
    if laptop && !link.iface.has_carrier() {
        return None;
    }
    Some((if link.status == LinkStatus::Unplugged { Icon::EthernetOff } else { Icon::Ethernet }, link.row_text()))
}

/// `("84.2", "MB/s")`; three figures at most, so that both directions and the day's sum always
/// share one line.
pub(crate) fn rate_parts(bps: f32) -> (String, String) {
    let text = fmt::rate(bps);
    let (v, unit) = text.split_once(' ').unwrap_or((&text, ""));
    let v = v.split_once('.').filter(|(whole, _)| whole.len() > 2).map_or(v, |(whole, _)| whole);
    (v.into(), unit.into())
}

/// Ten minutes of one direction; the last point is the figure above the chart.
fn series(net: &NetworkState, pick: fn(&Sample) -> f32, now: f32) -> Vec<Option<f32>> {
    let mut v: Vec<Option<f32>> = net.throughput.ten_minutes.iter().map(|s| s.as_ref().map(pick)).collect();
    if let Some(last) = v.last_mut() {
        *last = Some(now);
    }
    v
}

/// A row of the facts; `copy` names the ones a click copies.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Fact {
    pub name: &'static str,
    pub value: String,
    pub copy: bool,
}

/// IPv4, gateway, DNS, IPv6, MAC, link: rows that have nothing to say are left out.
pub(crate) fn facts(net: &NetworkState, i: &Interface) -> Vec<Fact> {
    let mut v = Vec::new();
    let mut add = |name, value: Option<String>, copy| v.extend(value.filter(|s| !s.is_empty()).map(|value| Fact { name, value, copy }));
    add("IPv4", i.ipv4.first().map(ToString::to_string), true);
    add("Gateway", i.gateway.map(|g| g.to_string()), false);
    add("DNS", Some(net.dns.iter().take(3).map(ToString::to_string).collect::<Vec<_>>().join(", ")), false);
    add("IPv6", i.ipv6.first().map(ToString::to_string), true);
    add("MAC", i.mac.clone(), true);
    let link: Vec<String> = i.speed_mbps.map(|s| format!("{s} Mb/s")).into_iter().chain([i.name.clone()]).collect();
    add("Link", Some(link.join(", ")), false);
    v
}

/// `VPN wg0` and `Connected, 10.8.0.2, all traffic`.
pub(crate) fn vpn_texts(v: &Vpn) -> (String, String) {
    let sub = if v.connected {
        let mut parts = vec!["Connected".to_string()];
        parts.extend(v.addrs.first().map(ToString::to_string));
        parts.extend(v.default_route.then(|| "all traffic".to_string()));
        parts.join(", ")
    } else {
        "Off".into()
    };
    (format!("VPN {}", v.name), sub)
}

/// Wired profiles that fit this port.
pub(crate) fn wired_profiles(net: &NetworkState, ifname: &str) -> Vec<Profile> {
    net.profiles
        .iter()
        .filter(|p| p.kind == ProfileKind::Wired && p.ifname.as_deref().is_none_or(|n| n == ifname))
        .cloned()
        .collect()
}

/// What stands at the right end of a profile: its address, else how it gets one.
pub(crate) fn profile_text(p: &Profile) -> String {
    match (p.method, &p.address) {
        (IpMethod::Static, Some(a)) => a.clone(),
        (IpMethod::Static, None) => "static".into(),
        (IpMethod::Dhcp, _) => "DHCP".into(),
        (IpMethod::LinkLocal, _) => "link-local".into(),
        (IpMethod::Disabled, _) => "no IPv4".into(),
    }
}

/// Seconds left on the safe-apply card.
pub(crate) fn seconds_left(deadline: Instant, now: Instant) -> u64 {
    deadline.saturating_duration_since(now).as_secs_f32().ceil() as u64
}

/// Parse the static editor into a config; `Err` is the message to show.
pub(crate) fn parse_static(ifname: &str, name: &str, address: &str, gateway: &str, dns: &str) -> Result<StaticConfig, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the profile a name.".into());
    }
    let (addr, prefix) = parse_cidr(address).ok_or("The address must look like 10.0.0.5/24.")?;
    let gw = gateway.trim();
    let gateway = if gw.is_empty() { None } else { Some(gw.parse().map_err(|_| "The gateway is not an IPv4 address.")?) };
    let mut servers = Vec::new();
    for part in dns.split([',', ' ']).filter(|s| !s.is_empty()) {
        servers.push(part.parse().map_err(|_| format!("{part} is not an IPv4 address."))?);
    }
    Ok(StaticConfig { name: name.into(), ifname: ifname.into(), address: addr, prefix, gateway, dns: servers })
}

// ── panel integration ─────────────────────────────────────────────────────────

impl QuickSettingsPanel {
    pub(crate) fn copy(&mut self, key: &'static str, text: String, cx: &mut Context<Self>) {
        self.ctx.shell.spawn(["wl-copy".to_string(), text], cx);
        self.state.conn.copied = Some((key, Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(COPIED_MS + 30)).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
        cx.notify();
    }

    /// "Keep these network settings?": on every page while a new address is being tried, since
    /// it goes back by itself.
    pub(crate) fn check_card(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.ctx.services.network.state.read(cx).pending_apply.clone()?;
        let now = Instant::now();
        let left = seconds_left(p.deadline, now);
        let share = p.deadline.saturating_duration_since(now).as_secs_f32() / ashd_svc_network::SAFE_APPLY_SECS as f32;
        // The line and the seconds run.
        window.request_animation_frame();
        let back = p.revert_to.as_deref().unwrap_or("the previous settings").to_string();
        Some(
            kit::now_card(cx)
                .rounded(px(radius::control()))
                .mx(px(12.))
                .mb(px(8.))
                // the first page has no header above the card
                .when(page == Page::Main, |d| d.mt(px(6.)))
                .pt(px(14.))
                .px(px(16.))
                .pb(px(16.))
                .child(kit::now_strong(kit::body("Keep these network settings?", cx), cx).font_weight(gpui::FontWeight::MEDIUM))
                .child(kit::now_text(format!("{} is on. Going back to {back} in {left} s.", p.profile), cx))
                .child(div().mt(px(12.)).mb(px(14.)).child(light_line(share).on_white().immediate()))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            kit::button("net-keep", format!("Keep {}", p.profile))
                                .primary()
                                .small()
                                .on_white()
                                .on_click(cx.listener(|this, _: &ClickEvent, _, _| this.ctx.services.network.handle.keep_apply())),
                        )
                        .child(
                            kit::button("net-revert", "Go back")
                                .small()
                                .on_white()
                                .on_click(cx.listener(|this, _: &ClickEvent, _, _| this.ctx.services.network.handle.revert_apply())),
                        ),
                ),
        )
    }

    pub(crate) fn ethernet_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let net = self.ctx.services.network.state.read(cx).clone();
        let mut out = match wired(&net) {
            Some(link) => self.link_blocks(&net, &link, window, cx),
            None => vec![kit::empty("No network", "This machine shows no network interface.", cx).into_any_element()],
        };
        for (ix, v) in net.vpns.iter().enumerate() {
            let row = self.vpn_row(ix, v, cx);
            out.push(if ix == 0 { row.mt(px(8.)).into_any_element() } else { row.into_any_element() });
        }
        if let Some(link) = wired(&net).filter(|l| net.can_configure && l.status == LinkStatus::Connected) {
            let name = link.iface.name.clone();
            out.push(
                foot(cx)
                    .child(kit::link("net-settings", "All settings").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.run(["nm-connection-editor"], cx))))
                    .child(
                        kit::link("net-disconnect", "Disconnect")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.ctx.services.network.handle.disconnect_device(&name))),
                    )
                    .into_any_element(),
            );
        }
        out
    }

    fn vpn_row(&self, ix: usize, v: &Vpn, cx: &mut Context<Self>) -> kit::Setting {
        let (title, sub) = vpn_texts(v);
        let row = kit::setting(("vpn", ix), title).icon(Icon::Shield).sub(sub);
        if !v.toggleable {
            return row;
        }
        let name = v.name.clone();
        row.control(kit::toggle(("vpn-on", ix), v.connected).on_change(cx.listener(move |this, on: &bool, _, _| this.ctx.services.network.handle.set_vpn(&name, *on))))
    }

    /// Everything about one link in the state it is in.
    pub(crate) fn link_blocks(&mut self, net: &NetworkState, link: &Link<'_>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let muted = theme(cx).fg_muted;
        match link.status {
            LinkStatus::Connected => self.connected_blocks(net, link, window, cx),
            LinkStatus::Connecting | LinkStatus::Limited => self.steps_blocks(net, link, cx),
            LinkStatus::Unplugged | LinkStatus::Unknown => vec![self.unplugged_block(net, link, cx).into_any_element()],
            LinkStatus::Disconnected => {
                vec![sec().pt(px(4.)).pb(px(20.)).child(kit::body("The cable is in, but the link is not used.", cx).text_color(muted)).into_any_element()]
            }
        }
    }

    fn connected_blocks(&mut self, net: &NetworkState, link: &Link<'_>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = theme(cx).clone();
        let i = link.iface;
        let mut out = vec![sec().pt(px(4.)).child(kit::body(link.sentence(), cx).text_color(t.fg_muted)).into_any_element()];

        // The figures are those of the link the traffic goes over.
        if link.primary {
            let (down, up) = (net.throughput.rx_bps, net.throughput.tx_bps);
            let figure = |bps: f32, word: &str, strong, quiet| {
                let (v, unit) = rate_parts(bps);
                div()
                    .flex()
                    .flex_none()
                    .items_baseline()
                    .gap(px(5.))
                    .child(kit::title(v, cx).text_color(strong))
                    .child(kit::small(format!("{unit} {word}"), cx).text_color(quiet))
            };
            let figures = div()
                .flex()
                .items_end()
                .mb(px(14.))
                .child(figure(down, "down", t.strong, t.fg_muted))
                // 24 px, less when all three are long
                .child(div().w(px(24.)).min_w(px(8.)))
                .child(figure(up, "up", t.fg_muted, t.subtle))
                .child(div().flex_1().min_w(px(8.)))
                .child(kit::num(format!("{} today", fmt::bytes(i.today.total())), cx).text_color(t.subtle).pb(px(6.)));
            let (a, b) = (series(net, |s| s.rx_bps, down), series(net, |s| s.tx_bps, up));
            let top = a.iter().chain(&b).flatten().fold(0f32, |m, v| m.max(*v)) * 1.1;
            let block = sec().child(figures);
            out.push(
                if rows::has_line(&a) {
                    block.child(light_chart("net-ten-minutes", a).second(b).top(top.max(CHART_FLOOR)).format(|v| fmt::rate(v).into()).height(56.).ends("10 min ago", "now"))
                } else {
                    block.child(rows::no_line_yet("The shell has just begun to measure. The last ten minutes will stand here.", 56., cx))
                }
                .into_any_element(),
            );
        }

        let copied = self.state.conn.copied.filter(|(_, at)| at.elapsed() < Duration::from_millis(COPIED_MS)).map(|(k, _)| k);
        let mut list = sec();
        for f in facts(net, i) {
            let value = kit::clip(kit::mono(f.value.clone(), cx).line_height(px(28.)));
            list = list.child(if f.copy {
                let (key, text) = (f.name, f.value.clone());
                let focus = rows::stop(key, window, cx);
                let done = copied == Some(key);
                kit::fact(
                    key,
                    div()
                        .id(key)
                        .group("fact")
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .min_w(px(0.))
                        .cursor_pointer()
                        .track_focus(&focus)
                        .child(kit::focus_mark(&focus, radius::check()))
                        .child(value)
                        .child(
                            div()
                                .flex_none()
                                .when(!done, |d| d.invisible().group_hover("fact", |s| s.visible()))
                                .child(icon(if done { Icon::Check } else { Icon::Copy }, 14.).text_color(t.fg_muted)),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.copy(key, text.clone(), cx))),
                    cx,
                )
            } else {
                kit::fact(f.name, value.flex_1(), cx)
            });
        }
        out.push(list.into_any_element());

        if net.can_configure && i.kind == IfKind::Wired {
            out.push(self.profiles_block(net, &i.name, cx).into_any_element());
            if self.state.conn.editor.is_some() {
                out.push(self.editor_view(window, cx).into_any_element());
            }
        }
        out
    }

    /// The saved profiles of the port, one of them chosen (NetworkManager only).
    fn profiles_block(&mut self, net: &NetworkState, ifname: &str, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let new = kit::link("net-new-profile", "New profile").on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_editor(window, cx)));
        let mut block = sec().child(sec_label("Profiles", Some(new.into_any_element()), cx));
        for (ix, p) in wired_profiles(net, ifname).into_iter().enumerate() {
            let (uuid, forget, active) = (p.uuid.clone(), p.uuid.clone(), p.active);
            let mut right = div().relative().flex_none().child(kit::num(profile_text(&p), cx).text_color(t.subtle));
            if !active {
                // Under the pointer the profile can be forgotten, in the place of its address.
                right = right.child(
                    div().absolute().right(px(-6.)).top(px(-6.)).bg(t.surface).invisible().group_hover("profile", |s| s.visible()).child(
                        kit::close_button(("net-forget", ix)).focusable(false).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.ctx.services.network.handle.forget_profile(&forget);
                        })),
                    ),
                );
            }
            block = block.child(
                div().group("profile").child(
                    kit::choice(ElementId::from(("net-profile", ix)), p.id.clone(), active).trailing(right).on_choose(cx.listener(move |this, _: &ClickEvent, _, _| {
                        if !active {
                            this.ctx.services.network.handle.activate_profile(&uuid);
                        }
                    })),
                ),
            );
        }
        block
    }

    pub(crate) fn open_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hints = match self.ctx.shell.face(Self::ID, cx) {
            Design::Classic => ["name", "10.0.0.5/24", "gateway · 10.0.0.1", "dns · 1.1.1.1, 9.9.9.9"],
            Design::Lumen => ["Lab", "10.0.0.5/24", "10.0.0.1", "1.1.1.1, 9.9.9.9"],
        };
        let mut field = |hint, cx: &mut Context<Self>| self.text_input(hint, false, |this, window, cx| this.submit_editor(window, cx), |this, _, _| this.state.conn.editor = None, window, cx);
        let editor = Editor { name: field(hints[0], cx), address: field(hints[1], cx), gateway: field(hints[2], cx), dns: field(hints[3], cx), error: None };
        editor.name.focus_handle(cx).focus(window, cx);
        self.state.conn.editor = Some(editor);
        cx.notify();
    }

    pub(crate) fn submit_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let net = self.ctx.services.network.state.read(cx).clone();
        let Some(ifname) = wired(&net).map(|l| l.iface.name.clone()) else { return };
        let Some(ed) = self.state.conn.editor.as_mut() else { return };
        let text = |i: &Entity<TextInput>| i.read(cx).text().to_string();
        match parse_static(&ifname, &text(&ed.name), &text(&ed.address), &text(&ed.gateway), &text(&ed.dns)) {
            Ok(cfg) => {
                self.ctx.services.network.handle.apply_static(cfg);
                self.state.conn.editor = None;
                self.state.focus.focus(window, cx);
            }
            Err(e) => ed.error = Some(e),
        }
        cx.notify();
    }

    /// A new profile with a fixed address: four fields in two rows.
    fn editor_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(ed) = self.state.conn.editor.as_ref() else { return div() };
        let pair = |a: Div, b: Div| div().flex().gap(px(12.)).child(a).child(b);
        let fields = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(pair(text_field("Name", &ed.name, window, cx), text_field("Address", &ed.address, window, cx)))
            .child(pair(text_field("Gateway", &ed.gateway, window, cx), text_field("DNS", &ed.dns, window, cx)));
        let strong = theme(cx).strong;
        sec()
            .pt(px(12.))
            .pb(px(8.))
            .child(fields)
            .children(ed.error.clone().map(|e| kit::small(e, cx).text_color(strong).mt(px(10.))))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .mt(px(12.))
                    .child(kit::button("net-editor-apply", "Apply").primary().small().on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.submit_editor(window, cx))))
                    .child(kit::button("net-editor-cancel", "Cancel").small().on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.state.conn.editor = None;
                        this.state.focus.focus(window, cx);
                        cx.notify();
                    }))),
            )
    }

    /// Connecting: the steps and a way out. Limited: what is wrong on the white card.
    fn steps_blocks(&mut self, net: &NetworkState, link: &Link<'_>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = theme(cx).clone();
        let Some(p) = net.primary.as_ref().filter(|_| link.primary) else { return Vec::new() };
        let limited = link.status == LinkStatus::Limited;
        let mut out = Vec::new();
        if limited {
            let mut card = kit::now_card(cx)
                .rounded(px(radius::control()))
                .mx(px(12.))
                .pt(px(14.))
                .px(px(16.))
                .pb(px(16.))
                .child(kit::now_strong(kit::body("No internet", cx), cx).font_weight(gpui::FontWeight::MEDIUM))
                .children(p.hint.clone().map(|h| kit::now_text(h, cx)));
            if net.can_configure {
                let name = p.ifname.clone();
                card = card.child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .mt(px(14.))
                        .child(
                            kit::button("net-retry", "Retry DHCP")
                                .primary()
                                .small()
                                .on_white()
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.ctx.services.network.handle.reapply(&name))),
                        )
                        .child(
                            kit::button("net-diagnose", "Diagnose")
                                .small()
                                .on_white()
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.run(["kitty", "--hold", "nmcli", "device", "show"], cx))),
                        ),
                );
            }
            out.push(card.into_any_element());
        } else {
            out.push(sec().pt(px(4.)).child(kit::body("Connecting…", cx).text_color(t.fg_muted)).into_any_element());
        }
        let mut list = sec().pt(px(12.)).pb(px(8.));
        for (ix, s) in p.steps.iter().enumerate() {
            let (glyph, ink) = match s.status {
                StepStatus::Done => (icon(Icon::Check, 14.).text_color(t.strong).into_any_element(), t.fg),
                StepStatus::Active => (ashd_ui::spinner(("net-step", ix), 14., t.strong).into_any_element(), t.strong),
                StepStatus::Pending => (div().size(px(12.)).rounded_full().border_1().border_color(t.line_3).into_any_element(), t.subtle),
                StepStatus::Warn | StepStatus::Fail => (icon(Icon::Close, 14.).text_color(t.strong).into_any_element(), t.strong),
            };
            // The service writes "—" where it has nothing to say.
            let detail = if s.detail == "—" { String::new() } else { s.detail.replace(" · ", ", ") };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(30.))
                    .child(div().w(px(14.)).flex_none().flex().justify_center().child(glyph))
                    .child(kit::clip(kit::body(s.label.replace(" — ", ", "), cx).text_color(ink)).flex_1())
                    .child(kit::num(detail, cx).text_color(t.subtle)),
            );
        }
        out.push(list.into_any_element());
        if !limited && net.can_configure {
            let name = p.ifname.clone();
            out.push(
                foot(cx)
                    .child(kit::link("net-cancel", "Cancel").on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.ctx.services.network.handle.disconnect_device(&name))))
                    .into_any_element(),
            );
        }
        out
    }

    /// "No cable in enp5s0" (SettingsPages, "No cable"): a line that ends open.
    fn unplugged_block(&mut self, net: &NetworkState, link: &Link<'_>, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let wifi = link.iface.kind == IfKind::Wifi;
        let (head, text) = if wifi {
            ("Not connected".to_string(), format!("{} has no network.", link.iface.name))
        } else {
            let auto = net.profiles.iter().find(|p| p.autoconnect && p.kind == ProfileKind::Wired).filter(|_| net.can_configure);
            let text = match auto {
                Some(p) => format!("Plug one in and it connects with the {} profile.", p.id),
                None => "Plug one in and the network comes up on its own.".into(),
            };
            (format!("No cable in {}", link.iface.name), text)
        };
        let clear = ashd_ui::alpha(t.line_3, 0.);
        let line = div()
            .relative()
            .h(px(24.))
            .mb(px(24.))
            .child(
                div()
                    .absolute()
                    .left(px(-popup::PAD))
                    .top(px(11.))
                    .w(px(150.))
                    .h(px(1.5))
                    .bg(linear_gradient(90., linear_color_stop(clear, 0.), linear_color_stop(t.line_3, 1.))),
            )
            .child(div().absolute().left(px(127.)).top(px(8.)).size(px(7.)).rounded_full().border_1().border_color(t.line_3));
        let mut block = sec().pt(px(28.)).pb(px(24.)).child(line).child(kit::title(head, cx)).child(kit::body(text, cx).text_color(t.fg_muted).mt(px(8.)));
        if net.can_configure && net.wifi.is_some() && !wifi {
            block = block.child(
                div()
                    .flex()
                    .mt(px(20.))
                    .child(kit::button("net-use-wifi", "Use Wi-Fi instead").on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.go(Page::Wifi, window, cx)))),
            );
        }
        block
    }
}

#[cfg(test)]
mod tests {
    use ashd_svc_network::mock::scenario;

    use super::*;

    fn row(name: &str) -> Option<String> {
        ethernet_row(&scenario(name).unwrap(), false).map(|r| r.1)
    }

    #[test]
    fn the_row_says_which_profile_and_how_fast() {
        assert_eq!(row("connected").as_deref(), Some("Home, 1 Gb/s"), "QuickSettings");
        assert_eq!(row("connecting").as_deref(), Some("Connecting…"));
        assert_eq!(row("limited").as_deref(), Some("No internet"));
        assert_eq!(row("unplugged").as_deref(), Some("No cable"));
        assert_eq!(row("offline").as_deref(), Some("No network interface"));
        assert_eq!(row("empty"), None, "nothing is known yet");
        // on Wi-Fi the empty port still has its row on a desktop, not on a laptop
        assert_eq!(row("wifi").as_deref(), Some("No cable"));
        assert_eq!(ethernet_row(&scenario("wifi").unwrap(), true), None);
        assert!(ethernet_row(&scenario("connected").unwrap(), true).is_some(), "a laptop with a cable in it");
        assert_eq!(row("wifi-few"), None, "no port");
    }

    #[test]
    fn the_switch_needs_networkmanager_and_a_cable() {
        let of = |name: &str| {
            let n = scenario(name).unwrap();
            wired(&n).unwrap().switch(&n)
        };
        assert_eq!(of("connected"), None, "read-only");
        assert_eq!(of("nm"), Some((true, true)));
        assert_eq!(of("wifi"), Some((true, false)));
        let mut n = scenario("nm").unwrap();
        n.primary.as_mut().unwrap().status = LinkStatus::Disconnected;
        let l = wired(&n).unwrap();
        assert_eq!((l.switch(&n), l.row_text()), (Some((false, true)), "Off".into()));
    }

    #[test]
    fn the_sentence_leaves_out_what_nobody_knows() {
        let n = scenario("connected").unwrap();
        assert_eq!(wired(&n).unwrap().sentence(), "Connected for 4 d 2 h, 1 Gb/s full duplex.");
        let mut n = scenario("connected").unwrap();
        let i = &mut n.interfaces[0];
        (i.duplex, i.speed_mbps, i.link_up_secs) = (None, None, Some(12));
        assert_eq!(wired(&n).unwrap().sentence(), "Connected.");
    }

    #[test]
    fn facts_as_on_the_board() {
        let c = scenario("connected").unwrap();
        let rows: Vec<(&str, String, bool)> = facts(&c, c.primary_interface().unwrap()).into_iter().map(|d| (d.name, d.value, d.copy)).collect();
        assert_eq!(
            rows,
            [
                ("IPv4", "192.168.1.24/24".to_string(), true),
                ("Gateway", "192.168.1.1".to_string(), false),
                ("DNS", "1.1.1.1, 9.9.9.9".to_string(), false),
                ("IPv6", "2a02:8070::4c1d:a1/64".to_string(), true),
                ("MAC", "3c:7c:3f:5e:12:a1".to_string(), true),
                ("Link", "1000 Mb/s, enp5s0".to_string(), false),
            ]
        );
        // Nothing to say, no row.
        let u = scenario("unplugged").unwrap();
        assert!(facts(&u, u.primary_interface().unwrap()).iter().all(|d| d.name == "MAC" || d.name == "Link"));
    }

    #[test]
    fn figures_and_the_ten_minutes_agree() {
        assert_eq!(rate_parts(24_100_000.), ("24.1".into(), "MB/s".into()));
        assert_eq!(rate_parts(0.), ("0".into(), "B/s".into()));
        assert_eq!(rate_parts(124_600_000.).0, "124");
        let c = scenario("connected").unwrap();
        let s = series(&c, |s| s.rx_bps, c.throughput.rx_bps);
        assert_eq!((s.len(), s.last().copied().flatten()), (ashd_svc_network::LONG_LEN, Some(84_200_000.)));
        assert!(series(&NetworkState::default(), |s| s.rx_bps, 1.).is_empty(), "no history, no line");
    }

    #[test]
    fn vpn_and_profile_texts() {
        let v = scenario("vpn").unwrap();
        assert_eq!(vpn_texts(&v.vpns[1]), ("VPN wg0".into(), "Connected, 10.8.0.2".into()));
        assert_eq!(vpn_texts(&Vpn { default_route: true, ..v.vpns[1].clone() }).1, "Connected, 10.8.0.2, all traffic");
        assert_eq!(vpn_texts(&Vpn { connected: false, ..v.vpns[0].clone() }), ("VPN tailscale0".into(), "Off".into()));
        let n = scenario("nm").unwrap();
        let p = wired_profiles(&n, "enp5s0");
        assert_eq!(p.iter().map(|p| (p.id.as_str(), profile_text(p))).collect::<Vec<_>>(), [("Home", "DHCP".to_string()), ("Lab", "10.0.0.5/24".to_string())]);
        assert!(wired_profiles(&n, "eth9").is_empty());
    }

    #[test]
    fn countdown_seconds_round_up() {
        let now = Instant::now();
        assert_eq!(seconds_left(now + Duration::from_millis(12_300), now), 13);
        assert_eq!(seconds_left(now, now + Duration::from_secs(1)), 0);
    }

    #[test]
    fn static_editor_validation() {
        let ok = parse_static("enp5s0", "Lab", "10.0.0.5/24", "10.0.0.1", "1.1.1.1, 9.9.9.9").unwrap();
        assert_eq!((ok.prefix, ok.dns.len(), ok.gateway.is_some()), (24, 2, true));
        assert!(parse_static("e", "", "10.0.0.5/24", "", "").is_err());
        assert_eq!(parse_static("e", "x", "10.0.0.5", "", "").unwrap_err(), "The address must look like 10.0.0.5/24.");
        assert!(parse_static("e", "x", "10.0.0.5/24", "nope", "").is_err());
        assert!(parse_static("e", "x", "10.0.0.5/24", "", "1.1.1").unwrap_err().contains("1.1.1"));
        assert!(parse_static("e", "x", "10.0.0.5/24", "", "").unwrap().gateway.is_none());
    }
}
