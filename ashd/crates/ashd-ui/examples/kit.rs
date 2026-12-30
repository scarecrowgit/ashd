//! Every piece of the Lumen kit (`ashd_ui::kit`, `light`, `chart`) in every state, in an ordinary
//! window. Run it ONLY in the nested session (`cargo xtask nested run --size 1920x2130 -- …/kit`),
//! never on the live desktop.
//!
//! `KIT_PAGE=1` stands next to the design's Rules board: the light section at the same place and
//! size, then text and controls. `KIT_PAGE=2`: rows, popups, toasts, charts, icons.
//! `KIT_PAGE=3`: the controls alone, for trying them out at 1920x1080.
//! `KIT_THEME=lumen|ash`. Keys: `1` `2` `3` pages, `t` theme, `m` reduced motion, `r` light up again,
//! Tab / arrows through the controls.

use gpui::{
    AnyElement, App, Bounds, Context, Div, FocusHandle, FontWeight, IntoElement, KeyDownEvent, ParentElement as _, Render,
    Styled as _, Window, WindowBounds, WindowOptions, div, point, prelude::*, px, size,
};
use ashd_tokens::{ThemeName, metrics::radius};
use ashd_ui::{
    Edge, Icon, TextInput, anim, icon,
    kit::{self, KeyTone},
    light_chart, light_line, lined, lit, lit_edge, open_line, row_tick, set_theme, shares, spectrum_bar, theme, tick,
};

struct Kit {
    focus: FocusHandle,
    page: u8,
    theme: ThemeName,
    /// Bumped to light everything up again.
    round: u32,
    on: [bool; 4],
    checks: [bool; 3],
    choice: usize,
    pick: usize,
    tab: usize,
    volume: f32,
    input: gpui::Entity<TextInput>,
}

type Cx<'a> = Context<'a, Kit>;

fn col() -> Div {
    div().flex().flex_col().flex_1().min_w(px(0.))
}

fn row() -> Div {
    div().flex().items_center().gap(px(12.))
}

fn caption(text: &str, cx: &App) -> Div {
    kit::label(text.to_string(), cx).mb(px(10.))
}

/// `.r-box` of the Rules board: 528×220 with a hairline and radius 14.
fn sample(name: &str, text: &str, inside: impl IntoElement, cx: &App) -> Div {
    let t = theme(cx);
    col()
        .child(
            div()
                .relative()
                .h(px(220.))
                .border_1()
                .border_color(t.line)
                .rounded(px(radius::popup()))
                .overflow_hidden()
                .child(inside),
        )
        .child(kit::heading(name.to_string(), cx).mt(px(20.)))
        .child(kit::body(text.to_string(), cx).text_color(t.fg_muted).line_height(px(21.)).mt(px(6.)))
}

fn at(x: f32, y: f32) -> Div {
    div().absolute().left(px(x)).top(px(y))
}

fn section(name: &str, cx: &App) -> Div {
    kit::title(name.to_string(), cx).mt(px(44.)).mb(px(20.))
}

impl Kit {
    fn light(&mut self, cx: &mut Cx) -> Div {
        let t = theme(cx).clone();
        let win = |w: f32, h: f32| div().w(px(w)).h(px(h)).bg(t.bg).border_1();
        let round = self.round;
        let rainbow = at(156., 46.).child(lit(0., win(220., 128.).border_color(gpui::transparent_black())).key(("win", round)));
        let line = div()
            .child(at(40., 58.).child(win(180., 116.).border_color(t.line)))
            .child(at(232., 58.).child(lit(0., win(200., 116.).border_color(gpui::transparent_black())).key(("win2", round))))
            .child(at(444., 58.).child(win(100., 116.).border_color(t.line)));
        let list = lined(at(152., 40.).w(px(210.)).h(px(138.)), Edge::Right, cx).children(
            ["Home", "nixos-setup", "projects", "Meetings"].into_iter().enumerate().map(|(i, n)| {
                div()
                    .id(n)
                    .relative()
                    .h(px(30.))
                    .line_height(px(30.))
                    .text_color(if i == 1 { t.strong } else { t.fg_muted })
                    .child(n)
                    .child(row_tick(i == 1, 18., cx))
            }),
        );
        let edge = at(116., 54.)
            .w(px(300.))
            .h(px(112.))
            .px(px(19.))
            .py(px(17.))
            .bg(t.surface)
            .border_1()
            .border_color(gpui::transparent_black())
            .rounded(px(radius::popup()))
            .child(kit::heading("Delete 4 items for good?", cx))
            .child(kit::small("They skip the trash.", cx).mt(px(6.)))
            .child(lit_edge(radius::popup()));
        let now = at(86., 70.).child(
            kit::now_card(cx)
                .w(px(360.))
                .px(px(18.))
                .py(px(16.))
                .child(kit::now_strong(kit::body("The disk is almost full", cx).font_weight(FontWeight::MEDIUM), cx))
                .child(kit::now_text("412 MB left. Builds will start to fail.", cx).mt(px(2.))),
        );
        let prism = |i: usize| t.spectrum_at(ashd_tokens::SPECTRUM_STOPS[i]);
        let values = at(120., 64.)
            .w(px(290.))
            .child(light_line(0.44).key("a"))
            .child(div().mt(px(30.)).flex().child(kit::slider("drag", self.volume).on_change(cx.listener(|this, v: &f32, _, cx| {
                this.volume = *v;
                cx.notify();
            }))))
            .child(div().mt(px(38.)).child(shares((0..5).map(|i| ([54., 25., 11., 8., 2.][i], prism(i))), None)));
        div()
            .flex()
            .flex_col()
            .gap(px(56.))
            .child(
                div()
                    .flex()
                    .gap(px(64.))
                    .child(sample("Rainbow: you are here", "One at a time. A ring of 1.5 px, 80% at the top and 28% at the bottom, and a blur of 18 px at 30%.", rainbow, cx))
                    .child(sample("The same next to windows", "The white line itself is drawn by the compositor.", line, cx))
                    .child(sample("White tick: the choice inside", "2 by 18 px, standing on the hairline of a sidebar or a list, 2 by 20 px on the rail.", list, cx)),
            )
            .child(
                div()
                    .flex()
                    .gap(px(64.))
                    .child(sample("White edge: a dialog inside a window", "The window keeps the rainbow, the dialog gets a lit top edge.", edge, cx))
                    .child(sample("White card: it needs you now", "The only filled card. There is no red and no green: the words say what is wrong.", now, cx))
                    .child(sample("Light line: a value", "2 px, from dim to white. A value you can drag ends in a white node. A whole cut into shares is 6 px with gaps of 3.", values, cx)),
            )
    }

    fn text(&self, cx: &App) -> Div {
        col()
            .gap(px(8.))
            .child(caption("text", cx))
            .child(kit::display("Display 40", cx))
            .child(kit::title("Title 26, how should it look?", cx))
            .child(kit::heading("Heading 18, Restart the network", cx))
            .child(kit::lead("Lead 15, nixos-rebuild finished", cx))
            .child(kit::body("Body 14, Took 48 s. 3 services restarted.", cx))
            .child(kit::small("Small 13, They skip the trash.", cx))
            .child(kit::meta("Meta 13, 2 more requests are waiting.", cx))
            .child(kit::mono("Mono 13, /run/current-system/sw/bin", cx))
            .child(kit::num("Num 12, 14:51  1 Gb/s  84%", cx))
            .child(kit::label("Label 11", cx))
            .child(row().child(kit::clip(kit::body("A long name that does not fit its row and ends in an ellipsis", cx)).flex_1()).child(kit::meta("12 min", cx)).w(px(260.)))
            .child(
                kit::body("", cx)
                    .text_color(theme(cx).fg_muted)
                    .child(kit::matched("nixos-rebuild switch", &kit::match_runs("nixos-rebuild switch", &[0, 1, 2, 6, 7]), cx)),
            )
    }

    fn controls(&mut self, cx: &mut Cx) -> Div {
        let noop = |_: &gpui::ClickEvent, _: &mut Window, _: &mut App| {};
        let toggle = |i: usize, this: &Self, cx: &mut Cx| {
            kit::toggle(("t", i), this.on[i]).on_change(cx.listener(move |this, v: &bool, _, cx| {
                this.on[i] = *v;
                cx.notify();
            }))
        };
        let toggles = row().children((0..2).map(|i| toggle(i, self, cx))).child(kit::toggle("dis", true).disabled(true)).child(kit::toggle("dis2", false).disabled(true));
        let checks = row().gap(px(22.)).children(["Shell", "kitty", "nvim"].into_iter().enumerate().map(|(i, n)| {
            kit::check(n, n, self.checks[i]).locked(i == 0).on_change(cx.listener(move |this, v: &bool, _, cx| {
                this.checks[i] = *v;
                cx.notify();
            }))
        }));
        let choices = div().w(px(360.)).children([("WH-1000XM5", "84%"), ("Built-in speakers", "")].into_iter().enumerate().map(|(i, (n, v))| {
            kit::choice(n, n, self.choice == i).line(i > 0).trailing(kit::num(v, cx)).on_choose(cx.listener(move |this, _, _, cx| {
                this.choice = i;
                cx.notify();
            }))
        }));
        let pick = kit::pick("mode", self.pick).items(["Saver", "Balanced", "Performance"]).w(px(360.)).on_pick(cx.listener(|this, i: &usize, _, cx| {
            this.pick = *i;
            cx.notify();
        }));
        let bare = kit::pick("kind", self.pick)
            .bare()
            .icon_item(Icon::Crop, "Region")
            .icon_item(Icon::Window, "Window")
            .icon_item(Icon::Monitor, "Screen")
            .on_pick(cx.listener(|this, i: &usize, _, cx| {
                this.pick = *i;
                cx.notify();
            }));
        col()
            .gap(px(16.))
            .child(caption("buttons and fields", cx))
            .child(
                row()
                    .gap(px(8.))
                    .child(kit::button("a", "Authenticate").primary().on_click(noop))
                    .child(kit::button("b", "Cancel").on_click(noop))
                    .child(kit::button("c", "Disabled").disabled(true))
                    .child(kit::icon_button("send", Icon::ArrowUp).primary().on_click(noop)),
            )
            .child(
                row()
                    .gap(px(8.))
                    .child(kit::button("d", "Paste").primary().small().on_click(noop))
                    .child(kit::button("e", "Pin").small().on_click(noop))
                    .child(kit::button("f", "Remove").small().icon(Icon::Trash).on_click(noop))
                    .child(kit::close_button("x").on_click(noop))
                    .child(kit::link("l", "Hide details").on_click(noop))
                    .child(kit::icon_button("play", Icon::Pause).primary().round().size(px(48.)).on_click(noop)),
            )
            .child(div().w(px(360.)).child(kit::field(false, cx).child(div().flex_1().child(self.input.clone()))))
            .child(div().w(px(360.)).child(kit::field(true, cx).child("focused")))
            .child(div().w(px(80.)).child(kit::field_small(false, cx).child("23:00")))
            .child(toggles)
            .child(checks)
            .child(choices)
            .child(pick)
            .child(bare)
    }

    fn values(&mut self, cx: &mut Cx) -> Div {
        let vol = self.volume;
        let set = cx.listener(|this, v: &f32, _, cx| {
            this.volume = *v;
            cx.notify();
        });
        col()
            .gap(px(14.))
            .child(caption("values", cx))
            .child(div().w(px(360.)).child(kit::slider_row(Icon::Volume, kit::slider("vol", vol).on_change(set), format!("{:.0}", vol * 100.), cx)))
            .child(div().w(px(360.)).child(kit::slider_row(Icon::Sun, kit::slider("off", 0.4).disabled(true), "40", cx)))
            .child(div().w(px(360.)).child(kit::usage("Display", 0.44, "4.1 W", cx)).child(kit::usage("Processor", 0.2, "2.0 W", cx)))
            .child(kit::osd(cx).child(icon(Icon::Volume, 20.)).child(div().flex_1().child(light_line(0.853).node(10.).mark(2. / 3.).key("osd"))).child(kit::num("128", cx).text_size(px(13.))))
            .child(row().child(caption("spectrum", cx).mb(px(0.))).child(spectrum_bar(16., 4., 2.)).child(spectrum_bar(120., 6., 3.)).child(tick(18., cx)))
            .child(
                row()
                    .child(caption("open line", cx).mb(px(0.)))
                    .child(lined(div().w(px(160.)), Edge::Top, cx).child(div().id("open").relative().ml(px(40.)).w(px(60.)).h(px(24.)).child(open_line(true, cx)))),
            )
            .child(
                row()
                    .gap(px(8.))
                    .child(kit::keycap("Enter", KeyTone::Subtle, cx))
                    .child(kit::keycap("Ctrl+Q", KeyTone::Ink, cx))
                    .child(kit::keycap("Super", KeyTone::Strong, cx)),
            )
            .child(kit::key_hints([(&["←", "→"][..], "Try"), (&["Enter"][..], "Keep"), (&["Esc"][..], "Go back")], cx))
            .child(div().w(px(200.)).flex().child(kit::tip("Files", Some("Super+E".into()), cx)))
    }

    fn page_one(&mut self, cx: &mut Cx) -> Div {
        let t = theme(cx).clone();
        div()
            .size_full()
            .px(px(96.))
            .pt(px(72.))
            .flex()
            .flex_col()
            .child(kit::display("How it is built", cx))
            .child(kit::body("The kit in this theme, next to the Rules board.", cx).text_size(px(16.)).line_height(px(24.)).text_color(t.fg_muted).mt(px(10.)))
            .child(kit::title("Light", cx).mt(px(56.)).mb(px(26.)))
            .child(self.light(cx))
            .child(section("Pieces", cx))
            .child(div().flex().gap(px(64.)).child(self.text(cx)).child(self.controls(cx)).child(self.values(cx)))
    }

    /// The controls at the top of the screen, for a session of ordinary height.
    fn page_three(&mut self, cx: &mut Cx) -> Div {
        div()
            .size_full()
            .p(px(48.))
            .flex()
            .gap(px(64.))
            .child(self.controls(cx))
            .child(self.values(cx))
            .child(
                col().gap(px(40.)).child(self.settings(cx)).child(
                    light_chart("live", (0..21).map(|i| Some(12. + 10. * (i as f32 * 0.7).sin()))).unit("MB/s").ends("10 min ago", "now").w(px(360.)),
                ),
            )
    }

    fn settings(&mut self, cx: &mut Cx) -> AnyElement {
        let names = [
            (Icon::Ethernet, "Ethernet", "Home, 1 Gb/s", true),
            (Icon::Wifi, "Wi-Fi", "Off", true),
            (Icon::Bell, "Do not disturb", "Weeknights from 23:00", false),
        ];
        let rows: Vec<_> = names
            .into_iter()
            .enumerate()
            .map(|(i, (ic, n, s, opens))| {
                let r = kit::setting(n, n).icon(ic).sub(s).line(i > 0).control(kit::toggle(("s", i), self.on[i]).on_change(cx.listener(
                    move |this, v: &bool, _, cx| {
                        this.on[i] = *v;
                        cx.notify();
                    },
                )));
                if opens { r.on_open(|_, _, _| {}) } else { r }
            })
            .collect();
        let vol = self.volume;
        kit::popup(cx)
            .key(("qs", self.round))
            .w(px(400.))
            .pt(px(5.))
            .pb(px(11.))
            .children(rows)
            .child(kit::rule(cx).mt(px(7.)).mb(px(8.)))
            .child(div().px(px(20.)).child(kit::slider_row(Icon::Volume, kit::slider("v2", vol), format!("{:.0}", vol * 100.), cx)))
            .into_any_element()
    }

    fn dialogs(&mut self, cx: &mut Cx) -> [AnyElement; 3] {
        let t = theme(cx).clone();
        let ask = kit::popup(cx)
            .key(("ask", self.round))
            .w(px(440.))
            .p(px(23.))
            .child(kit::label("Needs your password", cx))
            .child(kit::heading("Restart the network service", cx).mt(px(10.)))
            .child(kit::body("nm-connection-editor wants to manage NetworkManager.", cx).text_color(t.fg_muted).mt(px(6.)))
            .child(kit::field(false, cx).h(px(44.)).mt(px(18.)).text_color(t.subtle).child("Password for vxwwx"))
            .child(
                row()
                    .gap(px(8.))
                    .mt(px(18.))
                    .child(kit::button("ok", "Authenticate").primary())
                    .child(kit::button("no", "Cancel"))
                    .child(kit::link("more", "Hide details").ml_auto()),
            )
            .child(
                kit::facts([("Action", "org.freedesktop.systemd1.manage-units"), ("Program", "/run/current-system/sw/bin/nm-connection-editor-long"), ("Process", "48213")], cx)
                    .mt(px(18.))
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(t.line),
            )
            .child(kit::meta("2 more requests are waiting.", cx).mt(px(16.)));
        let battery = kit::now_card(cx)
            .w(px(440.))
            .p(px(24.))
            .child(kit::now_strong(kit::display("3%", cx), cx))
            .child(kit::now_strong(kit::heading("Sleeping in 52 s", cx), cx).mt(px(14.)))
            .child(kit::now_text("Plug in a charger to stop this.", cx).text_size(px(14.)).mt(px(4.)))
            .child(div().mt(px(18.)).mb(px(20.)).child(light_line(0.86).on_white().key("bat")))
            .child(row().gap(px(8.)).child(kit::button("sleep", "Sleep now").primary().on_white()).child(kit::button("hib", "Hibernate").on_white()));
        let menu = kit::menu(cx)
            .key(("menu", self.round))
            .child(kit::item("m0", true).icon(Icon::Plus).title("New window").trailing("Middle click"))
            .child(kit::item("m1", false).icon(Icon::Pin).title("Unpin from the dock"))
            .child(kit::item("m2", false).icon(Icon::Close).title("Close 4 windows"))
            .child(kit::item("m3", false).icon(Icon::Lock).title("Not now").disabled(true));
        [ask.into_any_element(), battery.into_any_element(), menu.into_any_element()]
    }

    fn page_two(&mut self, cx: &mut Cx) -> Div {
        let t = theme(cx).clone();
        let [ask, battery, menu] = self.dialogs(cx);
        let settings = self.settings(cx);
        let tab = self.tab;
        let list = kit::popup(cx)
            .key(("list", self.round))
            .w(px(520.))
            .overflow_hidden()
            .child(
                kit::head_lined(cx).min_h(px(48.)).child(icon(Icon::Search, 18.)).child(kit::body("What did you copy?", cx).flex_1().text_color(t.subtle)).child(
                    kit::tabs("tabs", tab).items(["All", "Text", "Images"]).on_pick(cx.listener(|this, i: &usize, _, cx| {
                        this.tab = *i;
                        cx.notify();
                    })),
                ),
            )
            .child(
                div()
                    .p(px(8.))
                    .child(kit::item("c0", true).icon(Icon::Code).title("nixos-rebuild switch --flake .#forge --show-trace --verbose --impure").trailing("1 min"))
                    .child(kit::item("c1", false).icon(Icon::CIRCLE).title("#5B9DFF").trailing("4 min"))
                    .child(kit::item("c2", false).icon(Icon::Image).title("Screenshot, 1920 × 1080").trailing("12 min")),
            )
            .child(row().h(px(56.)).px(px(20.)).border_t_1().border_color(t.line).child(kit::button("paste", "Copy").primary().small()).child(kit::button("pin", "Pin").small()));
        let empty = kit::popup(cx).key(("empty", self.round)).w(px(340.)).child(kit::empty("Nothing playing", "Start something and it shows up here.", cx).child(kit::button("open", "Open Spotify").mt(px(20.))));
        let plain = kit::popup(cx).lit(false).w(px(268.)).child(kit::head("No light", cx)).child(div().px(px(8.)).pb(px(8.)).child(kit::item("p", false).title("A rail flyout")));
        let toasts = col()
            .flex_none()
            .w(px(380.))
            .gap(px(8.))
            .child(kit::toast_tail("15 more", cx).child(kit::link("all", "Show all")))
            .child(
                kit::toast("t1", "nixos-rebuild finished")
                    .from(icon(Icon::AppKitty, 18.), "kitty")
                    .time("now")
                    .text("Took 48 s. 3 services restarted.")
                    .action(kit::button("so", "Show output"))
                    .left(0.35)
                    .on_close(|_, _, _| {}),
            )
            .child(
                kit::toast("t2", "Vera")
                    .from(icon(Icon::AppAyugram, 18.), "AyuGram")
                    .time("now")
                    .text("The light should land on the corner of the window, not on its middle.")
                    .action(kit::button("re", "Reply"))
                    .action(kit::button("mr", "Mark as read"))
                    .left(0.82),
            )
            .child(
                kit::toast("t3", "The disk is almost full")
                    .now(true)
                    .from(icon(Icon::Window, 18.), "System")
                    .time("14:51")
                    .text("412 MB left on /. Builds will start to fail.")
                    .action(kit::button("cl", "Clean the Nix store").primary())
                    .action(kit::button("la", "Later")),
            )
            .child(kit::toast_line("n1", icon(Icon::Ethernet, 20.), "Connected to Home", "1 Gb/s", Some(0.7), cx))
            .child(kit::toast_line("n2", icon(Icon::EthernetOff, 20.), "The cable is out", "Trying Wi-Fi", Some(0.9), cx));
        let pts = [2., 3., 2., 4., 9., 14., 22., 24., 18., 21., 26., 24., 19., 8., 4., 5., 12., 22., 27., 25., 24.];
        let up = [1., 1., 2., 2., 3., 5., 6., 4., 3., 6., 7., 6., 4., 2., 1., 1., 3., 5., 6., 6., 5.];
        let charts = col()
            .flex_none()
            .w(px(360.))
            .gap(px(28.))
            .child(light_chart("c1", pts.map(Some)).second(up.map(Some)).unit("MB/s").ends("10 min ago", "now"))
            .child(light_chart("c2", pts.map(Some)).at(0.6).unit("%").ends("00:00", "24:00").height(96.))
            .child(light_chart("c3", pts.iter().enumerate().map(|(i, v)| (!(6..9).contains(&i)).then_some(*v))).ends("with a gap", "now"));
        let icons = div().flex().flex_wrap().gap(px(18.)).text_color(t.code).children(
            [
                Icon::Prism, Icon::Search, Icon::Folder, Icon::AppKitty, Icon::AppZen, Icon::AppObsidian, Icon::AppMail, Icon::AppDiscord,
                Icon::AppAyugram, Icon::AppSpotify, Icon::AppPlayer, Icon::AppClaude, Icon::AppTaskMonitor, Icon::MODE_STRIP, Icon::MODE_CANVAS,
                Icon::Scratchpad, Icon::Shuffle, Icon::SkipBack, Icon::SkipForward, Icon::Repeat, Icon::CIRCLE,
            ]
            .map(|i| icon(i, 20.).text_color(t.code)),
        );
        div()
            .size_full()
            .px(px(76.))
            .pt(px(64.))
            .flex()
            .flex_col()
            .gap(px(64.))
            .child(div().flex().items_start().gap(px(72.)).child(settings).child(ask).child(battery))
            .child(div().flex().items_start().gap(px(72.)).child(list).child(menu).child(empty).child(plain))
            .child(div().flex().items_start().gap(px(72.)).child(toasts).child(charts).child(col().gap(px(24.)).child(caption("icons", cx)).child(icons)))
    }
}

impl Render for Kit {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let page = match self.page {
            2 => self.page_two(cx),
            3 => self.page_three(cx),
            _ => self.page_one(cx),
        };
        kit::focus_scope(
            div()
                .size_full()
                .bg(t.bg)
                .text_color(t.fg)
                .font_family(t.font_sans.clone())
                .text_size(px(14.))
                .line_height(px(20.))
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    match ev.keystroke.key.as_str() {
                        "1" => this.page = 1,
                        "2" => this.page = 2,
                        "3" => this.page = 3,
                        "t" => {
                            this.theme = this.theme.next();
                            set_theme(this.theme, true, cx);
                        }
                        "m" => anim::set_reduced_motion(!anim::reduced_motion(), cx),
                        "r" => this.round += 1,
                        _ => return,
                    }
                    window.refresh();
                    cx.notify();
                })),
        )
        .child(page)
    }
}

fn main() {
    if std::env::var_os("ASHD_NESTED").is_none() {
        eprintln!("the kit gallery runs in the nested session only (cargo xtask nested run -- …)");
        std::process::exit(2);
    }
    gpui_platform::application().with_assets(ashd_ui::Assets).run(|cx: &mut App| {
        let var = |k: &str| std::env::var(k).ok();
        let name = var("KIT_THEME").and_then(|v| v.parse().ok()).unwrap_or(ThemeName::Lumen);
        let page = var("KIT_PAGE").and_then(|v| v.parse().ok()).unwrap_or(1);
        ashd_ui::init(name, cx);
        let num = |k: &str, d: f32| var(k).and_then(|v| v.parse().ok()).unwrap_or(d);
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(num("KIT_W", 1920.)), px(num("KIT_H", 2130.))) };
        cx.open_window(
            WindowOptions { titlebar: None, window_bounds: Some(WindowBounds::Fullscreen(bounds)), app_id: Some("kit".into()), ..Default::default() },
            |window, cx| {
                cx.new(|cx| {
                    let focus = cx.focus_handle();
                    focus.focus(window, cx);
                    Kit {
                        focus,
                        page,
                        theme: name,
                        round: 0,
                        on: [true, false, false, true],
                        checks: [true, true, false],
                        choice: 0,
                        pick: 1,
                        tab: 0,
                        volume: 0.62,
                        input: cx.new(|cx| TextInput::new("Password for vxwwx", cx)),
                    }
                })
            },
        )
        .expect("a window");
    });
}
