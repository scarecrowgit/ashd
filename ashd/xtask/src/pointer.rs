//! A virtual pointer (`zwlr_virtual_pointer_v1`) on the headless parent (sway), which hands its
//! events to the nested niri window like a physical mouse: absolute motion and button presses
//! with a position that stays. `wlrctl pointer …` does the same one event per process, and the
//! headless seat has no pointer of its own, so between two `wlrctl` runs it has no pointer
//! capability and loses the pointer focus: a `move` followed by a `click` never reaches a
//! surface. One long-lived virtual pointer keeps the capability (and the focus) for the whole
//! scenario.

use std::{os::unix::net::UnixStream, time::Instant};

use anyhow::{Context, Result};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_pointer::ButtonState, wl_registry, wl_seat},
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1, zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

use crate::nested::Session;

/// evdev button codes.
pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;

struct State;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
wayland_client::delegate_noop!(State: ignore wl_seat::WlSeat);
wayland_client::delegate_noop!(State: ZwlrVirtualPointerManagerV1);
wayland_client::delegate_noop!(State: ZwlrVirtualPointerV1);

pub struct Pointer {
    queue: EventQueue<State>,
    ptr: ZwlrVirtualPointerV1,
    start: Instant,
    /// Output size the absolute coordinates are relative to.
    extent: (u32, u32),
}

impl Pointer {
    /// A virtual pointer on the session's parent compositor; coordinates are output pixels of a
    /// `w`x`h` output.
    pub fn connect(session: &Session, w: u32, h: u32) -> Result<Pointer> {
        let sock = session.root.join(&session.parent_display);
        let stream = UnixStream::connect(&sock).with_context(|| format!("connecting to {}", sock.display()))?;
        let conn = Connection::from_socket(stream).context("wayland connection")?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn).context("registry")?;
        let qh = queue.handle();
        let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=7, ()).context("wl_seat")?;
        let mgr: ZwlrVirtualPointerManagerV1 =
            globals.bind(&qh, 1..=2, ()).context("zwlr_virtual_pointer_manager_v1 (the parent compositor must be wlroots)")?;
        let ptr = mgr.create_virtual_pointer(Some(&seat), &qh, ());
        queue.roundtrip(&mut State).context("roundtrip after creating the pointer")?;
        Ok(Pointer { queue, ptr, start: Instant::now(), extent: (w, h) })
    }

    fn time(&self) -> u32 {
        self.start.elapsed().as_millis() as u32
    }

    /// Move to output pixel (x, y).
    pub fn move_to(&mut self, x: i32, y: i32) -> Result<()> {
        self.ptr.motion_absolute(self.time(), x.max(0) as u32, y.max(0) as u32, self.extent.0, self.extent.1);
        self.ptr.frame();
        self.queue.roundtrip(&mut State).context("roundtrip after motion")?;
        Ok(())
    }

    /// Press (`true`) or release `button` where the pointer is (drags: press, `glide_to`, release).
    pub fn button(&mut self, button: u32, pressed: bool) -> Result<()> {
        let state = if pressed { ButtonState::Pressed } else { ButtonState::Released };
        self.ptr.button(self.time(), button, state);
        self.ptr.frame();
        self.queue.roundtrip(&mut State).context("roundtrip after button")?;
        Ok(())
    }

    /// Move from (x0, y0) to (x1, y1) in `steps` motions `step_ms` apart (a drag a toolkit
    /// recognises: past its threshold, with motion in between).
    pub fn glide(&mut self, from: (i32, i32), to: (i32, i32), steps: u32, step_ms: u64) -> Result<()> {
        for i in 1..=steps.max(1) {
            let f = i as f64 / steps.max(1) as f64;
            let x = from.0 as f64 + (to.0 - from.0) as f64 * f;
            let y = from.1 as f64 + (to.1 - from.1) as f64 * f;
            self.move_to(x.round() as i32, y.round() as i32)?;
            std::thread::sleep(std::time::Duration::from_millis(step_ms));
        }
        Ok(())
    }

    /// Press and release `button` (`BTN_*`) where the pointer is.
    pub fn click(&mut self, button: u32) -> Result<()> {
        for (state, wait) in [(ButtonState::Pressed, 60), (ButtonState::Released, 0)] {
            self.ptr.button(self.time(), button, state);
            self.ptr.frame();
            self.queue.roundtrip(&mut State).context("roundtrip after button")?;
            std::thread::sleep(std::time::Duration::from_millis(wait));
        }
        Ok(())
    }
}
