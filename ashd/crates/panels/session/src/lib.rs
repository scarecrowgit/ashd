//! The session menu (Lumen boards `Session`, `SmallPanels`).
//!
//! Owner: quick settings. Contract: ARCHITECTURE.md "Panels" — `SessionPanel` is registered
//! by `ashd-shell` with `reg.register::<SessionPanel>()`.
//!
//! 260 px wide, over the right end of the bar: the user, the host and its uptime, then Lock,
//! Suspend (only when logind says it can), Log out, Reboot, Shut down. Arrows and Enter, or the
//! letter on the keycap. The last three count down for ten seconds in the place of their row
//! (`ashd_panel_quick_settings::power`), another of them takes the countdown over; holding a row
//! for 600 ms skips it. Under `ASHD_FAKE_POWER=1` nothing is performed, only logged. `classic` is
//! the face of the theme `ash`.

mod classic;

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, AppContext as _, Context, ElementId, Entity, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    px,
};
use ashd_ipc::{PanelOp, Request, Response};
use ashd_panel_quick_settings::{
    identity::{Identity, read_proc_uptime},
    power::{HOLD_MS, Phase, PowerCountdown, PowerKind},
};
use ashd_shell_core::{ModalStyle, Panel, PanelContext, PanelId, Placement, Spot};
use ashd_svc_logind::LogindState;
use ashd_tokens::metrics::popup;
use ashd_ui::{Icon, kit::{self, KeyTone}, theme};

/// Height of a row (`.s-sess .s-item`).
const ROW_H: f32 = 44.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Lock,
    Suspend,
    Logout,
    Reboot,
    PowerOff,
}

impl Item {
    pub fn title(self) -> &'static str {
        match self {
            Item::Lock => "Lock",
            Item::Suspend => "Suspend",
            Item::Logout => "Log out",
            Item::Reboot => "Reboot",
            Item::PowerOff => "Shut down",
        }
    }
    pub fn icon(self) -> Icon {
        match self {
            Item::Lock => Icon::Lock,
            Item::Suspend => Icon::Moon,
            Item::Logout => Icon::Logout,
            Item::Reboot => Icon::Reboot,
            Item::PowerOff => Icon::Power,
        }
    }
    /// Single-letter accelerator.
    pub fn accelerator(self) -> &'static str {
        match self {
            Item::Lock => "l",
            Item::Suspend => "s",
            Item::Logout => "o",
            Item::Reboot => "r",
            Item::PowerOff => "d",
        }
    }
    fn power_kind(self) -> Option<PowerKind> {
        match self {
            Item::Logout => Some(PowerKind::Logout),
            Item::Reboot => Some(PowerKind::Reboot),
            Item::PowerOff => Some(PowerKind::PowerOff),
            _ => None,
        }
    }
}

/// The menu entries in order; Suspend is hidden when logind cannot suspend.
pub fn items(can_suspend: bool) -> Vec<Item> {
    [Item::Lock, Item::Suspend, Item::Logout, Item::Reboot, Item::PowerOff]
        .into_iter()
        .filter(|i| *i != Item::Suspend || can_suspend)
        .collect()
}

/// logind is there and refuses the action (polkit): the row stays, dimmed.
pub fn refused(item: Item, l: &LogindState) -> bool {
    l.available
        && match item {
            Item::Reboot => !l.can_reboot,
            Item::PowerOff => !l.can_power_off,
            _ => false,
        }
}

/// Selection after pressing up (`-1`) / down (`+1`), wrapping.
pub fn step_selection(selected: usize, len: usize, delta: i32) -> usize {
    if len == 0 {
        return 0;
    }
    (selected as i32 + delta).rem_euclid(len as i32) as usize
}

pub fn item_for_key(items: &[Item], key: &str) -> Option<usize> {
    items.iter().position(|i| i.accelerator() == key)
}

/// The buttons that were there are gone: cancelled, fired, or another row counts now.
fn buttons_left(before: Option<PowerKind>, now: Option<PowerKind>) -> bool {
    before.is_some() && before != now
}

pub struct SessionPanelState {
    focus: FocusHandle,
    selected: usize,
    identity: Identity,
    uptime_fallback: Option<Duration>,
    /// Whose "Now" and "Cancel" the last frame showed.
    buttons: Option<PowerKind>,
    pub countdown: Entity<PowerCountdown>,
}

pub struct SessionPanel {
    pub ctx: PanelContext,
    pub state: SessionPanelState,
}

impl SessionPanel {
    fn items(&self, cx: &gpui::App) -> Vec<Item> {
        items(self.ctx.services.logind.state.read(cx).can_suspend)
    }

    fn activate(&mut self, item: Item, cx: &mut Context<Self>) {
        if refused(item, self.ctx.services.logind.state.read(cx)) {
            return;
        }
        match item {
            Item::Lock => {
                if ashd_svc_logind::fake_power() {
                    tracing::warn!(target: "ashd::power", "ASHD_FAKE_POWER: lock requested (nothing is done)");
                } else if let Some(shell) = self.ctx.shell.entity() {
                    ashd_shell_core::dispatch(&shell.downgrade(), &Request::Lock, cx);
                }
                self.ctx.shell.close_modal(cx);
            }
            Item::Suspend => {
                if ashd_svc_logind::fake_power() {
                    tracing::warn!(target: "ashd::power", "ASHD_FAKE_POWER: suspend requested (nothing is done)");
                }
                self.ctx.services.logind.handle.suspend();
                self.ctx.shell.close_modal(cx);
            }
            Item::Logout | Item::Reboot | Item::PowerOff => {
                if let Some(kind) = item.power_kind() {
                    self.state.countdown.update(cx, |c, cx| c.begin(kind, cx));
                }
            }
        }
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.countdown.read(cx).active() {
            // Only "Now" and "Cancel" are left to the keyboard.
            match ev.keystroke.key.as_str() {
                "tab" if ev.keystroke.modifiers.shift => window.focus_prev(cx),
                "tab" | "down" | "right" => window.focus_next(cx),
                "up" | "left" => window.focus_prev(cx),
                _ => {}
            }
            return;
        }
        let items = self.items(cx);
        let m = &ev.keystroke.modifiers;
        match ev.keystroke.key.as_str() {
            "up" => self.state.selected = step_selection(self.state.selected, items.len(), -1),
            "down" => self.state.selected = step_selection(self.state.selected, items.len(), 1),
            "tab" => self.state.selected = step_selection(self.state.selected, items.len(), if m.shift { -1 } else { 1 }),
            "home" => self.state.selected = 0,
            "end" => self.state.selected = items.len().saturating_sub(1),
            "enter" | "space" => {
                if let Some(item) = items.get(self.state.selected).copied() {
                    self.activate(item, cx);
                }
            }
            key if !m.control && !m.alt && !m.platform => {
                if let Some(ix) = item_for_key(&items, key) {
                    self.state.selected = ix;
                    self.activate(items[ix], cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn row(&self, ix: usize, item: Item, cx: &mut Context<Self>) -> AnyElement {
        let off = refused(item, self.ctx.services.logind.state.read(cx));
        let row = kit::item(ElementId::from(("session-item", ix)), self.state.selected == ix)
            .min_h(px(ROW_H))
            .icon(item.icon())
            .title(item.title())
            .disabled(off)
            .child(kit::keycap(item.accelerator().to_uppercase(), KeyTone::Subtle, cx))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered && this.state.selected != ix {
                    this.state.selected = ix;
                    cx.notify();
                }
            }));
        let Some(kind) = item.power_kind().filter(|_| !off) else {
            return row.on_click(cx.listener(move |this, _, _, cx| this.activate(item, cx))).into_any_element();
        };
        let c = self.state.countdown.clone();
        let held = c.read(cx).holding().filter(|(k, _)| *k == kind);
        let (down, up, up_out, click) = (c.clone(), c.clone(), c.clone(), c);
        div()
            .id(ElementId::from(("session-hold", ix)))
            .relative()
            .flex_none()
            .child(row)
            // Between the round corners of the row: GPUI clips to rectangles.
            .children(held.map(|(_, gen_)| {
                div().absolute().left(px(6.)).right(px(6.)).bottom_0().h(px(2.)).with_animation(
                    SharedString::from(format!("session-hold-{gen_}")),
                    Animation::new(Duration::from_millis(HOLD_MS)),
                    |el, d| el.child(kit::hold_line(d)),
                )
            }))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| down.update(cx, |c, cx| c.press(kind, cx)))
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up.update(cx, |c, cx| c.release(cx)))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| up_out.update(cx, |c, cx| c.release(cx)))
            .on_click(move |_, _, cx| click.update(cx, |c, cx| c.click(kind, cx)))
            .into_any_element()
    }
}

impl Panel for SessionPanel {
    const ID: PanelId = PanelId("session");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle::PLAIN);
    const CLASSIC_STYLE: Option<ModalStyle> = Some(ModalStyle::SCRIM);
    const ANCHORS: &'static [&'static str] = &[ashd_shell_core::anchors::names::SESSION];

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        cx.observe(&ctx.services.logind.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.sysinfo.state, |_, _, cx| cx.notify()).detach();
        let countdown = cx.new(|cx| PowerCountdown::new(ctx.clone(), cx));
        cx.observe(&countdown, |this: &mut Self, c, cx| {
            // The block stands where its row was; the selection stays on it.
            if let Some(kind) = c.read(cx).kind()
                && let Some(ix) = this.items(cx).iter().position(|i| i.power_kind() == Some(kind))
            {
                this.state.selected = ix;
            }
            cx.notify();
        })
        .detach();
        let state = SessionPanelState {
            focus: cx.focus_handle(),
            selected: 0,
            identity: Identity::current(),
            uptime_fallback: None,
            buttons: None,
            countdown,
        };
        Self { ctx, state }
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        let Request::Session { op } = request else { return None };
        let open = self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID);
        match (op, open) {
            (PanelOp::Open, _) | (PanelOp::Toggle, false) => self.ctx.shell.open_modal(Self::ID, None, cx),
            (PanelOp::Close, _) | (PanelOp::Toggle, true) => self.ctx.shell.close_modal(cx),
        }
        Some(Response::Ok)
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.focus.focus(window, cx);
        self.state.selected = 0;
        self.state.identity = Identity::current();
        let task = cx.background_executor().spawn(async { read_proc_uptime() });
        cx.spawn(async move |this, cx| {
            let up = task.await;
            this.update(cx, |this, cx| {
                this.state.uptime_fallback = up;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn on_close(&mut self, cx: &mut Context<Self>) {
        self.state.countdown.update(cx, |c, cx| c.reset(cx));
        self.state.selected = 0;
    }
}

impl Render for SessionPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl SessionPanel {
    pub(crate) fn render_lumen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let sysinfo_uptime = self.ctx.services.sysinfo.state.read(cx).uptime;
        let up = if sysinfo_uptime > Duration::ZERO { Some(sysinfo_uptime) } else { self.state.uptime_fallback };
        let countdown = self.state.countdown.clone();
        let counting = countdown.read(cx).kind();
        // "Now" and "Cancel" stand in the block of one row while it counts. When they go, or
        // another row takes over, the keyboard focus must not go with them: Escape would be dead.
        let buttons = match countdown.read(cx).phase() {
            Phase::Counting { kind, .. } => Some(kind),
            Phase::Idle | Phase::Done(_) => None,
        };
        if buttons_left(self.state.buttons, buttons) {
            self.state.focus.focus(window, cx);
        }
        self.state.buttons = buttons;

        let id = &self.state.identity;
        let head = div()
            .pt(px(8.))
            .px(px(12.))
            .pb(px(12.))
            .child(kit::clip(kit::body(id.user.clone(), cx).text_color(t.strong).font_weight(FontWeight::MEDIUM)))
            .child(kit::clip(kit::meta(id.place(up), cx)));
        let rows: Vec<AnyElement> = self
            .items(cx)
            .into_iter()
            .enumerate()
            .map(|(ix, item)| if counting.is_some() && item.power_kind() == counting { countdown.clone().into_any_element() } else { self.row(ix, item, cx) })
            .collect();
        let menu = kit::popup(cx)
            .track_focus(&self.state.focus)
            .key_context("SessionMenu")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.on_key(ev, window, cx)))
            .p(px(8.))
            .child(head)
            .children(rows);
        div().size_full().relative().child(self.ctx.shell.popup_place(Spot::Right, popup::SESSION_W, cx).put(menu))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suspend_is_hidden_when_logind_cannot_suspend() {
        let with = items(true);
        let without = items(false);
        assert_eq!(with, [Item::Lock, Item::Suspend, Item::Logout, Item::Reboot, Item::PowerOff]);
        assert_eq!(without, [Item::Lock, Item::Logout, Item::Reboot, Item::PowerOff]);
    }

    #[test]
    fn selection_wraps() {
        assert_eq!(step_selection(0, 4, -1), 3);
        assert_eq!(step_selection(3, 4, 1), 0);
        assert_eq!(step_selection(1, 4, 1), 2);
        assert_eq!(step_selection(0, 0, 1), 0);
    }

    #[test]
    fn accelerators_are_unique_and_resolve_against_the_visible_items() {
        let all = items(true);
        let mut keys: Vec<_> = all.iter().map(|i| i.accelerator()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), all.len());
        // a hidden entry's accelerator does nothing
        assert_eq!(item_for_key(&items(false), "s"), None);
        assert_eq!(item_for_key(&items(false), "d"), Some(3));
        assert_eq!(item_for_key(&items(true), "o"), Some(2));
    }

    #[test]
    fn what_ends_the_session_goes_through_the_countdown() {
        assert_eq!(Item::Reboot.power_kind(), Some(PowerKind::Reboot));
        assert_eq!(Item::PowerOff.power_kind(), Some(PowerKind::PowerOff));
        assert_eq!(Item::Lock.power_kind(), None);
        assert_eq!(Item::Suspend.power_kind(), None);
        assert_eq!(Item::Logout.power_kind(), Some(PowerKind::Logout), "Session: ten seconds as well");
    }

    #[test]
    fn the_menu_takes_the_keyboard_back_from_buttons_that_go() {
        let (off, out) = (Some(PowerKind::PowerOff), Some(PowerKind::Logout));
        assert!(buttons_left(off, None), "cancelled, or \"Now\"");
        assert!(buttons_left(off, out), "another row took over");
        assert!(!buttons_left(off, off) && !buttons_left(None, off) && !buttons_left(None, None));
    }

    #[test]
    fn a_row_logind_refuses_is_off() {
        let mut l = LogindState { available: true, can_reboot: false, can_power_off: true, ..Default::default() };
        assert!(refused(Item::Reboot, &l) && !refused(Item::PowerOff, &l) && !refused(Item::Logout, &l));
        l.available = false;
        assert!(!refused(Item::Reboot, &l), "no logind, no answer: let it be tried");
    }
}
