//! Stroke icons (24 grid, 1.6 stroke, round caps) from `rice/assets/icons/*.svg`
//! (fm's set + the glyphs of docs/design/pages/sys-07-icons.html).
//! Tinted with the element's text colour: `icon(Icon::Wifi, 16.).text_color(t.fg)`.
//!
//! Adding an icon (additive edit, list it in your report): drop `name.svg` into
//! `rice/assets/icons/` (stroke `#000`, it is recoloured) and add a line below.

use gpui::{Svg, prelude::*, px, svg};

macro_rules! icons {
    ($($variant:ident => $file:literal),* $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
        pub enum Icon { $($variant),* }
        impl Icon {
            pub const ALL: &'static [Icon] = &[$(Icon::$variant),*];
            /// Asset path (`icons/<file>.svg`).
            pub fn path(self) -> &'static str {
                match self { $(Icon::$variant => concat!("icons/", $file, ".svg")),* }
            }
        }
    };
}

icons! {
    // fm set
    File => "file", Folder => "folder", Sliders => "sliders", Image => "image", Code => "code",
    Pin => "pin", Grid => "grid", Clipboard => "clipboard", Trash => "trash",
    ChevronRight => "chevron_right", ChevronLeft => "chevron_left", ChevronDown => "chevron_down",
    ChevronUp => "chevron_up", Search => "search", Minus => "minus", Plus => "plus", List => "list",
    Pause => "pause", Play => "play", Music => "music", Eject => "eject", Eye => "eye",
    Fullscreen => "fullscreen", Close => "close", Globe => "globe", Terminal => "terminal",
    Home => "home", Disk => "disk", Archive => "archive", Link => "link", Download => "download",
    Tag => "tag", Copy => "copy", Move => "move", Pencil => "pencil", Info => "info",
    Check => "check", Video => "video", Refresh => "refresh", GitBranch => "git_branch",
    Lock => "lock",
    // design set (sys-07)
    Activity => "act", Battery => "bat", Calc => "calc", Canvas => "canvas", Chat => "chat",
    Clip => "clip", Columns => "cols", Fit => "fit", Left => "left", Note => "note",
    Right => "right", SkipBack => "skipb", SkipForward => "skipf", Swatch => "swatch",
    Term => "term", Text => "text", Volume => "vol", Wifi => "wifi",
}

/// An icon element of `size` px. Colour it with `.text_color(..)`; it does not inherit.
pub fn icon(icon: Icon, size: f32) -> Svg {
    svg().path(icon.path()).size(px(size)).flex_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_an_asset() {
        for ic in Icon::ALL {
            assert!(crate::Assets::get(ic.path()).is_some(), "missing asset for {ic:?}: {}", ic.path());
        }
    }
}
