//! The theme row of quick settings: the name of the theme; a click opens the theme switcher,
//! which is where one is chosen.

use gpui::App;
use ashd_ipc::{PanelOp, Request};
use ashd_shell_core::ShellHandle;

/// The full theme switcher (cards, preview, "apply to").
pub fn open_switcher(shell: &ShellHandle, cx: &mut App) {
    shell.request(Request::ThemeSwitcher { op: PanelOp::Open }, None, cx);
}
