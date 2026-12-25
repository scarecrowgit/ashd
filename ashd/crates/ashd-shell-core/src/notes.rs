//! Opening the notification centre on one note: a toast's "Reply" (the passive overlay has no
//! keyboard) or a click on a toast hands the note over, the centre picks it up when it opens.
//!
//! ```ignore
//! ashd_shell_core::notes::open_on(&self.ctx.shell, NoteTarget { id, reply: true }, cx); // toasts
//! if let Some(n) = ashd_shell_core::notes::take(cx) { .. }                              // on_open
//! ```

use gpui::{App, Global};
use ashd_ipc::{PanelOp, Request};

use crate::ShellHandle;

/// Which note, and what to do with it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NoteTarget {
    /// The notification's id (as in `NotificationsState`).
    pub id: u32,
    /// Open its reply field.
    pub reply: bool,
}

#[derive(Default)]
struct Pending(Option<NoteTarget>);

impl Global for Pending {}

/// Open the notification centre on `target`. When the centre is open already it is asked again:
/// its `on_request` runs, where it may [`take`] the target too.
pub fn open_on(shell: &ShellHandle, target: NoteTarget, cx: &mut App) {
    cx.set_global(Pending(Some(target)));
    shell.request(Request::Notifications { op: PanelOp::Open }, None, cx);
}

/// The note the centre was opened for, once.
pub fn take(cx: &mut App) -> Option<NoteTarget> {
    cx.try_global::<Pending>()?;
    cx.global_mut::<Pending>().0.take()
}
