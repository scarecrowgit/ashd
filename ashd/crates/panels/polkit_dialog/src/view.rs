//! The dialog card (board Polkit): 440 wide, padding 24. "NEEDS YOUR PASSWORD", polkit's message as
//! the heading, who asked; the user picker when there are several identities; the password field
//! (44 high) with what went wrong in words under it; Authenticate, Cancel and the "Details" link;
//! the details (action, program, process, then everything else polkit sent) under a hairline; the
//! line about waiting requests.

use gpui::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, deferred, div, prelude::FluentBuilder as _, px,
};
use ashd_svc_polkit::{AuthRequest, Phase, ProcessInfo, ProcessRole};
use ashd_tokens::metrics::{control, popup};
use ashd_ui::{Icon, icon, kit, spinner, theme};

use crate::{PolkitDialogPanel, asked_by, error_text, heading, primary_label, queue_label};

const PAD: f32 = 24.0;
/// Height of the password field and of the user picker.
const FIELD_H: f32 = 44.0;
/// Longer details scroll, so that the buttons stay on a small screen.
const DETAILS_MAX_H: f32 = 460.0;

pub(crate) fn render(
    p: &mut PolkitDialogPanel,
    req: Option<AuthRequest>,
    window: &mut Window,
    cx: &mut Context<PolkitDialogPanel>,
) -> AnyElement {
    // Full-output layer over the scrim: occluding it means a click outside the card never
    // reaches the modal host's dismiss handler — the dialog closes only via Cancel/Escape.
    let root = div().size_full().relative().flex().items_center().justify_center().occlude();
    let Some(req) = req else { return root.into_any_element() };
    let queue = p.ctx.services.polkit.state.read(cx).queue_len;
    let input_focused = p.state.input.read(cx).is_focused(window);

    let card = kit::popup(cx)
        .w(px(popup::DIALOG_W))
        .p(px(PAD))
        .track_focus(&p.state.focus)
        .key_context("PolkitDialog")
        .on_action(cx.listener(|this, _: &crate::EscapeRequest, _, cx| this.escape(cx)))
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            // Enter in the field is the field's Submit; this covers the dialog's own focus
            // (Retry after a helper failure).
            if ev.keystroke.key == "enter" && !this.state.input.read(cx).is_focused(window) {
                this.authenticate(cx);
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                // A click anywhere on the card closes the menu and gives the focus back
                // to where the phase wants it (the field while prompting).
                this.state.menu_open = false;
                this.state.focused = None;
                cx.notify();
            }),
        )
        .child(header(&req, cx))
        .when(req.identities.len() > 1, |d| d.child(user_field(p, &req, cx)))
        .child(password_field(p, &req, input_focused, cx))
        .child(actions(p, &req, cx))
        .when(p.state.details_open, |d| d.child(details(&req, cx)))
        .children(queue_label(queue).map(|q| kit::meta(q, cx).mt(px(16.))));
    root.child(card).into_any_element()
}

fn header(req: &AuthRequest, cx: &App) -> Div {
    div()
        .child(kit::label("Needs your password", cx))
        .child(kit::heading(heading(&req.message), cx).mt(px(10.)))
        .children(asked_by(&req.processes).map(|who| kit::body(who, cx).mt(px(6.)).text_color(theme(cx).fg_muted)))
}

/// Who authenticates, when polkit accepts several.
fn user_field(p: &PolkitDialogPanel, req: &AuthRequest, cx: &mut Context<PolkitDialogPanel>) -> Div {
    let muted = theme(cx).fg_muted;
    let enabled = req.phase != Phase::Checking;
    let current = req.selected_identity().map(|i| i.label()).unwrap_or_default();
    let open = p.state.menu_open && enabled;
    let field = kit::field(open, cx)
        .h(px(FIELD_H))
        .id("polkit-user")
        .child(kit::clip(div()).flex_1().child(current))
        .child(icon(if open { Icon::ChevronDown } else { Icon::ChevronRight }, 16.).text_color(muted));
    let field = if enabled {
        field.cursor_pointer().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(cx.listener(
            |this, _, _, cx| {
                this.state.menu_open = !this.state.menu_open;
                cx.notify();
            },
        ))
    } else {
        field.opacity(0.4)
    };
    let mut block = div().relative().mt(px(18.)).child(field);
    if open {
        // Part of the dialog, which has the light already.
        let mut list = kit::menu(cx)
            .lit(false)
            .w(px(popup::DIALOG_W - 2.0 - 2.0 * PAD))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (ix, ident) in req.identities.iter().enumerate() {
            let uid = ident.uid;
            list = list.child(
                kit::item(("polkit-identity", ix as u32), req.selected == Some(uid))
                    .icon(Icon::User)
                    .title(ident.label())
                    .on_click(cx.listener(move |this, _, _, cx| this.select_identity(uid, cx))),
            );
        }
        block = block.child(deferred(div().absolute().top(px(FIELD_H + 6.)).left_0().child(list)).with_priority(1));
    }
    block
}

fn password_field(p: &PolkitDialogPanel, req: &AuthRequest, focused: bool, cx: &App) -> Div {
    let muted = theme(cx).fg_muted;
    let prompting = req.phase == Phase::Prompting;
    let busy = matches!(req.phase, Phase::Checking | Phase::Starting);
    let field = kit::field(focused && prompting, cx)
        .h(px(FIELD_H))
        .child(div().flex().flex_1().min_w_0().child(p.state.input.clone()))
        .when(busy, |d| d.child(spinner(SharedString::from(format!("polkit-spin-{}", req.id)), 16., muted)))
        .when(req.phase == Phase::Unavailable, |d| d.opacity(0.4));
    let above = if req.identities.len() > 1 { 8. } else { 18. };
    div()
        .mt(px(above))
        .child(field)
        .children(req.error.as_deref().filter(|_| !busy).map(|e| kit::small(error_text(e).to_string(), cx).mt(px(10.))))
        .children(req.info.as_deref().map(|i| kit::small(i.trim_end().to_string(), cx).mt(px(10.))))
}

fn actions(p: &PolkitDialogPanel, req: &AuthRequest, cx: &mut Context<PolkitDialogPanel>) -> Div {
    let ready = matches!(req.phase, Phase::Prompting | Phase::Unavailable);
    // No keyboard focus on any of them: Enter belongs to the request (see the crate docs).
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .mt(px(18.))
        .child(
            kit::button("polkit-auth", primary_label(req.phase))
                .primary()
                .focusable(false)
                .disabled(!ready)
                .on_click(cx.listener(|this, _, _, cx| this.authenticate(cx))),
        )
        .child(kit::button("polkit-cancel", "Cancel").focusable(false).on_click(cx.listener(|this, _, _, cx| this.cancel(cx))))
        .child(
            kit::link("polkit-details", if p.state.details_open { "Hide details" } else { "Details" })
                .focusable(false)
                .ml_auto()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.state.details_open = !this.state.details_open;
                    cx.notify();
                })),
        )
}

/// A row of the details. Values wrap instead of being cut: this is what one says yes to.
fn row(key: impl Into<SharedString>, value: impl Into<SharedString>, cx: &App) -> Div {
    let key: SharedString = key.into();
    // A detail key polkit sent can be longer than the column.
    let name = kit::meta(key, cx).w(px(96.)).flex_none().line_height(px(20.));
    div()
        .flex()
        .items_start()
        .gap(px(12.))
        .min_h(px(control::FACT_H))
        .py(px(4.))
        .child(name)
        .child(kit::mono(value, cx).flex_1().min_w_0())
}

fn process_rows(p: &ProcessInfo, cx: &App) -> Vec<Div> {
    // The process the request is for has the board's names, the one that relayed it its own.
    let (program, pid) = match p.role {
        ProcessRole::Subject => ("Program", "Process"),
        ProcessRole::Caller => ("Asked through", "Its process"),
    };
    let known = p.exe.is_some() || p.comm.is_some();
    let mut rows = vec![
        row(program, if known { p.program() } else { "gone or not readable".into() }, cx),
        row(pid, p.pid.to_string(), cx),
    ];
    if let Some(cmd) = &p.cmdline {
        rows.push(row("Command", cmd.clone(), cx));
    }
    rows
}

fn details(req: &AuthRequest, cx: &App) -> impl IntoElement + use<> {
    let mut col = div().child(row("Action", req.action_id.clone(), cx));
    for p in &req.processes {
        col = col.children(process_rows(p, cx));
    }
    if !req.icon_name.is_empty() {
        col = col.child(row("Icon", req.icon_name.clone(), cx));
    }
    for (k, v) in &req.details {
        col = col.child(row(k.clone(), v.clone(), cx));
    }
    div()
        .id("polkit-details-list")
        .mt(px(18.))
        .pt(px(10.))
        .border_t_1()
        .border_color(theme(cx).line)
        .max_h(px(DETAILS_MAX_H))
        .overflow_y_scroll()
        .child(col)
}
