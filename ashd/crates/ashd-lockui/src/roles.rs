//! TEMPORARY, for the coordinator: the three colour roles the Lumen restyle adds
//! (`strong`, `subtle`, `line_3`), here only until `ashd_tokens::Colors` has them. Then
//! delete this file and read them from the tokens in `draw::Palette::of` (its only user).
//!
//! Lumen: `kit/mock/RULES.md` (ink-strong, ink-subtle, line-3). Ash: what `ashd-am`'s
//! `theme.rs` derives for the same roles.

use ashd_tokens::{Rgba, ThemeName};

pub(crate) struct Roles {
    /// Headings, typed text, the thing under the pointer.
    pub strong: Rgba,
    /// Meta text, placeholders, resting buttons.
    pub subtle: Rgba,
    /// The line of a field that waits for input.
    pub line_3: Rgba,
}

pub(crate) const fn roles(theme: ThemeName) -> Roles {
    match theme {
        ThemeName::Lumen => Roles { strong: Rgba::rgb(0xFFFFFF), subtle: Rgba::rgb(0x808080), line_3: Rgba::rgb(0x5A5A5A) },
        ThemeName::Ash => Roles { strong: Rgba::rgb(0xDAD7CF), subtle: Rgba::rgb(0x8A877F), line_3: Rgba::rgb(0x64635D) },
    }
}
