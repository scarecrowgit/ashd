//! The keyboard stays in the open modal.
//!
//! GPUI does not notice when the control with the keyboard focus goes off the screen ("Disconnect"
//! on the page it takes away, "Remove" of the last entry, a player's button when the player quits).
//! Keys then go to the window's root node, past the panel and past the host's own Escape: the
//! surface holds the keyboard exclusively and nothing answers. So the overlay host looks after
//! every frame of a modal whether that frame drew what has the focus, and takes it back if not:
//! to the panel's own first focus, else to the surface.

use gpui::{App, Context, FocusHandle, Window};

use crate::surfaces::SurfaceRoot;

/// Notices that what had the focus is gone. A control that has just been given the focus is drawn
/// only with the next frame, so a missing one counts when it is missing twice running.
pub(crate) struct Lost<T>(Option<T>);

impl<T> Default for Lost<T> {
    fn default() -> Self {
        Self(None)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Keyboard {
    /// It is on something one can see.
    Here,
    /// Ask again after the next frame.
    Unsure,
    /// Take it back.
    Gone,
}

impl<T: PartialEq> Lost<T> {
    /// `focused`: what has the focus, and whether the last frame drew it.
    pub(crate) fn look(&mut self, focused: Option<(T, bool)>) -> Keyboard {
        match focused {
            Some((_, true)) => {
                self.0 = None;
                Keyboard::Here
            }
            Some((f, false)) if self.0.as_ref() != Some(&f) => {
                self.0 = Some(f);
                Keyboard::Unsure
            }
            _ => {
                self.0 = None;
                Keyboard::Gone
            }
        }
    }
}

/// What the modal surface knows about its keyboard.
#[derive(Default)]
pub(crate) struct Watch {
    lost: Lost<FocusHandle>,
    /// What the panel focused first: its root or its text field.
    home: Option<FocusHandle>,
}

/// Look once the frame being built is on the screen. Call it from the render of an open modal.
pub(crate) fn watch(window: &mut Window, cx: &mut Context<SurfaceRoot>) {
    cx.on_next_frame(window, look);
}

fn look(root: &mut SurfaceRoot, window: &mut Window, cx: &mut Context<SurfaceRoot>) {
    if root.closing || root.lingering {
        return;
    }
    let focused = window.focused(cx).map(|f| {
        let drawn = f.is_rendered(window);
        (f, drawn)
    });
    match root.keyboard.lost.look(focused.clone()) {
        Keyboard::Here => {
            if root.keyboard.home.is_none() {
                root.keyboard.home = focused.map(|(f, _)| f).filter(|f| root.focus.as_ref() != Some(f));
            }
        }
        Keyboard::Unsure => watch(window, cx),
        Keyboard::Gone => take_back(root, window, cx),
    }
}

fn take_back(root: &SurfaceRoot, window: &mut Window, cx: &mut App) {
    let home = root.keyboard.home.as_ref().filter(|f| f.is_rendered(window));
    if let Some(f) = home.or(root.focus.as_ref()).cloned() {
        tracing::debug!("the control with the keyboard is gone: the panel takes it back");
        f.focus(window, cx);
        window.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_control_that_left_the_screen_gives_the_keyboard_back() {
        // "Disconnect" had the focus and went with its page
        let mut l = Lost::default();
        assert_eq!(l.look(Some(("disconnect", true))), Keyboard::Here);
        assert_eq!(l.look(Some(("disconnect", false))), Keyboard::Unsure);
        assert_eq!(l.look(Some(("disconnect", false))), Keyboard::Gone);
        assert_eq!(l.look(Some(("panel", true))), Keyboard::Here);
        // a password field gets the focus before it is drawn: hands off
        assert_eq!(l.look(Some(("password", false))), Keyboard::Unsure);
        assert_eq!(l.look(Some(("password", true))), Keyboard::Here);
        // one goes and a new field takes over in between
        assert_eq!(l.look(Some(("row", false))), Keyboard::Unsure);
        assert_eq!(l.look(Some(("password", false))), Keyboard::Unsure);
        assert_eq!(l.look(None), Keyboard::Gone, "nothing has it");
    }
}
