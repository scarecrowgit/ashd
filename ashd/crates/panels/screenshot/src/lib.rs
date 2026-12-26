//! Screenshot / recording overlay (boards CapRegion, CapWindow, CapRecord, CapSaved).
//!
//! `ashd screenshot [--region|--window|--output] [--record]` takes a still of the focused
//! output *first* (niri's `ScreenshotScreen` to a file under the runtime dir, pointer
//! hidden), then opens a modal overlay that shows that still as its backdrop — the overlay
//! never ends up in the result. In it the user picks what to capture (Region / Window /
//! Screen), Shot or Record, and a wait of 0 / 3 / 5 s.
//!
//! A shot crops the still (or, with a delay, a fresh capture) to the selection, saves
//! `Screenshot from <time>.png`, puts the PNG on the clipboard (`wl-copy` through niri) and
//! shows the result in a card. A recording spawns `wf-recorder` (else `gpu-screen-recorder`) for
//! the selection from a supervisor thread; the running one is shell-core's shared
//! `recording::state` (the bar reads it too). The recording's frame and pill, the countdown and
//! the cards live in the passive overlay ([`ScreenshotHudPanel`]).
//!
//! In-panel keys: `r` region, `w` window, `o` output, `tab` Shot/Record, `d` delay, arrows
//! nudge the selection by 1 px (`shift` 10 px, `alt` resizes the right / bottom edge
//! instead), `enter` confirms, `esc` cancels; mouse: drag / move / resize the selection,
//! double-click confirms, click confirms in Window and Output mode, right-click cancels.
//!
//! Owner: screenshot. Pure logic (geometry, scale mapping, names, command lines):
//! `capture.rs`; disk and clipboard: `output.rs`; the recorder subprocess: `recorder.rs`;
//! the passive half: `hud.rs`; the overlay's layout: `view.rs`.

mod classic;
mod capture;
mod hud;
mod kept;
mod output;
mod recorder;
mod view;

use std::time::{Duration, Instant};

use chrono::Local;
use gpui::{
    AppContext as _, AsyncApp, Context, DisplayId, Entity, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Task, Window, point, px, size,
};
use ashd_ipc::{CaptureMode, PanelOp, RecordOp, Request, Response};
use ashd_tokens::metrics::SCRATCH_W;
use ashd_ui::theme;
use ashd_niri::{NiriHandle, niri_ipc::Action};
use ashd_shell_core::{
    ModalStyle, Panel, PanelContext, PanelId, Placement,
    recording::{self, Recording},
};

use capture::{
    Delay, Dim, Dir, Drag, Kind, OutputGeom, Pt, Rect, RecorderKind, Subject, WinRect, cut_end, default_selection, filmed,
    nudge, nudge_step, rec_target, recording_file_name, shot_detail, unique_path, window_at, windows_in_view,
};
pub use hud::ScreenshotHudPanel;
use hud::{Countdown, Facts, Hud, HudEvent, Stay, Toast, ToastBody};
use kept::Pushed;
use output::Still;

/// How long niri gets to write the still.
const STILL_TIMEOUT: Duration = Duration::from_secs(5);
/// After hiding the countdown / overlay, wait this long before capturing so the compositor
/// has unmapped the surface.
const SETTLE: Duration = Duration::from_millis(180);
/// Result cards stay up this long.
const TOAST_HOLD: Duration = Duration::from_millis(ashd_tokens::motion::lumen::TOAST_STAY);
/// Characters of an error that fit the three lines it may take.
const ERROR_CHARS: usize = 140;

/// Mode, Shot / Record and delay survive from one use of the overlay to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Prefs {
    pub mode: CaptureMode,
    pub kind: Kind,
    pub delay: Delay,
}

/// A capture that something else pushed off the screen: it comes back when that is gone.
struct Kept {
    session: Session,
    display: DisplayId,
}

/// What the overlay needs while it is open: the frozen still and the selection on it.
pub(crate) struct Session {
    pub out: OutputGeom,
    pub bounds: Dim,
    pub still: Still,
    pub windows: Vec<WinRect>,
    /// Windows exist but niri did not report where they are (an upstream niri fills
    /// `tile_pos_in_workspace_view` with nothing): Window mode captures the focused window.
    pub windows_unavailable: bool,
    pub selection: Option<Rect>,
    pub drag: Option<Drag>,
    /// Window mode: the window that is bright. The one in focus until the pointer moves over
    /// another; it stays while the pointer is on none (on its way to the toolbar).
    pub picked: Option<u64>,
}

impl Session {
    pub fn picked_window(&self) -> Option<&WinRect> {
        self.windows.iter().find(|w| Some(w.id) == self.picked)
    }

    fn pick_at(&mut self, p: Pt) {
        if let Some(w) = window_at(&self.windows, p) {
            self.picked = Some(w.id);
        }
    }
}

/// A confirmed capture on its way to the disk or the recorder.
struct Job {
    out: OutputGeom,
    rect: Rect,
    subject: Subject,
    still: Still,
    kind: Kind,
    delay: Delay,
    /// A shot of a window is niri's own picture of it: what lies over it (the rail, a toast,
    /// another window) is not in it, and what is scrolled off the screen is.
    window: Option<WindowShot>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowShot {
    Id(u64),
    /// Where the windows are is not known: the one in focus.
    Focused,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Probe {
    Unknown,
    Missing,
    Found(RecorderKind),
}

/// The modal capture overlay and the controller of everything that follows it.
pub struct ScreenshotPanel {
    pub(crate) ctx: PanelContext,
    pub(crate) hud: Entity<Hud>,
    pub(crate) focus: FocusHandle,
    pub(crate) prefs: Prefs,
    /// There while the overlay is up and wanted: whoever ends the capture takes it away first
    /// ([`Self::end`]), so an `on_close` that still finds it was not the user's doing.
    pub(crate) session: Option<Session>,
    /// The display of the session.
    display: Option<DisplayId>,
    kept: Option<Kept>,
    /// The opening of niri's overview (`overview_seq`) that was told to close.
    closed_overview: Option<u64>,
    probe: Probe,
    /// The initial still is being taken (dropping the task cancels the wait).
    capturing: Option<Task<()>>,
    /// Countdown, then the fresh capture / the recorder start.
    delayed: Option<Task<()>>,
    recorder: Option<recorder::Recorder>,
    toast_task: Option<Task<()>>,
    toast_seq: u64,
}

impl Panel for ScreenshotPanel {
    const ID: PanelId = PanelId("screenshot");
    // The overlay draws its own dim (a hole around the selection), so no host scrim.
    const PLACEMENT: Placement = Placement::Modal(ModalStyle::PLAIN);
    /// The overlay is a picture of the screen: it must be there at once and gone at once
    /// (a fading dim would end up in the capture).
    const MOTION: ashd_shell_core::PanelMotion = ashd_shell_core::PanelMotion::Instant;

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let hud = hud::shared(cx);
        cx.subscribe(&hud, |this: &mut Self, _, ev: &HudEvent, cx| match ev {
            HudEvent::StopRecording => this.stop_recording(cx),
            HudEvent::CancelCountdown => this.cancel_pending(cx),
            HudEvent::ToastHeld => this.time_toast(cx),
            HudEvent::CloseToast => this.clear_toast(cx),
        })
        .detach();
        cx.observe(&ctx.niri, |this: &mut Self, _, cx| this.look_after(cx)).detach();
        if let Some(shell) = ctx.shell.entity() {
            cx.observe(&shell, |this, _, cx| this.look_after(cx)).detach();
        }
        // What is installed is looked up off the main thread (it stats PATH).
        let probe = cx.background_spawn(async { (recorder::detect().map(|(k, _)| k), output::has_files_app()) });
        cx.spawn(async move |this, cx| {
            let (found, files_app) = probe.await;
            this.update(cx, |this, cx| {
                this.probe = found.map_or(Probe::Missing, Probe::Found);
                this.hud.update(cx, |h, _| h.files_app = files_app);
            })
            .ok();
        })
        .detach();
        Self {
            ctx,
            hud,
            focus: cx.focus_handle(),
            prefs: Prefs { mode: CaptureMode::Region, kind: Kind::Shot, delay: Delay::Off },
            session: None,
            display: None,
            kept: None,
            closed_overview: None,
            probe: Probe::Unknown,
            capturing: None,
            delayed: None,
            recorder: None,
            toast_task: None,
            toast_seq: 0,
        }
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        match request {
            Request::Record(RecordOp::Stop) => {
                Some(if self.recorder.is_some() {
                    self.stop_recording(cx);
                    Response::Ok
                } else {
                    Response::error("not recording")
                })
            }
            Request::Record(RecordOp::Toggle) => {
                if self.recorder.is_some() {
                    self.stop_recording(cx);
                    return Some(Response::Ok);
                }
                Some(self.open(None, Some(Kind::Record), PanelOp::Open, cx))
            }
            Request::Screenshot(r) => {
                if r.record && r.op == PanelOp::Toggle && self.recorder.is_some() {
                    self.stop_recording(cx);
                    return Some(Response::Ok);
                }
                // `ashd screenshot` is a Shot unless `--record`: the keybinds must not inherit a
                // Record left over from an earlier use.
                let kind = if r.record { Kind::Record } else { Kind::Shot };
                Some(self.open(r.mode, Some(kind), r.op, cx))
            }
            _ => None,
        }
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn on_escape(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.session = None;
        false
    }

    fn on_close(&mut self, cx: &mut Context<Self>) {
        self.capturing = None;
        if let (Some(session), Some(display)) = (self.session.take(), self.display) {
            self.kept = Some(Kept { session, display });
            // The one that took its place is known when this is over.
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                this.update(cx, |this, cx| this.pushed_away(cx)).ok();
            });
        }
        cx.notify();
    }
}

impl ScreenshotPanel {
    fn modal_open(&self, cx: &gpui::App) -> bool {
        self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID)
    }

    /// The user ends the capture (or it is confirmed): nothing of it stays.
    fn end(&mut self, cx: &mut Context<Self>) {
        self.session = None;
        self.kept = None;
        self.ctx.shell.close_modal(cx);
    }

    // ── something else over the capture ───────────────────────────────────────

    /// The overlay was closed, and not by the user: keep the capture, or say that it is over.
    fn pushed_away(&mut self, cx: &mut Context<Self>) {
        let Some(kept) = &self.kept else { return };
        let there = self.ctx.shell.display(kept.display, cx).is_some();
        let by = Pushed {
            overview: self.ctx.niri.read(cx).overview_open,
            other: self.ctx.shell.modal(cx).is_some(),
            display_there: there,
            drawn: kept.session.selection.is_some_and(|r| r.is_usable()),
        };
        tracing::info!("the capture was pushed off the screen: {by:?}");
        match by.then() {
            kept::Then::ComeBack => self.look_after(cx),
            kept::Then::Drop => self.kept = None,
            kept::Then::Cancel => {
                self.kept = None;
                let why = if there { "Something else opened over it." } else { "Its screen is gone." };
                let output = self.focused_output_label(cx);
                self.show_toast(output, failed("Capture cancelled", why), cx);
            }
        }
    }

    /// While a capture is up or waits: niri's overview (a hot corner touched on the way) goes
    /// away again, and the capture comes back as soon as the screen is free.
    fn look_after(&mut self, cx: &mut Context<Self>) {
        if self.kept.is_none() && !(self.session.is_some() && self.modal_open(cx)) {
            return;
        }
        let niri = self.ctx.niri.read(cx);
        let (open, seq) = (niri.overview_open, niri.overview_seq);
        if open {
            if self.closed_overview != Some(seq) {
                self.closed_overview = Some(seq);
                self.ctx.niri_handle.send_action(Action::CloseOverview {});
            }
            return;
        }
        if self.ctx.shell.modal(cx).is_some() {
            return;
        }
        let Some(Kept { session, display }) = self.kept.take() else { return };
        self.session = Some(session);
        self.display = Some(display);
        // Not from inside the change of the shell that told us.
        let shell = self.ctx.shell.clone();
        cx.defer(move |cx| shell.open_modal_on(Self::ID, display, None, cx));
        cx.notify();
    }

    /// `ashd screenshot …` / `ashd record toggle`: open, re-aim or close the overlay.
    fn open(&mut self, mode: Option<CaptureMode>, kind: Option<Kind>, op: PanelOp, cx: &mut Context<Self>) -> Response {
        let open = self.modal_open(cx) || self.capturing.is_some();
        match (op, open) {
            (PanelOp::Close, _) => {
                self.cancel_pending(cx);
                self.capturing = None;
                self.end(cx);
                Response::Ok
            }
            (PanelOp::Toggle, true) if mode.is_none_or(|m| m == self.prefs.mode) && kind.is_none_or(|k| k == self.prefs.kind) => {
                self.capturing = None;
                self.end(cx);
                Response::Ok
            }
            (_, true) => {
                self.apply_prefs(mode, kind, cx);
                Response::Ok
            }
            (_, false) => {
                self.prefs.delay = Delay::Off;
                if kind == Some(Kind::Record) && self.probe == Probe::Missing {
                    let output = self.focused_output_label(cx);
                    self.show_toast(output, failed(REC_FAILED, NO_RECORDER), cx);
                    return Response::error(NO_RECORDER);
                }
                self.apply_prefs(mode, kind, cx);
                self.begin(cx)
            }
        }
    }

    fn apply_prefs(&mut self, mode: Option<CaptureMode>, kind: Option<Kind>, cx: &mut Context<Self>) {
        if let Some(m) = mode {
            self.set_mode(m, cx);
        }
        if let Some(k) = kind {
            self.prefs.kind = k;
        }
        cx.notify();
    }

    fn focused_output_label(&self, cx: &gpui::App) -> String {
        self.ctx.shell.modal_display(cx).map(|d| d.output_label()).unwrap_or_default()
    }

    // ── taking the still, opening the overlay ─────────────────────────────────

    fn begin(&mut self, cx: &mut Context<Self>) -> Response {
        let niri = self.ctx.niri.read(cx);
        if !niri.connected {
            return Response::error("niri is not connected");
        }
        let Some(display) = self.ctx.shell.modal_display(cx) else { return Response::error("no display to capture") };
        let label = display.output_label();
        let size = display.size();
        let bounds = Dim::new(f32::from(size.width), f32::from(size.height));
        let geom = niri
            .outputs
            .get(&label)
            .and_then(|o| o.logical.map(|l| (l.x, l.y, l.width, l.height, l.scale)))
            .map_or_else(
                || OutputGeom { name: label.clone(), x: 0, y: 0, w: bounds.w as u32, h: bounds.h as u32, scale: 1.0 },
                |(x, y, w, h, scale)| OutputGeom { name: label.clone(), x, y, w, h, scale },
            );
        let t = theme(cx);
        let scratch = if self.ctx.shell.entity().is_some_and(|s| s.read(cx).scratch_visible) { SCRATCH_W } else { 0.0 };
        let (rail, bar) = (f32::from(t.rail_w), f32::from(t.bar_h));
        let area = Rect::new(rail, 0.0, geom.w as f32 - rail - scratch, geom.h as f32 - bar);
        let active_ws = niri.active_workspace(&label).map(|ws| ws.id);
        let windows = active_ws.map(|ws| windows_in_view(niri.windows.values(), ws, geom.bounds(), area)).unwrap_or_default();
        let windows_unavailable =
            windows.is_empty() && active_ws.is_some_and(|ws| niri.windows.values().any(|w| w.workspace_id == Some(ws)));
        self.clear_toast(cx);
        self.kept = None;
        let handle = self.ctx.niri_handle.clone();
        let id = display.id;
        self.capturing = Some(cx.spawn(async move |this, cx| {
            let res = take_still(&handle, cx).await;
            this.update(cx, |this, cx| this.still_ready(res, id, geom, windows, windows_unavailable, cx)).ok();
        }));
        Response::Ok
    }

    fn still_ready(
        &mut self,
        res: Result<Still, String>,
        display: DisplayId,
        out: OutputGeom,
        windows: Vec<WinRect>,
        windows_unavailable: bool,
        cx: &mut Context<Self>,
    ) {
        self.capturing = None;
        match res {
            Err(e) => self.show_toast(out.name, failed(SHOT_FAILED, &e), cx),
            Ok(still) => {
                let bounds = out.bounds();
                let picked = windows.iter().find(|w| w.focused).or(windows.first()).map(|w| w.id);
                self.session = Some(Session { out, bounds, still, windows, windows_unavailable, selection: None, drag: None, picked });
                self.display = Some(display);
                self.ctx.shell.open_modal_on(Self::ID, display, None, cx);
            }
        }
    }

    // ── input ─────────────────────────────────────────────────────────────────

    pub(crate) fn set_mode(&mut self, mode: CaptureMode, cx: &mut Context<Self>) {
        self.prefs.mode = mode;
        if let Some(s) = self.session.as_mut() {
            s.drag = None;
        }
        cx.notify();
    }

    pub(crate) fn set_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        self.prefs.kind = kind;
        cx.notify();
    }

    pub(crate) fn set_delay(&mut self, delay: Delay, cx: &mut Context<Self>) {
        self.prefs.delay = delay;
        cx.notify();
    }

    fn cycle_delay(&mut self, cx: &mut Context<Self>) {
        self.set_delay(self.prefs.delay.next(), cx);
    }

    pub(crate) fn recorder_missing(&self) -> bool {
        self.probe == Probe::Missing
    }

    pub(crate) fn on_mouse_down(&mut self, ev: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let p = Pt::new(f32::from(ev.position.x), f32::from(ev.position.y));
        if ev.button == MouseButton::Right {
            self.end(cx);
            return;
        }
        let mode = self.prefs.mode;
        let Some(s) = self.session.as_mut() else { return };
        s.pick_at(p);
        match mode {
            CaptureMode::Region => {
                if ev.click_count >= 2 && s.selection.is_some_and(|r| r.contains(p)) {
                    s.drag = None;
                    self.confirm(cx);
                    return;
                }
                let drag = Drag::start(s.selection.filter(Rect::is_usable), p);
                if matches!(drag, Drag::Create { .. }) {
                    s.selection = None;
                }
                s.drag = Some(drag);
            }
            CaptureMode::Window | CaptureMode::Output => self.confirm(cx),
        }
        cx.notify();
    }

    pub(crate) fn on_mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let p = Pt::new(f32::from(ev.position.x), f32::from(ev.position.y));
        let Some(s) = self.session.as_mut() else { return };
        s.pick_at(p);
        if let Some(drag) = s.drag {
            if ev.pressed_button == Some(MouseButton::Left) {
                s.selection = Some(drag.apply(p, s.bounds));
            } else {
                // The release happened over something that swallowed it (the toolbar).
                Self::end_drag(s);
            }
        }
        cx.notify();
    }

    pub(crate) fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = self.session.as_mut() {
            Self::end_drag(s);
        }
        cx.notify();
    }

    fn end_drag(s: &mut Session) {
        if s.drag.take().is_some() && !s.selection.is_some_and(|r| r.is_usable()) {
            s.selection = None;
        }
    }

    pub(crate) fn on_key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = k.modifiers;
        let plain = !(m.control || m.alt || m.platform || m.function);
        match k.key.as_str() {
            "enter" => self.confirm(cx),
            "r" if plain => self.set_mode(CaptureMode::Region, cx),
            "w" if plain => self.set_mode(CaptureMode::Window, cx),
            "o" if plain => self.set_mode(CaptureMode::Output, cx),
            "d" if plain => self.cycle_delay(cx),
            "tab" => {
                let kind = if self.prefs.kind == Kind::Shot { Kind::Record } else { Kind::Shot };
                self.set_kind(kind, cx);
            }
            key @ ("left" | "right" | "up" | "down") => {
                let dir = match key {
                    "left" => Dir::Left,
                    "right" => Dir::Right,
                    "up" => Dir::Up,
                    _ => Dir::Down,
                };
                self.nudge_selection(dir, nudge_step(m.shift), m.alt, cx);
            }
            _ => {}
        }
    }

    fn nudge_selection(&mut self, dir: Dir, step: f32, resize: bool, cx: &mut Context<Self>) {
        if self.prefs.mode != CaptureMode::Region {
            return;
        }
        let Some(s) = self.session.as_mut() else { return };
        s.selection = Some(match s.selection.filter(Rect::is_usable) {
            Some(sel) => nudge(sel, dir, step, resize, s.bounds),
            None => default_selection(s.bounds),
        });
        cx.notify();
    }

    // ── confirm ───────────────────────────────────────────────────────────────

    /// Enter / the button / click / double-click: capture what the overlay shows.
    pub(crate) fn confirm(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.session.as_ref() else { return };
        if self.prefs.kind == Kind::Record && self.recorder_missing() {
            return; // the toolbar says why
        }
        let rect = match self.prefs.mode {
            CaptureMode::Region => s.selection.filter(Rect::is_usable).unwrap_or(Rect::full(s.bounds)),
            CaptureMode::Output => Rect::full(s.bounds),
            CaptureMode::Window if s.windows_unavailable => Rect::full(s.bounds),
            CaptureMode::Window => match s.picked_window() {
                Some(w) => w.rect,
                None => return,
            },
        };
        let subject = self.subject(s);
        let window = (self.prefs.mode == CaptureMode::Window)
            .then(|| if s.windows_unavailable { WindowShot::Focused } else { s.picked.map_or(WindowShot::Focused, WindowShot::Id) });
        let Some(s) = self.session.take() else { return };
        let job = Job { out: s.out, rect, subject, still: s.still, kind: self.prefs.kind, delay: self.prefs.delay, window };
        self.end(cx);
        if window == Some(WindowShot::Focused) && job.kind == Kind::Record {
            let msg = "This niri does not say where the windows are. Record a region or the screen.";
            self.show_toast(job.out.name.clone(), failed(REC_FAILED, msg), cx);
            return;
        }
        self.run(job, cx);
        cx.notify();
    }

    /// Countdown (if any), then the capture or the recorder start.
    fn run(&mut self, job: Job, cx: &mut Context<Self>) {
        let secs = job.delay.secs();
        let record = job.kind == Kind::Record;
        let handle = self.ctx.niri_handle.clone();
        self.delayed = Some(cx.spawn(async move |this, cx| {
            if secs > 0 {
                for left in (1..=secs).rev() {
                    let shown = Countdown { output: job.out.name.clone(), left, record };
                    if this.update(cx, |this, cx| this.set_countdown(Some(shown), cx)).is_err() {
                        return;
                    }
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                }
                if this.update(cx, |this, cx| this.set_countdown(None, cx)).is_err() {
                    return;
                }
            }
            if secs > 0 || record || job.window == Some(WindowShot::Focused) {
                cx.background_executor().timer(SETTLE).await;
            }
            let fresh = if let Some(shot) = job.window.filter(|_| !record) {
                let id = match shot {
                    WindowShot::Id(id) => Some(id),
                    WindowShot::Focused => None,
                };
                Some(take_window_still(&handle, id, cx).await)
            } else if !record && secs > 0 {
                Some(take_still(&handle, cx).await)
            } else {
                None
            };
            this.update(cx, |this, cx| {
                this.delayed = None;
                this.fire(job, fresh, cx);
            })
            .ok();
        }));
    }

    fn fire(&mut self, mut job: Job, mut fresh: Option<Result<Still, String>>, cx: &mut Context<Self>) {
        // The window went away after it was picked: what was seen of it is in the frozen picture.
        if let (Some(WindowShot::Id(id)), Some(Err(e)), 0) = (job.window, &fresh, job.delay.secs()) {
            tracing::warn!("screenshot: no picture of window {id} ({e}), taking it from the screen");
            (job.window, fresh) = (None, None);
        }
        match job.kind {
            Kind::Shot => match fresh.unwrap_or(Ok(job.still.clone())) {
                Ok(still) if job.window.is_some() => {
                    // the window's own picture: its pixels are the whole selection
                    let size = Dim::new(still.size.0 as f32, still.size.1 as f32);
                    self.save_shot(still, size, Rect::full(size), job.subject, job.out.name, cx)
                }
                Ok(still) => self.save_shot(still, job.out.bounds(), job.rect, job.subject, job.out.name, cx),
                Err(e) => self.show_toast(job.out.name.clone(), failed(SHOT_FAILED, &e), cx),
            },
            Kind::Record => self.start_recording(&job, cx),
        }
    }

    fn set_countdown(&mut self, c: Option<Countdown>, cx: &mut Context<Self>) {
        self.hud.update(cx, |h, cx| {
            h.countdown = c;
            cx.notify();
        });
        self.ctx.shell.refresh_overlays(cx);
    }

    /// Abort a pending countdown / capture (HUD click, `ashd screenshot --close`).
    fn cancel_pending(&mut self, cx: &mut Context<Self>) {
        if self.delayed.take().is_some() {
            self.set_countdown(None, cx);
        }
    }

    // ── shot ──────────────────────────────────────────────────────────────────

    fn save_shot(&mut self, still: Still, logical: Dim, rect: Rect, subject: Subject, name: String, cx: &mut Context<Self>) {
        let task = cx.background_spawn(async move {
            let dir = output::dirs().screenshots;
            let saved = output::save_shot(&still, logical, rect, &dir, Local::now().naive_local())?;
            let title = if which::which("wl-copy").is_ok() { "Saved and copied" } else { "Saved" };
            Ok::<_, String>((saved, title, output::folder_name(&dir, "Screenshots")))
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            this.update(cx, |this, cx| match res {
                Ok((saved, title, folder)) => {
                    // wl-copy reads the file we just wrote; niri spawns it (its environment).
                    this.ctx.shell.niri_action(ashd_niri::spawn_sh_action(output::copy_command(&saved.path)), cx);
                    let facts = Facts { dims: Some(saved.size), ran: None, bytes: saved.bytes };
                    let detail = shot_detail(&subject, saved.size, &folder);
                    this.show_toast(name, ToastBody::Saved { path: saved.path, thumb: saved.thumb, small: saved.small, video: false, title, detail, facts }, cx);
                }
                Err(e) => this.show_toast(name, failed(SHOT_FAILED, &e), cx),
            })
            .ok();
        })
        .detach();
    }

    // ── recording ─────────────────────────────────────────────────────────────

    fn start_recording(&mut self, job: &Job, cx: &mut Context<Self>) {
        let name = job.out.name.clone();
        if self.recorder.is_some() {
            self.show_toast(name, failed(REC_FAILED, "Another recording is running."), cx);
            return;
        }
        let target = rec_target(&job.out, job.rect);
        let rect = filmed(&job.out, &target).map(|r| gpui::Bounds::new(point(px(r.x), px(r.y)), size(px(r.w), px(r.h))));
        let subject = job.subject.recording_name().to_string();
        let task = cx.background_spawn(async move {
            let (kind, program) = recorder::detect().ok_or_else(|| NO_RECORDER.to_string())?;
            let file = unique_path(&output::dirs().recordings, &recording_file_name(Local::now().naive_local()), |p| p.exists());
            // The shell's own environment (so the recorder talks to the shell's display).
            let env = recorder::recorder_env(std::env::vars());
            let (rec, rx) = recorder::spawn(kind, &program, &target, &file, env)?;
            Ok::<_, String>((rec, rx))
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            this.update(cx, |this, cx| this.recording_started(res, name, rect, subject, cx)).ok();
        })
        .detach();
    }

    fn recording_started(
        &mut self,
        res: Result<(recorder::Recorder, async_channel::Receiver<recorder::Exit>), String>,
        output: String,
        rect: Option<gpui::Bounds<gpui::Pixels>>,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let (rec, rx) = match res {
            Ok(r) => r,
            Err(e) => {
                if e == NO_RECORDER {
                    self.probe = Probe::Missing;
                }
                self.show_toast(output, failed(REC_FAILED, &e), cx);
                return;
            }
        };
        self.probe = Probe::Found(rec.kind);
        tracing::info!("recording started on {output} ({:?})", rec.kind);
        self.recorder = Some(rec);
        let started = Instant::now();
        self.hud.update(cx, |h, _| h.stopped_at = None);
        recording::begin(Recording { output: output.clone(), rect, name: name.into(), started, stopping: false }, cx);
        self.ctx.shell.refresh_overlays(cx);
        cx.spawn(async move |this, cx| {
            if let Ok(exit) = rx.recv().await {
                this.update(cx, |this, cx| this.recording_exited(exit, output, started, cx)).ok();
            }
        })
        .detach();
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        let Some(rec) = &self.recorder else { return };
        rec.stop();
        let ran = recording::state(cx).read(cx).current.as_ref().map(|r| r.started.elapsed());
        self.hud.update(cx, |h, _| h.stopped_at = h.stopped_at.or(ran));
        recording::stopping(cx);
    }

    fn recording_exited(&mut self, exit: recorder::Exit, output: String, started: Instant, cx: &mut Context<Self>) {
        tracing::info!(
            "recorder exited: requested={} success={} code={:?} bytes={} file={} stderr={:?}",
            exit.requested,
            exit.success,
            exit.code,
            exit.bytes,
            exit.file.display(),
            exit.stderr
        );
        self.recorder = None;
        recording::end(cx);
        // Until Stop was pressed, not until the file was finished.
        let ran = self.hud.update(cx, |h, _| h.stopped_at.take()).unwrap_or_else(|| started.elapsed());
        if exit.has_video() && (exit.requested || exit.success) {
            let folder = exit.file.parent().map(|d| output::folder_name(d, "Recordings")).unwrap_or_default();
            let detail = format!("{}, {}, in {folder}", capture::clock(ran.as_secs()), human_size(exit.bytes));
            let title = "Recording saved";
            let facts = Facts { dims: None, ran: Some(ran), bytes: exit.bytes };
            self.show_toast(output, ToastBody::Saved { path: exit.file, thumb: None, small: None, video: true, title, detail, facts }, cx);
        } else {
            let why = recorder::error_line(&exit.stderr, exit.code);
            self.show_toast(output, failed(REC_FAILED, &why), cx);
        }
        self.ctx.shell.refresh_overlays(cx);
    }

    // ── cards ────────────────────────────────────────────────────────────────

    fn show_toast(&mut self, output: String, body: ToastBody, cx: &mut Context<Self>) {
        self.toast_seq += 1;
        let id = self.toast_seq;
        let stay = Stay::new(TOAST_HOLD, Instant::now());
        self.hud.update(cx, |h, cx| {
            h.toast = Some(Toast { id, output, body, stay });
            cx.notify();
        });
        self.ctx.shell.refresh_overlays(cx);
        self.time_toast(cx);
    }

    /// Close the card when its time is over. Asked again when the pointer comes or leaves:
    /// replacing the task cancels the old timer.
    fn time_toast(&mut self, cx: &mut Context<Self>) {
        self.toast_task = self.hud.read(cx).toast.as_ref().filter(|t| t.stay.runs()).map(|t| {
            let left = t.stay.left(Instant::now());
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(left).await;
                this.update(cx, |this, cx| this.clear_toast(cx)).ok();
            })
        });
    }

    fn clear_toast(&mut self, cx: &mut Context<Self>) {
        self.toast_task = None;
        if self.hud.read(cx).toast.is_some() {
            self.hud.update(cx, |h, cx| {
                h.toast = None;
                cx.notify();
            });
            self.ctx.shell.refresh_overlays(cx);
        }
    }
}

const NO_RECORDER: &str = "no screen recorder installed";
const SHOT_FAILED: &str = "Screenshot failed";
const REC_FAILED: &str = "Recording failed";

fn failed(title: &str, message: &str) -> ToastBody {
    let mut message = cut_end(message, ERROR_CHARS);
    if let Some(first) = message.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    ToastBody::Failed { title: title.into(), message }
}

fn human_size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / f64::from(1 << 20)),
        b if b >= 1 << 10 => format!("{:.0} kB", b as f64 / 1024.0),
        b => format!("{b} B"),
    }
}

/// Ask niri for a still of the focused output (no pointer) and wait for the file.
async fn take_still(handle: &NiriHandle, cx: &AsyncApp) -> Result<Still, String> {
    // Internal stills: never on the clipboard, no niri notification (ashd fork fields).
    grab(handle, cx, |path| Action::ScreenshotScreen {
        write_to_disk: true,
        show_pointer: false,
        path: Some(path),
        copy_to_clipboard: false,
        notify: false,
    })
    .await
}

/// A window on its own (niri renders just that window); `None`: the focused one.
async fn take_window_still(handle: &NiriHandle, id: Option<u64>, cx: &AsyncApp) -> Result<Still, String> {
    grab(handle, cx, |path| Action::ScreenshotWindow {
        id,
        write_to_disk: true,
        show_pointer: false,
        path: Some(path),
        copy_to_clipboard: false,
        notify: false,
    })
        .await
}

/// Run a niri screenshot action that writes to a fresh file under the runtime dir, and wait
/// for the decoded result.
async fn grab(handle: &NiriHandle, cx: &AsyncApp, action: impl FnOnce(String) -> Action) -> Result<Still, String> {
    let path = output::still_path();
    let dir = output::runtime_dir();
    cx.background_executor()
        .spawn(async move {
            let _ = std::fs::create_dir_all(&dir);
            output::sweep_stale(&dir);
        })
        .await;
    handle.action(action(path.to_string_lossy().into_owned())).await.map_err(|e| e.to_string())?;
    cx.background_executor().spawn(async move { output::wait_for_still(&path, STILL_TIMEOUT) }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::mode_from_index;

    #[test]
    fn sizes_read_naturally() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(20 * 1024), "20 kB");
        assert_eq!(human_size(3 * 1024 * 1024 + 512 * 1024), "3.5 MB");
    }

    #[test]
    fn mode_indices_match_the_segments() {
        assert_eq!(mode_from_index(0), CaptureMode::Region);
    }
}
