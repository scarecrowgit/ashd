//! The classic face: lock and login as they looked before Lumen (commit `08ac11d`, board
//! det-07), for themes whose `shape.design` is [`ashd_tokens::Design::Classic`] (Ash).
//!
//! Only drawing and geometry. The state machines are the ones of the crate root; what this
//! face needs of them and the other does not is data (`display_name`, `compositor`,
//! `awaiting_input`, `failed_at`, the cover). It has metrics and icons of its own, so that a
//! change to the boards' face never reaches it, and the old colours of state (`ok`, `warn`,
//! `err`): Lumen's "no red" does not apply here.
//!
//! The words are today's in both faces.

use std::sync::OnceLock;

use ashd_gfx::{
    Text, TextLayout, TextStyle,
    icon::Icon,
    text::{Generic, font_stack},
};
use ashd_tokens::{Rgba, Tokens};

mod draw;
mod greeter_draw;
mod layout;
mod media;

pub(crate) use draw::draw;
pub(crate) use greeter_draw::draw as draw_greeter;
pub(crate) use layout::SHAKE_PX;

/// The design board's face-scan glyph (LT-States, "Lock — face unlock"): corner brackets
/// and a face, 48 viewBox, stroke 1.6.
const FACE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="#000" stroke-width="1.6" stroke-linecap="round"><path d="M4 14V6h8M36 6h8v8M44 34v8h-8M12 42H4v-8"/><path d="M18 19v3M30 19v3M24 21v7h-2M18 33c3.5 3 8.5 3 12 0"/></svg>"##;

/// The old drawings, kept here because the shell's own set may be redrawn. The folder is called
/// `assets` for the Nix source filter (packages/ashd), which drops SVGs elsewhere.
pub(crate) struct Icons {
    field: Icon,
    battery: Icon,
    suspend: Icon,
    reboot: Icon,
    power_off: Icon,
    music: Icon,
    face: Icon,
}

impl Icons {
    pub fn get() -> &'static Self {
        static ICONS: OnceLock<Icons> = OnceLock::new();
        macro_rules! icon {
            ($n:literal) => {
                Icon::embedded($n, include_str!(concat!("assets/", $n, ".svg")))
            };
        }
        ICONS.get_or_init(|| Self {
            field: icon!("lock"),
            battery: icon!("bat"),
            suspend: icon!("moon"),
            reboot: icon!("reboot"),
            power_off: icon!("power"),
            music: icon!("music"),
            face: Icon::embedded("face", FACE_SVG),
        })
    }
}

struct Ctx<'a> {
    text: &'a mut Text,
    scale: f64,
    sans: String,
    mono: String,
}

impl<'a> Ctx<'a> {
    fn new(t: &Tokens, text: &'a mut Text, scale: f64) -> Self {
        Self { text, scale, sans: font_stack(&t.fonts.sans, Generic::Sans), mono: font_stack(&t.fonts.mono, Generic::Mono) }
    }
    fn sans(&self, size: f32, color: Rgba) -> TextStyle {
        TextStyle::new(self.sans.clone(), size, color)
    }
    fn mono(&self, size: f32, color: Rgba) -> TextStyle {
        TextStyle::new(self.mono.clone(), size, color)
    }
    fn label(&self, color: Rgba) -> TextStyle {
        self.mono(layout::LABEL_SIZE, color).tracking_em(layout::LABEL_TRACKING_EM)
    }
    fn layout(&mut self, s: &str, style: &TextStyle) -> TextLayout {
        self.text.layout(s, style, self.scale)
    }
}
