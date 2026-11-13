//! rice GPUI kit: the [`Theme`] global, shared components, [`TextInput`], icons and
//! animation helpers. Every surface of the shell is drawn with these.
//!
//! ```ignore
//! gpui_platform::application().with_assets(rice_ui::Assets).run(|cx| {
//!     rice_ui::init(rice_tokens::ThemeName::Ash, cx);
//!     // … open windows; in views:
//!     let t = rice_ui::theme(cx).clone();
//!     div().bg(t.surface).child(rice_ui::label("cpu", cx))
//! });
//! ```

pub mod anim;
mod assets;
pub mod controls;
pub mod icons;
pub mod overlays;
pub mod text_input;
pub mod theme;
pub mod ui;

pub use assets::Assets;
pub use controls::*;
pub use icons::{Icon, app_icon, icon, spinner};
pub use overlays::*;
pub use text_input::{TextInput, TextInputEvent};
pub use theme::{Theme, color, current_theme_name, metrics, set_theme, theme};
pub use ui::*;

/// Theme global + TextInput key bindings. Call once at startup, before opening windows.
pub fn init(theme_name: rice_tokens::ThemeName, cx: &mut gpui::App) {
    anim::init_from_env();
    theme::init(theme_name, cx);
    text_input::bind_keys(cx);
}
