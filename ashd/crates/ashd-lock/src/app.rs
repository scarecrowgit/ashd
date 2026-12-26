//! Wayland side: ext-session-lock-v1 via smithay-client-toolkit, one lock surface per
//! output (created/destroyed on hotplug), keyboard (xkbcommon through sctk) and pointer
//! and touch input, frame-callback-driven rendering with ashd-gfx. Authentication: [`Flow`]
//! decides, the PAM worker (`pam.rs`) executes ([`App::exec`]). Keys, clicks and taps reach
//! the flow as [`Input`] (it starts PAM on the first one); pointer motion does not.

use std::{ffi::c_void, ptr::NonNull, time::Instant};

use ashd_gfx::{
    Gfx, SurfaceTarget, Text,
    wl::{FractionalScaleHandler, ScaleGlobals, SurfaceScale},
};
use ashd_lockui::{LockAction, LockPointer, LockUi, Spot};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData},
    output::{OutputHandler, OutputState},
    reexports::calloop::LoopHandle,
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keymap, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler, cursor_shape::CursorShapeManager},
        touch::TouchHandler,
    },
    session_lock::{SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface, SessionLockSurfaceConfigure},
};
use wayland_client::{
    Connection, Proxy, QueueHandle,
    protocol::{
        wl_keyboard::WlKeyboard, wl_output::WlOutput, wl_pointer::WlPointer, wl_seat::WlSeat, wl_surface::WlSurface,
        wl_touch::WlTouch,
    },
};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1};
use crate::{
    english::English,
    flow::{Cmd, Flow, Input},
    keyboard,
    logind::{self, Logind},
    media,
    pam::{AuthEvent, AuthOutcome, Worker},
};

/// One lock surface. Field order = drop order: the wgpu surface goes before the
/// `wl_surface` it renders into.
struct LockSurf {
    target: Option<SurfaceTarget>,
    scale: SurfaceScale,
    lock: SessionLockSurface,
    output: WlOutput,
    /// Logical size from the last configure.
    size: Option<(u32, u32)>,
    dirty: bool,
    frame_pending: bool,
}

/// Exit status requested by protocol events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// Unlocked after a successful authentication.
    Unlocked,
    /// The compositor refused the lock (another locker is active) — never locked.
    Refused,
    /// The compositor ended an established lock by itself.
    FinishedByCompositor,
}

pub struct App {
    // GPU state first: dropped before the Wayland objects.
    surfaces: Vec<LockSurf>,
    gfx: Option<Gfx>,
    text: Text,
    pub ui: LockUi,
    conn: Connection,
    qh: QueueHandle<App>,
    loop_handle: LoopHandle<'static, App>,
    registry: RegistryState,
    compositor: CompositorState,
    outputs: OutputState,
    seats: SeatState,
    lock_state: SessionLockState,
    scales: ScaleGlobals,
    cursor_shapes: Option<CursorShapeManager>,
    lock: Option<SessionLock>,
    locked: bool,
    keyboard: Option<WlKeyboard>,
    pointer: Option<(WlPointer, Option<WpCursorShapeDeviceV1>)>,
    touch: Option<WlTouch>,
    mods: Modifiers,
    layouts: Vec<String>,
    layout_index: u32,
    auth: Worker,
    flow: Flow,
    /// Deadline of the armed retry timer (`Flow::next_wakeup`).
    retry_timer: Option<Instant>,
    /// A resume / lid opening reported before the lock was established (the locker was
    /// started for a suspend and the machine slept before `locked`): applied on `locked`.
    wake_pending: bool,
    pub logind: Logind,
    media: media::Control,
    pub english: English,
    pub exit: Option<Exit>,
    gfx_failed: bool,
}

pub struct AppInit {
    pub conn: Connection,
    pub globals: wayland_client::globals::GlobalList,
    pub qh: QueueHandle<App>,
    pub loop_handle: LoopHandle<'static, App>,
    pub ui: LockUi,
    /// The PAM worker (`pam::spawn_worker`).
    pub auth_tx: Worker,
    pub logind: Logind,
    pub media: media::Control,
    pub english: English,
}

impl App {
    pub fn new(init: AppInit) -> anyhow::Result<Self> {
        let AppInit { conn, globals, qh, loop_handle, ui, auth_tx, mut logind, media, english } = init;
        if let Some(wake) = logind.take_wake()
            && let Err(e) = loop_handle.insert_source(wake, |ev, _, app: &mut App| {
                if let smithay_client_toolkit::reexports::calloop::channel::Event::Msg(()) = ev {
                    app.wake();
                }
            })
        {
            tracing::warn!("wake events unavailable: {e}");
        }
        let compositor = CompositorState::bind(&globals, &qh).map_err(|e| anyhow::anyhow!("wl_compositor: {e}"))?;
        let lock_state = SessionLockState::new(&globals, &qh);
        // GPU before locking; without it the lock still works, just undrawn (typing blind
        // still unlocks) — refusing to lock would be the worse failure.
        let display = NonNull::new(conn.backend().display_ptr().cast::<c_void>());
        let gfx = match display {
            // SAFETY: the display pointer belongs to `conn`, which `App` keeps alive and
            // which outlives `gfx` (field order).
            Some(d) => match unsafe { Gfx::with_wayland_display(d) } {
                Ok(g) => Some(g),
                Err(e) => {
                    tracing::error!("GPU init failed, the lock screen will not be drawn: {e:#}");
                    None
                }
            },
            None => None,
        };
        Ok(Self {
            surfaces: Vec::new(),
            gfx,
            text: Text::new(),
            ui,
            registry: RegistryState::new(&globals),
            outputs: OutputState::new(&globals, &qh),
            seats: SeatState::new(&globals, &qh),
            scales: ScaleGlobals::bind(&globals, &qh),
            cursor_shapes: CursorShapeManager::bind(&globals, &qh).ok(),
            compositor,
            lock_state,
            lock: None,
            locked: false,
            keyboard: None,
            pointer: None,
            touch: None,
            mods: Modifiers::default(),
            layouts: Vec::new(),
            layout_index: 0,
            auth: auth_tx,
            flow: Flow::new(),
            retry_timer: None,
            wake_pending: false,
            logind,
            media,
            english,
            exit: None,
            gfx_failed: false,
            conn,
            qh,
            loop_handle,
        })
    }

    /// Request the lock. Errors only if the compositor lacks ext-session-lock-v1.
    pub fn lock(&mut self) -> anyhow::Result<()> {
        let lock = self
            .lock_state
            .lock(&self.qh)
            .map_err(|e| anyhow::anyhow!("the compositor does not support ext-session-lock-v1 ({e})"))?;
        self.lock = Some(lock);
        self.ensure_surfaces();
        Ok(())
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// One lock surface per output (also for outputs that appear later).
    fn ensure_surfaces(&mut self) {
        let Some(lock) = &self.lock else { return };
        for output in self.outputs.outputs() {
            if self.surfaces.iter().any(|s| s.output == output) {
                continue;
            }
            let name = self.outputs.info(&output).and_then(|i| i.name).unwrap_or_else(|| "?".into());
            tracing::info!("lock surface for output {name}");
            let wl_surface = self.compositor.create_surface(&self.qh);
            let scale = self.scales.attach(&wl_surface, &self.qh);
            let lock_surface = lock.create_lock_surface(wl_surface, &output, &self.qh);
            self.surfaces.push(LockSurf {
                target: None,
                scale,
                lock: lock_surface,
                output,
                size: None,
                dirty: true,
                frame_pending: false,
            });
        }
    }

    fn surface_index(&self, surface: &WlSurface) -> Option<usize> {
        self.surfaces.iter().position(|s| s.lock.wl_surface() == surface)
    }

    pub fn mark_all_dirty(&mut self) {
        for s in &mut self.surfaces {
            s.dirty = true;
        }
    }

    fn apply(&mut self, action: LockAction) {
        match action {
            LockAction::None => {}
            LockAction::Redraw => self.mark_all_dirty(),
            LockAction::Authenticate(pw) => {
                let cmds = self.flow.submit(pw);
                self.exec(cmds);
                self.mark_all_dirty();
            }
            LockAction::Power(a) => {
                self.logind.send(logind::Command::Power(a));
                self.mark_all_dirty();
            }
            LockAction::PlayPause => {
                self.media.play_pause();
                self.mark_all_dirty();
            }
        }
    }

    /// Run the flow's commands on the PAM worker.
    fn exec(&mut self, cmds: Vec<Cmd>) {
        for cmd in cmds {
            tracing::debug!("auth: {cmd:?}");
            let alive = match cmd {
                Cmd::Start(id) => {
                    let ok = self.auth.start(id);
                    if !ok {
                        tracing::error!("auth worker is gone");
                        // Counts as a transaction that ended at once: bounded retries.
                        let outcome = AuthOutcome::Error("Authentication unavailable".into());
                        let more = self.flow.event(AuthEvent::Done { id, outcome }, &mut self.ui, Instant::now());
                        self.exec(more);
                    }
                    ok
                }
                Cmd::Answer(id, pw) => self.auth.answer(id, pw),
                Cmd::Cancel(id) => self.auth.cancel(id),
            };
            if !alive {
                tracing::error!("auth worker is gone");
            }
        }
        let awaiting = self.flow.awaiting_input();
        if awaiting != self.ui.awaiting_input {
            self.ui.awaiting_input = awaiting;
            self.mark_all_dirty();
        }
        // Backoff restarts: wake the loop when the flow wants to retry.
        let next = self.flow.next_wakeup();
        if next.is_some() && next != self.retry_timer {
            self.retry_timer = next;
            if let Some(at) = next {
                let timer = smithay_client_toolkit::reexports::calloop::timer::Timer::from_deadline(at);
                let r = self.loop_handle.insert_source(timer, |_, _, app: &mut App| {
                    app.retry_timer = None;
                    let cmds = app.flow.tick(Instant::now());
                    app.exec(cmds);
                    app.mark_all_dirty();
                    smithay_client_toolkit::reexports::calloop::timer::TimeoutAction::Drop
                });
                if let Err(e) = r {
                    tracing::error!("retry timer: {e}");
                }
            }
        }
    }

    /// The session lock is established. Nothing starts by itself (`flow.rs`): the lock
    /// waits for input, unless the machine already resumed from the sleep it was taken for.
    fn begin_auth(&mut self) {
        let cmds = self.flow.begin();
        self.exec(cmds);
        if std::mem::take(&mut self.wake_pending) {
            tracing::info!("resumed before the lock was established: face check");
            self.wake();
        } else {
            tracing::info!("waiting for input before starting authentication");
        }
    }

    /// Resume or lid opened.
    fn wake(&mut self) {
        // The battery level was read before the sleep (the lock comes up on
        // PrepareForSleep), and the periodic refresh in `main` runs on a clock that stands
        // still while suspended: after a night on the charger it still said 25 %.
        self.ui.battery = ashd_lockui::battery::read();
        self.mark_all_dirty();
        if !self.locked {
            self.wake_pending = true;
        } else if self.ui.phase != ashd_lockui::Phase::Unlocked {
            let cmds = self.flow.wake(&self.ui);
            self.exec(cmds);
            self.ui.ask();
            self.mark_all_dirty();
        }
    }

    /// Hand user input to the flow (before the UI sees the same input).
    fn user_input(&mut self, input: Input) {
        if input != Input::Passive && self.ui.phase != ashd_lockui::Phase::Unlocked {
            let cmds = self.flow.input(&self.ui, input);
            self.exec(cmds);
        }
    }

    /// What a press at (`x`, `y`) means to the flow: nothing on a power button or the player,
    /// Enter on the arrow, else `wish` (somebody wants in).
    fn press_kind(&self, size: (f64, f64), x: f64, y: f64, wish: Input) -> Input {
        match self.ui.spot_at(size, x, y) {
            Some(Spot::Button(_) | Spot::Media) => Input::Passive,
            Some(Spot::Submit) => Input::Press,
            _ => wish,
        }
    }

    /// A left click or a tap at (`x`, `y`) on surface `i`: a button, or a wish to get in
    /// (starts / repeats the face check).
    fn press(&mut self, i: usize, x: f64, y: f64) {
        let Some((w, h)) = self.surfaces[i].size else { return };
        let size = (f64::from(w), f64::from(h));
        let kind = self.press_kind(size, x, y, Input::Rescan);
        self.user_input(kind);
        let a = self.ui.pointer(LockPointer::Press { x, y }, size);
        self.apply(a);
    }

    pub fn on_auth(&mut self, event: AuthEvent) {
        match &event {
            AuthEvent::Info { .. } | AuthEvent::Prompt { .. } => {}
            AuthEvent::Done { outcome: AuthOutcome::Ok, .. } => tracing::info!("authenticated"),
            AuthEvent::Done { outcome: AuthOutcome::Denied, .. } => {
                tracing::info!("PAM: not authenticated (wrong password, no face match or cancelled prompt)");
            }
            AuthEvent::Done { outcome: AuthOutcome::Error(m), .. } => tracing::warn!("authentication error: {m}"),
        }
        let cmds = self.flow.event(event, &mut self.ui, Instant::now());
        self.exec(cmds);
        if self.ui.phase == ashd_lockui::Phase::Unlocked {
            // The open line and the fade give niri the time; the user is in either way.
            self.english.unlocked();
        }
        self.mark_all_dirty();
    }

    /// Draw every dirty surface that is not waiting for a frame callback. Returns whether
    /// a skipped frame should be retried soon.
    pub fn render_dirty(&mut self) -> bool {
        let mut retry = false;
        let Some(gfx) = self.gfx.as_mut() else { return false };
        if self.gfx_failed {
            return false;
        }
        let display = NonNull::new(self.conn.backend().display_ptr().cast::<c_void>());
        for s in &mut self.surfaces {
            let Some((w, h)) = s.size else { continue };
            if !s.dirty || s.frame_pending {
                continue;
            }
            let scale = s.scale.scale();
            let wl_surface = s.lock.wl_surface().clone();
            match &mut s.target {
                Some(t) => {
                    if t.logical != (f64::from(w), f64::from(h)) || t.scale != scale {
                        t.resize(gfx, w, h, scale);
                    }
                }
                None => {
                    let (Some(display), Some(surface_ptr)) = (display, NonNull::new(wl_surface.id().as_ptr().cast::<c_void>()))
                    else {
                        continue;
                    };
                    // SAFETY: both pointers belong to live objects owned by `self`
                    // (`conn`, the lock surface) that outlive the target (field order).
                    match unsafe { SurfaceTarget::from_wayland(gfx, display, surface_ptr, w, h, scale) } {
                        Ok(t) => s.target = Some(t),
                        Err(e) => {
                            tracing::error!("cannot render to the lock surface: {e:#}");
                            self.gfx_failed = true;
                            return false;
                        }
                    }
                }
            }
            let Some(target) = s.target.as_mut() else { continue };
            s.scale.apply(&wl_surface, w, h);
            wl_surface.frame(&self.qh, FrameCallbackData(wl_surface.clone()));
            match gfx.render(target, &mut self.text, &mut self.ui) {
                Ok(true) => {
                    s.dirty = false;
                    s.frame_pending = true;
                }
                Ok(false) => retry = true,
                Err(e) => {
                    tracing::error!("render failed: {e:#}");
                    retry = true;
                }
            }
        }
        retry
    }

    /// `unlock_and_destroy`, then make sure the compositor has it before we go away.
    pub fn unlock(&mut self) {
        if let Some(lock) = self.lock.take() {
            lock.unlock();
            let _ = self.conn.roundtrip();
        }
        self.surfaces.clear();
        let _ = self.conn.flush();
        self.exit = Some(Exit::Unlocked);
    }

    pub fn exit_requested(&self) -> Option<Exit> {
        self.exit
    }

    pub fn has_lock(&self) -> bool {
        self.lock.is_some()
    }

    fn key(&mut self, event: &KeyEvent) {
        let input = keyboard::translate(event, &self.mods);
        // Every key counts (modifiers too): the first one starts the face check. Escape on
        // an empty field asks for another scan.
        let kind = if input == Some(ashd_lockui::LockInput::Escape) { Input::Rescan } else { Input::Press };
        self.user_input(kind);
        if let Some(input) = input {
            let a = self.ui.input(input);
            self.apply(a);
        } else if self.ui.ask() || matches!(event.keysym, Keysym::Caps_Lock) {
            // Shift, Caps Lock, a dead key: enough to show the field.
            self.mark_all_dirty();
        }
    }

    fn update_layout_badge(&mut self) {
        // The layout from before the lock comes back while the screen fades: no news here.
        if self.ui.phase == ashd_lockui::Phase::Unlocked {
            return;
        }
        self.ui.layout = self.layouts.get(self.layout_index as usize).cloned();
    }
}

// ── session lock ──────────────────────────────────────────────────────────────

impl SessionLockHandler for App {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        tracing::info!("session locked");
        self.locked = true;
        self.logind.send(logind::Command::SetLockedHint(true));
        self.english.locked();
        self.begin_auth();
    }

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        if self.locked {
            tracing::warn!("the compositor ended the lock");
            self.exit = Some(Exit::FinishedByCompositor);
        } else {
            self.exit = Some(Exit::Refused);
        }
        // `finished` without `locked`: the lock object must just be destroyed.
        self.surfaces.clear();
        self.lock = None;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _serial: u32,
    ) {
        if let Some(i) = self.surface_index(surface.wl_surface()) {
            let s = &mut self.surfaces[i];
            s.size = Some((configure.new_size.0.max(1), configure.new_size.1.max(1)));
            s.dirty = true;
            // A configure must be answered by a commit with a buffer of the new size;
            // do not wait for an old frame callback.
            s.frame_pending = false;
        }
    }
}

// ── compositor / output ───────────────────────────────────────────────────────

impl CompositorHandler for App {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, factor: i32) {
        if let Some(i) = self.surface_index(surface)
            && self.surfaces[i].scale.set_integer(factor)
        {
            self.surfaces[i].dirty = true;
            self.surfaces[i].frame_pending = false;
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: wayland_client::protocol::wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        let animating = ashd_gfx::Draw::animating(&self.ui);
        if let Some(i) = self.surface_index(surface) {
            let s = &mut self.surfaces[i];
            s.frame_pending = false;
            if animating {
                s.dirty = true;
            }
        }
    }

    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl FractionalScaleHandler for App {
    fn preferred_fractional_scale(&mut self, surface: &WlSurface, scale_120: u32) {
        if let Some(i) = self.surface_index(surface)
            && self.surfaces[i].scale.set_fractional(scale_120)
        {
            tracing::info!("fractional scale {}", f64::from(scale_120) / 120.0);
            self.surfaces[i].dirty = true;
            self.surfaces[i].frame_pending = false;
        }
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        // Hotplug while locked: the new output needs its lock surface too.
        self.ensure_surfaces();
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        let before = self.surfaces.len();
        self.surfaces.retain(|s| s.output != output);
        if self.surfaces.len() != before {
            tracing::info!("output removed, lock surface dropped");
        }
    }
}

// ── seat: keyboard + pointer ──────────────────────────────────────────────────

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: WlSeat, capability: Capability) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            let repeat = Box::new(|app: &mut App, _: &WlKeyboard, event: KeyEvent| app.key(&event));
            match self.seats.get_keyboard_with_repeat(qh, &seat, None, self.loop_handle.clone(), repeat) {
                Ok(k) => self.keyboard = Some(k),
                Err(e) => tracing::error!("keyboard: {e}"),
            }
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            match self.seats.get_pointer(qh, &seat) {
                Ok(p) => {
                    let shape = self.cursor_shapes.as_ref().map(|m| m.get_shape_device(&p, qh));
                    self.pointer = Some((p, shape));
                }
                Err(e) => tracing::error!("pointer: {e}"),
            }
        }
        if capability == Capability::Touch && self.touch.is_none() {
            match self.seats.get_touch(qh, &seat) {
                Ok(t) => self.touch = Some(t),
                Err(e) => tracing::error!("touch: {e}"),
            }
        }
    }

    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat, capability: Capability) {
        if capability == Capability::Keyboard
            && let Some(k) = self.keyboard.take()
        {
            k.release();
        }
        if capability == Capability::Pointer
            && let Some((p, shape)) = self.pointer.take()
        {
            if let Some(s) = shape {
                s.destroy();
            }
            p.release();
        }
        if capability == Capability::Touch
            && let Some(t) = self.touch.take()
        {
            t.release();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl KeyboardHandler for App {
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: &WlSurface, _: u32, _: &[u32], _: &[Keysym]) {}

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: &WlSurface, _: u32) {}

    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        self.key(&event);
    }

    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        self.key(&event);
    }

    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, _: KeyEvent) {}

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        layout: u32,
    ) {
        let changed = self.mods.caps_lock != modifiers.caps_lock || self.layout_index != layout;
        self.mods = modifiers;
        self.layout_index = layout;
        if changed {
            self.ui.caps_lock = modifiers.caps_lock;
            self.update_layout_badge();
            self.mark_all_dirty();
        }
    }

    fn update_keymap(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, keymap: Keymap<'_>) {
        let text = keymap.as_string();
        if tracing::enabled!(tracing::Level::DEBUG) {
            for l in text.lines().filter(|l| l.contains("xkb_symbols") || l.trim_start().starts_with("name[")) {
                tracing::debug!("keymap: {}", l.trim());
            }
        }
        let layouts = keyboard::layout_names(&text);
        // Virtual keyboards (wtype, remote input) upload anonymous keymaps for a moment;
        // keep showing the last named layouts then.
        if !layouts.is_empty() {
            tracing::info!("keyboard layouts: {layouts:?}");
            self.layouts = layouts;
        }
        self.update_layout_badge();
        self.mark_all_dirty();
    }
}

impl PointerHandler for App {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlPointer, events: &[PointerEvent]) {
        for ev in events {
            let Some(i) = self.surface_index(&ev.surface) else { continue };
            let Some((w, h)) = self.surfaces[i].size else { continue };
            let size = (f64::from(w), f64::from(h));
            let (x, y) = ev.position;
            // Enter / motion / scrolling never start authentication (a nudged touchpad, the
            // cursor under the new surface); buttons do.
            let input = match ev.kind {
                PointerEventKind::Enter { serial } => {
                    if let Some((_, Some(shape))) = &self.pointer {
                        shape.set_shape(serial, Shape::Default);
                    }
                    LockPointer::Motion { x, y }
                }
                PointerEventKind::Leave { .. } => LockPointer::Leave,
                PointerEventKind::Motion { .. } => LockPointer::Motion { x, y },
                // BTN_LEFT: a button, or a wish to get in.
                PointerEventKind::Press { button: 0x110, .. } => {
                    self.press(i, x, y);
                    continue;
                }
                PointerEventKind::Press { .. } => {
                    let kind = self.press_kind(size, x, y, Input::Press);
                    self.user_input(kind);
                    if kind != Input::Passive {
                        self.ui.ask();
                    }
                    self.mark_all_dirty();
                    continue;
                }
                _ => continue,
            };
            let a = self.ui.pointer(input, size);
            self.apply(a);
        }
    }
}

impl TouchHandler for App {
    /// A tap is a click: a button, or start / repeat the face check.
    fn down(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: u32, _: u32, surface: WlSurface, _: i32, position: (f64, f64)) {
        if let Some(i) = self.surface_index(&surface) {
            self.press(i, position.0, position.1);
        }
    }

    fn up(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: u32, _: u32, _: i32) {}
    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: u32, _: i32, _: (f64, f64)) {}
    fn shape(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: i32, _: f64, _: f64) {}
    fn orientation(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: i32, _: f64) {}
    fn cancel(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch) {}
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

smithay_client_toolkit::delegate_registry!(App);
smithay_client_toolkit::delegate_dispatch2!(App);
