//! Polkit authentication dialog (board Polkit) for the built-in agent (`ashd-svc-polkit`).
//!
//! Owner: polkit. Contract: ARCHITECTURE.md "Panels" — `PolkitDialogPanel` is registered by
//! `ashd-shell` with `reg.register::<PolkitDialogPanel>()`.
//!
//! A modal over the scrim, centred, 440 px. It opens by itself while the service has
//! a pending request (one at a time; "2 more requests are waiting." when more are queued) and
//! cannot be dismissed by clicking outside: Escape or Cancel cancel the request (so does
//! anything else that closes the modal — `ashd dismiss`, a popup opening; the critical-battery
//! card only sets it aside, `ModalRank`). It shows
//! exactly what polkit sent: the message is the heading, the program that asked is named under
//! it, and "Details" has the action id, the requesting processes (`polkit.subject-pid` /
//! `polkit.caller-pid` resolved from `/proc` by the service) and every detail key.
//!
//! The password field is the kit's `TextInput` in masked mode: the typed text lives only
//! in a `Zeroizing` buffer, is moved out on submit (the field is empty from then on) and
//! wiped on cancel / close. Enter = Authenticate. While the helper checks, a spinner
//! shows and the inputs are disabled (focus leaves the field); a wrong password brings
//! the line "That was not it. Try again." and the focus back into the cleared field. Whether a
//! password was right is only ever the service's word: the dialog closes when the request is gone.
//! Its buttons take no keyboard focus: Enter always answers the request, Escape always cancels.

mod classic;
mod view;

use std::collections::HashSet;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, IntoElement, KeyBinding, Render, Window, actions,
};
use ashd_shell_core::{ModalRank, ModalStyle, Panel, PanelContext, PanelId, Placement};
use ashd_svc_polkit::{AuthRequest, Phase, ProcessInfo, ProcessRole};
use ashd_ui::{Design, TextInput, TextInputEvent, theme};

actions!(polkit_dialog, [EscapeRequest]);

/// Where keyboard focus belongs for a phase: the field while a prompt is open, the
/// dialog itself otherwise (checking, starting, helper unavailable).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusTarget {
    Input,
    Dialog,
}

pub fn focus_target(phase: Phase) -> FocusTarget {
    if phase == Phase::Prompting { FocusTarget::Input } else { FocusTarget::Dialog }
}

/// The words in the empty field: "Password for vxwwx"; other prompts (one-time codes, …) as
/// sent, without the trailing colon.
pub fn placeholder(prompt: Option<&str>, login: Option<&str>) -> String {
    let p = prompt.unwrap_or("").trim().trim_end_matches(':').trim();
    match login {
        Some(login) if p.is_empty() || p.eq_ignore_ascii_case("password") => format!("Password for {login}"),
        _ if p.is_empty() => "Password".into(),
        _ => p.into(),
    }
}

/// The heading: polkit's message without its full stop.
pub fn heading(message: &str) -> String {
    let m = message.trim();
    let m = m.strip_suffix('.').filter(|m| !m.ends_with('.')).unwrap_or(m);
    if m.is_empty() { "A program needs more rights".into() } else { m.into() }
}

/// "nm-connection-editor asked for this.": the file name of the program the request is for (the
/// one that called polkit when that is all there is). `None` when neither can be named.
pub fn asked_by(processes: &[ProcessInfo]) -> Option<String> {
    let of = |role| processes.iter().find(|p| p.role == role).and_then(program_name);
    of(ProcessRole::Subject).or_else(|| of(ProcessRole::Caller)).map(|name| format!("{name} asked for this."))
}

/// A process names itself, so only its first 48 printable characters are shown.
fn program_name(p: &ProcessInfo) -> Option<String> {
    let full = p.exe.as_deref().map(|e| e.rsplit('/').next().unwrap_or(e)).or(p.comm.as_deref())?;
    // Nix wraps a program `x` as `.x-wrapped`.
    let name = full.strip_prefix('.').and_then(|n| n.strip_suffix("-wrapped")).unwrap_or(full);
    let name: String = name.chars().filter(|c| !c.is_control()).take(48).collect();
    (!name.trim().is_empty()).then_some(name)
}

/// The service's line for a rejected password in the words of the board; PAM's own messages pass
/// unchanged.
pub fn error_text(error: &str) -> &str {
    match error {
        "Wrong password. Try again." => "That was not it. Try again.",
        e => e,
    }
}

/// Label of the primary button.
pub fn primary_label(phase: Phase) -> &'static str {
    if phase == Phase::Unavailable { "Retry" } else { "Authenticate" }
}

/// The line about queued requests.
pub fn queue_label(queue_len: usize) -> Option<String> {
    match queue_len {
        0 => None,
        1 => Some("1 more request is waiting.".into()),
        n => Some(format!("{n} more requests are waiting.")),
    }
}

/// Panel state (fm rule: everything this region needs lives here).
pub struct PolkitDialogPanelState {
    pub input: Entity<TextInput>,
    focus: FocusHandle,
    /// The request on screen.
    shown: Option<u64>,
    /// Requests this dialog cancelled (never re-opened while the service catches up).
    cancelled: HashSet<u64>,
    pub details_open: bool,
    pub menu_open: bool,
    /// Where focus was last put, and for which (request, phase); re-applied on change.
    focused: Option<(u64, Phase, FocusTarget)>,
    /// The field is echoing (`PAM_PROMPT_ECHO_ON`) instead of masked.
    echo: bool,
    /// What the empty field says.
    placeholder: String,
}

pub struct PolkitDialogPanel {
    pub ctx: PanelContext,
    pub state: PolkitDialogPanelState,
}

impl PolkitDialogPanel {
    fn request(&self, cx: &App) -> Option<AuthRequest> {
        self.ctx.services.polkit.state.read(cx).pending.clone().filter(|r| Some(r.id) == self.state.shown)
    }

    fn is_open(&self, cx: &App) -> bool {
        self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID)
    }

    /// Follow the service: open for a new request, close when none is left.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let pending = self.ctx.services.polkit.state.read(cx).pending.clone();
        let open = self.is_open(cx);
        match pending.filter(|r| !self.state.cancelled.contains(&r.id)) {
            Some(req) => {
                if self.state.shown != Some(req.id) {
                    self.reset(cx);
                    self.state.shown = Some(req.id);
                }
                if req.echo != self.state.echo {
                    self.state.echo = req.echo;
                    self.state.input.update(cx, |i, cx| i.set_masked(!req.echo, cx));
                }
                self.set_words(&req, theme(cx).design, cx);
                if !open {
                    self.ctx.shell.open_modal(Self::ID, None, cx);
                }
            }
            None => {
                if self.state.shown.take().is_some() {
                    self.reset(cx);
                    if open {
                        self.ctx.shell.close_modal(cx);
                    }
                }
            }
        }
        cx.notify();
    }

    /// What the empty field says: Lumen names the user there, Classic has a label over the field.
    fn set_words(&mut self, req: &AuthRequest, design: Design, cx: &mut Context<Self>) {
        let words = match design {
            Design::Classic => String::new(),
            Design::Lumen => placeholder(req.prompt.as_deref(), req.selected_identity().map(|i| i.name.as_str())),
        };
        if words != self.state.placeholder {
            self.state.placeholder = words.clone();
            self.state.input.update(cx, |i, cx| i.set_placeholder(words, cx));
        }
    }

    /// Forget the request on screen: wipe the field, fold details and the menu.
    fn reset(&mut self, cx: &mut Context<Self>) {
        self.state.input.update(cx, |i, cx| i.clear(cx));
        self.state.details_open = false;
        self.state.menu_open = false;
        self.state.focused = None;
    }

    pub fn authenticate(&mut self, cx: &mut Context<Self>) {
        let Some(req) = self.request(cx) else { return };
        match req.phase {
            Phase::Prompting => {
                let response = self.state.input.update(cx, |i, cx| i.take_secret(cx));
                self.ctx.services.polkit.handle.respond_to(req.id, response);
            }
            Phase::Unavailable => self.ctx.services.polkit.handle.retry(req.id),
            Phase::Starting | Phase::Checking => {}
        }
        self.state.menu_open = false;
        cx.notify();
    }

    /// Escape (in the field, or anywhere on the card): cancel, like the Cancel button. A
    /// held Escape from the previous request's dialog never reaches this one: the modal
    /// host swallows key repeats a modal surface did not see start (ashd-shell-core
    /// `overlay.rs`, "key repeat across modal surfaces").
    pub fn escape(&mut self, cx: &mut Context<Self>) {
        self.cancel(cx);
    }

    /// Cancel the request on screen and close the dialog.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.state.shown.take() {
            self.state.cancelled.insert(id);
            self.ctx.services.polkit.handle.cancel_request(id);
        }
        self.reset(cx);
        if self.is_open(cx) {
            self.ctx.shell.close_modal(cx);
        }
        cx.notify();
    }

    pub fn select_identity(&mut self, uid: u32, cx: &mut Context<Self>) {
        if let Some(id) = self.state.shown {
            self.state.input.update(cx, |i, cx| i.clear(cx));
            self.ctx.services.polkit.handle.select_identity_for(id, uid);
        }
        self.state.menu_open = false;
        self.state.focused = None;
        cx.notify();
    }

    /// Put the focus where the phase wants it (once per request/phase change).
    fn apply_focus(&mut self, req: &AuthRequest, window: &mut Window, cx: &mut Context<Self>) {
        let target = focus_target(req.phase);
        let key = (req.id, req.phase, target);
        if self.state.focused == Some(key) {
            return;
        }
        self.state.focused = Some(key);
        let handle = match target {
            FocusTarget::Input => self.state.input.focus_handle(cx),
            FocusTarget::Dialog => self.state.focus.clone(),
        };
        window.defer(cx, move |window, cx| handle.focus(window, cx));
    }
}

impl Panel for PolkitDialogPanel {
    const ID: PanelId = PanelId("polkit-dialog");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle::SCRIM);
    const RANK: ModalRank = ModalRank::Request;

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut i = TextInput::new("", cx);
            i.set_masked(true, cx);
            i
        });
        cx.subscribe(&input, |this: &mut Self, _, ev: &TextInputEvent, cx| match ev {
            TextInputEvent::Submit => this.authenticate(cx),
            // Escape in the field (it eats `ModalDismiss`).
            TextInputEvent::Cancel => this.escape(cx),
            _ => {}
        })
        .detach();
        cx.observe(&ctx.services.polkit.state, |this, _, cx| this.sync(cx)).detach();
        // Escape on the card itself (focus outside the field) cancels the request, the same
        // path as Escape in the field (instead of the modal host's plain `ModalDismiss`).
        cx.bind_keys([KeyBinding::new("escape", EscapeRequest, Some("PolkitDialog"))]);
        let state = PolkitDialogPanelState {
            input,
            focus: cx.focus_handle(),
            shown: None,
            cancelled: HashSet::new(),
            details_open: false,
            menu_open: false,
            focused: None,
            echo: false,
            placeholder: String::new(),
        };
        // A request may already be pending (service started before the panels).
        cx.defer_in_this(|this: &mut Self, cx| this.sync(cx));
        Self { ctx, state }
    }

    /// The request may have been withdrawn while the battery card was up.
    fn still_wanted(&self, cx: &App) -> bool {
        self.request(cx).is_some()
    }

    /// The other face over the same request: what was typed stays, an open list of users closes.
    fn on_design(&mut self, design: Design, _: Option<&mut Window>, cx: &mut Context<Self>) {
        self.state.menu_open = false;
        if let Some(req) = self.request(cx) {
            self.set_words(&req, design, cx);
        }
        cx.notify();
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.focused = None;
        if let Some(req) = self.request(cx) {
            self.apply_focus(&req, window, cx);
        } else {
            self.state.focus.focus(window, cx);
        }
    }

    /// Closed by anything (Escape outside the field, `ashd dismiss`, another modal):
    /// the request on screen is cancelled — never left waiting behind a closed dialog.
    fn on_close(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.state.shown.take() {
            let still_pending = self.ctx.services.polkit.state.read(cx).pending.as_ref().is_some_and(|r| r.id == id);
            if still_pending {
                self.state.cancelled.insert(id);
                self.ctx.services.polkit.handle.cancel_request(id);
            }
        }
        self.reset(cx);
        // Anything still queued opens the dialog again.
        cx.defer_in_this(|this: &mut Self, cx| this.sync(cx));
    }
}

/// `cx.defer` for the entity itself.
trait DeferInThis<T> {
    fn defer_in_this(&mut self, f: impl FnOnce(&mut T, &mut Context<T>) + 'static);
}

impl<T: 'static> DeferInThis<T> for Context<'_, T> {
    fn defer_in_this(&mut self, f: impl FnOnce(&mut T, &mut Context<T>) + 'static) {
        let this = self.weak_entity();
        self.defer(move |cx| {
            this.update(cx, f).ok();
        });
    }
}

impl Render for PolkitDialogPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            Design::Classic => self.render_classic(window, cx).into_any_element(),
            Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl PolkitDialogPanel {
    pub(crate) fn render_lumen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let req = self.request(cx);
        if let Some(req) = &req {
            self.apply_focus(req, window, cx);
        }
        view::render(self, req, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_become_placeholders() {
        // Polkit.dc.html: "Password for vxwwx"
        assert_eq!(placeholder(Some("Password: "), Some("vxwwx")), "Password for vxwwx");
        assert_eq!(placeholder(None, Some("root")), "Password for root");
        assert_eq!(placeholder(None, None), "Password");
        assert_eq!(placeholder(Some("Passwort:"), Some("vxwwx")), "Passwort");
        assert_eq!(placeholder(Some("Verification code:"), Some("vxwwx")), "Verification code");
        assert_eq!(placeholder(Some("  :"), Some("vxwwx")), "Password for vxwwx");
    }

    #[test]
    fn the_message_is_the_heading() {
        assert_eq!(heading("Restart the network service."), "Restart the network service");
        assert_eq!(heading("Authentication is needed to run `x' as the super user"), "Authentication is needed to run `x' as the super user");
        assert_eq!(heading("Wait..."), "Wait...");
        assert_eq!(heading(" "), "A program needs more rights");
    }

    fn process(role: ProcessRole, exe: Option<&str>, comm: Option<&str>) -> ProcessInfo {
        ProcessInfo { role, pid: 7, exe: exe.map(Into::into), comm: comm.map(Into::into), cmdline: None }
    }

    #[test]
    fn the_program_that_asked_is_named() {
        let (subject, caller) = (ProcessRole::Subject, ProcessRole::Caller);
        let pkexec = process(subject, Some("/run/wrappers/bin/pkexec"), Some("pkexec"));
        let daemon = process(caller, None, Some("NetworkManager"));
        assert_eq!(asked_by(&[daemon.clone(), pkexec]).as_deref(), Some("pkexec asked for this."));
        assert_eq!(asked_by(&[process(subject, None, None), daemon]).as_deref(), Some("NetworkManager asked for this."));
        let wrapped = process(subject, Some("/nix/store/x/bin/.nm-connection-editor-wrapped"), None);
        assert_eq!(asked_by(&[wrapped]).as_deref(), Some("nm-connection-editor asked for this."));
        let rude = process(subject, Some(&format!("/tmp/a\n{}", "b".repeat(300))), None);
        assert_eq!(asked_by(&[rude]).unwrap(), format!("a{} asked for this.", "b".repeat(47)));
        assert_eq!(asked_by(&[process(subject, None, None)]), None);
        assert_eq!(asked_by(&[]), None);
    }

    #[test]
    fn a_rejected_password_in_the_words_of_the_board() {
        assert_eq!(error_text("Wrong password. Try again."), "That was not it. Try again.");
        assert_eq!(error_text("Your account is locked."), "Your account is locked.");
    }

    #[test]
    fn focus_follows_the_phase() {
        assert_eq!(focus_target(Phase::Prompting), FocusTarget::Input);
        assert_eq!(focus_target(Phase::Checking), FocusTarget::Dialog);
        assert_eq!(focus_target(Phase::Starting), FocusTarget::Dialog);
        assert_eq!(focus_target(Phase::Unavailable), FocusTarget::Dialog);
    }

    #[test]
    fn labels() {
        assert_eq!(primary_label(Phase::Prompting), "Authenticate");
        assert_eq!(primary_label(Phase::Unavailable), "Retry");
        assert_eq!(queue_label(0), None);
        assert_eq!(queue_label(1).as_deref(), Some("1 more request is waiting."));
        assert_eq!(queue_label(2).as_deref(), Some("2 more requests are waiting."));
    }
}
