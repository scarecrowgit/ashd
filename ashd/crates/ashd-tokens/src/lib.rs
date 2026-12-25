//! Design tokens for ashd. No GPUI: the CLI, the lock screen and the theme renderers use
//! this crate directly; `ashd-ui` turns [`Tokens`] into its GPUI `Theme` global.
//!
//! Source of truth: `ashd/tokens/tokens.json` (embedded at compile time), whose values
//! come from `docs/design/TOKENS.md`. Layout constants live in [`metrics`], motion in
//! [`motion`], theme-file renderers (kitty, starship, nvim, GTK, niri) in [`render`],
//! the persisted current theme + `theme apply` file writer in [`state`], the user's edited
//! dock pins in [`dock_pins`].
//!
//! ```
//! use ashd_tokens::{ThemeName, tokens};
//! let ash = tokens(ThemeName::Ash);
//! assert_eq!(ash.colors.accent.hex(), "#E0A458");
//! ```

pub mod app_glyphs;
pub mod canvas_views;
mod color;
pub mod dock_pins;
pub mod metrics;
pub mod motion;
mod parse;
pub mod render;
pub mod settings;
pub mod state;

use std::{fmt, str::FromStr, sync::OnceLock};

pub use color::Rgba;
pub use motion::{Bezier, Spring};
use serde::{Deserialize, Serialize};

/// The embedded `tokens/tokens.json`.
pub const TOKENS_JSON: &str = include_str!("../../../tokens/tokens.json");

#[derive(Debug, thiserror::Error)]
pub enum TokenError {
    #[error("tokens.json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("tokens.json: missing `{0}`")]
    Missing(String),
    #[error("tokens.json: {0}")]
    Value(String),
}

// ── theme names ───────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeName {
    #[default]
    Ash,
    Lumen,
}

impl ThemeName {
    pub const ALL: [ThemeName; 2] = [Self::Ash, Self::Lumen];

    /// Lowercase name as used in tokens.json, file names and the CLI (`ash`).
    pub fn label(self) -> &'static str {
        match self {
            Self::Ash => "ash",
            Self::Lumen => "lumen",
        }
    }

    /// Display name (`Ash`).
    pub fn title(self) -> &'static str {
        match self {
            Self::Ash => "Ash",
            Self::Lumen => "Lumen",
        }
    }

    pub fn next(self) -> Self {
        let ix = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(ix + 1) % Self::ALL.len()]
    }

    pub fn from_label(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.label().eq_ignore_ascii_case(s.trim()))
    }
}

impl fmt::Display for ThemeName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

impl FromStr for ThemeName {
    type Err = TokenError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_label(s).ok_or_else(|| {
            TokenError::Value(format!("unknown theme `{s}` (expected ash|lumen)"))
        })
    }
}

// ── per-theme tokens ──────────────────────────────────────────────────────────

/// The 17 semantic colour tokens (`--bg` … `--syn-comment`). Same names in every theme.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Colors {
    pub bg: Rgba,
    pub surface: Rgba,
    pub surface_2: Rgba,
    pub line: Rgba,
    pub frame: Rgba,
    pub fg: Rgba,
    pub fg_muted: Rgba,
    pub accent: Rgba,
    pub on_accent: Rgba,
    pub ok: Rgba,
    pub warn: Rgba,
    pub err: Rgba,
    pub info: Rgba,
    pub syn_keyword: Rgba,
    pub syn_string: Rgba,
    pub syn_number: Rgba,
    pub syn_comment: Rgba,
}

impl Colors {
    /// Token names as in tokens.json / CSS (`surface-2`), in declaration order.
    pub const NAMES: [&'static str; 17] = [
        "bg", "surface", "surface-2", "line", "frame", "fg", "fg-muted", "accent", "on-accent", "ok",
        "warn", "err", "info", "syn-keyword", "syn-string", "syn-number", "syn-comment",
    ];

    /// `(css-name, colour)` pairs in [`Self::NAMES`] order.
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, Rgba)> + '_ {
        Self::NAMES.into_iter().zip(self.as_array())
    }

    pub fn as_array(&self) -> [Rgba; 17] {
        [
            self.bg, self.surface, self.surface_2, self.line, self.frame, self.fg, self.fg_muted,
            self.accent, self.on_accent, self.ok, self.warn, self.err, self.info, self.syn_keyword,
            self.syn_string, self.syn_number, self.syn_comment,
        ]
    }

    pub fn get(&self, css_name: &str) -> Option<Rgba> {
        self.iter().find(|(n, _)| *n == css_name).map(|(_, c)| c)
    }
}

/// Colour roles of the Lumen design (`kit/mock/RULES.md` "Colours") that the 17 semantic
/// tokens do not have. They live in their own object of tokens.json (`themes.<t>.role`), so the
/// 17 stay what the theme-file renderers iterate over. The design's other names map to the 17:
/// surface-0/1/2 = `bg` / `surface` / `surface_2`, line-1 = `line`, ink = `fg`, ink-muted =
/// `fg_muted`, action = `accent`, on-action = `on_accent`. Ash's values are mixes of its own
/// palette, the ones ashd-am and ashd-fm use.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Roles {
    /// ink-strong: headings, the chosen thing, typed text.
    pub strong: Rgba,
    /// ink-subtle: meta text, labels, placeholders.
    pub subtle: Rgba,
    /// line-2: borders of controls and popups, the unlit part of a light line.
    pub line_2: Rgba,
    /// line-3: selected or focused border, link underline, resting dots.
    pub line_3: Rgba,
    /// ink-code: code, the glyph of a running app.
    pub code: Rgba,
    /// Toggle track, off.
    pub control_off: Rgba,
    /// Toggle knob, off.
    pub control_knob: Rgba,
    /// Secondary text on the "needs you now" card (which is `accent` with `on_accent` text).
    pub now_muted: Rgba,
}

impl Roles {
    /// Names as in tokens.json, in declaration order.
    pub const NAMES: [&'static str; 8] =
        ["strong", "subtle", "line-2", "line-3", "code", "control-off", "control-knob", "now-muted"];
}

/// The terminal and editor colours that are not among the 17 semantic tokens
/// (docs/design/TOKENS.md §10, board det-14): the second text step, the blue / magenta /
/// cyan hues, the string and type colours, the selection and search tints and the 16 ANSI
/// colours kitty and Neovim's `:terminal` share. `red`, `green`, `yellow` are
/// [`Colors::err`], [`Colors::ok`], [`Colors::warn`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CodeColors {
    pub fg_2: Rgba,
    pub blue: Rgba,
    pub magenta: Rgba,
    pub cyan: Rgba,
    pub string: Rgba,
    pub ty: Rgba,
    pub selection: Rgba,
    pub search: Rgba,
    pub ansi: [Rgba; 16],
}

impl CodeColors {
    /// Names as in tokens.json (`themes.<t>.code`), without `ansi`.
    pub const NAMES: [&'static str; 8] = ["fg-2", "blue", "magenta", "cyan", "string", "type", "selection", "search"];

    /// `(json-name, colour)` in [`Self::NAMES`] order.
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, Rgba)> + '_ {
        Self::NAMES.into_iter().zip([
            self.fg_2, self.blue, self.magenta, self.cyan, self.string, self.ty, self.selection, self.search,
        ])
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Fonts {
    /// UI text (`Inter` in Ash).
    pub sans: String,
    /// Data: time, sizes, paths, hotkeys, counters, labels (`JetBrains Mono` in Ash).
    pub mono: String,
}

/// Corner radii in px: panel (rail, dock, popups) > window > control.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Radii {
    pub panel: f32,
    pub window: f32,
    pub control: f32,
}

/// Which of the shell's two layouts a theme is drawn in: the frame, every panel, lock and login.
/// A property of the theme: code asks `tokens(name).shape.design` or `theme(cx).design`, never
/// for a theme's name.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Design {
    /// The shell as it was before Lumen (Ash).
    Classic,
    /// The boards of the Lumen mock.
    Lumen,
}

impl Design {
    pub const ALL: [Design; 2] = [Self::Classic, Self::Lumen];

    /// As written in tokens.json.
    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Lumen => "lumen",
        }
    }
}

impl ThemeName {
    /// The design this theme is drawn in (short for `tokens(name).shape.design`).
    pub fn design(self) -> Design {
        tokens(self).shape.design
    }
}

/// `attached`: panels touch the screen edges (Ash, Lumen). `floating`: panels are inset by
/// `gap` and rounded (no built-in theme).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayoutVariant {
    Attached,
    Floating,
}

/// Rail look: numbers (Ash, Lumen), thumbnails, pills (no built-in theme).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RailVariant {
    Num,
    Thumb,
    Pill,
}

/// Window mode of a workspace: niri's scrolling strip or the infinite canvas.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowMode {
    #[default]
    Scroll,
    Canvas,
}

/// Per-theme structure (docs/design/TOKENS.md §6 "Theme structure").
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shape {
    pub design: Design,
    pub layout: LayoutVariant,
    /// Gap between panels / windows and inset of floating panels from the screen edge.
    pub gap: f32,
    pub rail: RailVariant,
    pub rail_width: f32,
    pub dock_height: f32,
    pub default_mode: WindowMode,
    /// Label role (mono 10.5) in caps (Ash, Lumen) or lower case as written with +0.01em
    /// tracking (desk-07: no `text-transform`).
    pub label_caps: bool,
}

/// Everything that differs between themes.
#[derive(Clone, PartialEq, Debug)]
pub struct Tokens {
    pub name: ThemeName,
    pub colors: Colors,
    pub roles: Roles,
    pub code: CodeColors,
    pub fonts: Fonts,
    pub radius: Radii,
    pub shape: Shape,
    /// Spectrum colours (violet, blue, teal, amber, red) of themes that have them (Lumen,
    /// desk-10): workspace dots on the rail, the gradient of the niri focus ring.
    pub prism: Option<[Rgba; 5]>,
}

/// Where the five spectrum colours stand on the gradient
/// (`linear-gradient(100deg, violet, blue 26%, teal 50%, amber 75%, coral)`).
pub const SPECTRUM_STOPS: [f32; 5] = [0.0, 0.26, 0.50, 0.75, 1.0];
/// Its CSS angle, degrees.
pub const SPECTRUM_ANGLE: f32 = 100.0;

impl Tokens {
    /// The spectrum at `t` in 0..=1 (mixed in sRGB like the browser does), or the accent in a
    /// theme without one.
    pub fn spectrum_at(&self, t: f32) -> Rgba {
        let Some(p) = self.prism else { return self.colors.accent };
        let t = t.clamp(0.0, 1.0);
        let i = SPECTRUM_STOPS.windows(2).position(|w| t <= w[1]).unwrap_or(3);
        let f = (t - SPECTRUM_STOPS[i]) / (SPECTRUM_STOPS[i + 1] - SPECTRUM_STOPS[i]);
        let ch = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * f).round() as u8;
        let (a, b) = (p[i], p[i + 1]);
        Rgba { r: ch(a.r, b.r), g: ch(a.g, b.g), b: ch(a.b, b.b), a: ch(a.a, b.a) }
    }
}

// ── shared tokens ─────────────────────────────────────────────────────────────

/// Type roles (TOKENS.md §3), px. Line heights are in [`metrics::type_scale`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FontSizes {
    pub display: f32,
    pub title: f32,
    pub body: f32,
    pub ui: f32,
    pub label: f32,
    pub code: f32,
    pub numeric: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FontWeights {
    pub regular: u16,
    pub medium: u16,
    pub semibold: u16,
}

/// A CSS box-shadow (`x y blur [spread] color`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shadow {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Rgba,
}

/// Only overlays cast shadows ("lines, not shadows").
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shadows {
    /// Menus, launcher, popups: `0 24px 60px rgba(0,0,0,.45)`.
    pub overlay: Shadow,
    /// One large modal: `0 30px 80px rgba(0,0,0,.55)`.
    pub quicklook: Shadow,
    /// Flyouts, toasts, submenus: `0 18px 40px rgba(0,0,0,.35)`.
    pub flyout: Shadow,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Scrims {
    pub modal: Rgba,
    /// Power / session dialogs: 60 % dim.
    pub power: Rgba,
    /// Behind the launcher and every dialog of the shell (`.s-scrim`, 62 %).
    pub screen: Rgba,
    /// Inside a window, behind its dialog (`.a-over`, 66 %).
    pub window: Rgba,
    /// Around a screenshot selection (`.s-cap .hole`, 72 %).
    pub capture: Rgba,
}

/// Durations in milliseconds (TOKENS.md §9). See also [`motion`] for the const
/// versions and the per-animation timings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Durations {
    pub instant: u64,
    pub fast: u64,
    pub flyout: u64,
    pub base: u64,
    pub slow: u64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Easings {
    pub standard: Bezier,
    pub enter: Bezier,
    pub exit: Bezier,
    pub toast: Bezier,
    pub out_cubic: Bezier,
    pub linear: Bezier,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Springs {
    pub view: Spring,
    pub pane_resize: Spring,
    pub workspace_switch: Spring,
    pub canvas_zoom: Spring,
    pub canvas_pan: Spring,
    pub scratchpad: Spring,
    pub shake: Spring,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Shared {
    /// Spacing scale: 2 4 6 8 10 12 16 24 32.
    pub space: Vec<f32>,
    pub font_size: FontSizes,
    pub font_weight: FontWeights,
    pub border_width: f32,
    pub shadow: Shadows,
    pub scrim: Scrims,
    pub duration: Durations,
    pub easing: Easings,
    pub spring: Springs,
}

/// The whole tokens file.
#[derive(Clone, PartialEq, Debug)]
pub struct TokenSet {
    pub default: ThemeName,
    pub shared: Shared,
    /// Indexed by `ThemeName as usize` (same order as [`ThemeName::ALL`]).
    pub themes: [Tokens; ThemeName::ALL.len()],
}

impl TokenSet {
    /// Parse a tokens.json document.
    pub fn from_json(json: &str) -> Result<Self, TokenError> {
        parse::parse(json)
    }

    /// The embedded tokens.json, parsed once. Panics only if the embedded file is broken,
    /// which `cargo test -p ashd-tokens` rules out.
    pub fn builtin() -> &'static TokenSet {
        static SET: OnceLock<TokenSet> = OnceLock::new();
        SET.get_or_init(|| Self::from_json(TOKENS_JSON).expect("embedded tokens/tokens.json is valid"))
    }

    pub fn get(&self, name: ThemeName) -> &Tokens {
        &self.themes[name as usize]
    }
}

/// Built-in tokens of one theme.
pub fn tokens(name: ThemeName) -> &'static Tokens {
    TokenSet::builtin().get(name)
}

/// Built-in shared tokens (type scale, durations, shadows …).
pub fn shared() -> &'static Shared {
    &TokenSet::builtin().shared
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_parses() {
        let set = TokenSet::from_json(TOKENS_JSON).unwrap();
        assert_eq!(set.default, ThemeName::Ash);
        for (ix, name) in ThemeName::ALL.into_iter().enumerate() {
            assert_eq!(set.themes[ix].name, name);
        }
    }

    #[test]
    fn roles_are_readable_and_ordered() {
        let lum = |c: Rgba| 0.2126 * c.r as f32 + 0.7152 * c.g as f32 + 0.0722 * c.b as f32;
        for name in ThemeName::ALL {
            let raw: serde_json::Value = serde_json::from_str(TOKENS_JSON).unwrap();
            assert_eq!(raw["themes"][name.label()]["role"].as_object().unwrap().len(), Roles::NAMES.len(), "{name}");
            let t = tokens(name);
            let (c, r) = (&t.colors, &t.roles);
            // text gets quieter, lines get stronger, step by step
            assert!(lum(r.strong) >= lum(c.fg) && lum(c.fg) > lum(c.fg_muted) && lum(c.fg_muted) > lum(r.subtle), "{name}");
            assert!(lum(c.line) < lum(r.line_2) && lum(r.line_2) < lum(r.line_3) && lum(r.line_3) < lum(r.subtle), "{name}");
        }
        let l = tokens(ThemeName::Lumen);
        assert_eq!((l.roles.strong, l.roles.line_2), (l.colors.accent, l.colors.frame));
        assert_eq!(l.spectrum_at(0.0), l.prism.unwrap()[0]);
        assert_eq!(l.spectrum_at(1.0), l.prism.unwrap()[4]);
        assert_eq!(l.spectrum_at(0.5), l.prism.unwrap()[2]);
        let a = tokens(ThemeName::Ash);
        assert_eq!(a.spectrum_at(0.3), a.colors.accent, "a theme without a spectrum lights up in its accent");
    }

    #[test]
    fn every_theme_has_17_colours() {
        let raw: serde_json::Value = serde_json::from_str(TOKENS_JSON).unwrap();
        for name in ThemeName::ALL {
            let colors = raw["themes"][name.label()]["color"].as_object().unwrap();
            assert_eq!(colors.len(), 17, "{name}");
            for css in Colors::NAMES {
                assert!(colors.contains_key(css), "{name} lacks {css}");
            }
            let t = tokens(name);
            assert_eq!(t.colors.iter().count(), 17);
            for (css, c) in t.colors.iter() {
                assert_eq!(c.hex(), colors[css].as_str().unwrap().to_uppercase(), "{name} {css}");
            }
        }
    }

    #[test]
    fn every_theme_has_the_code_colours() {
        let raw: serde_json::Value = serde_json::from_str(TOKENS_JSON).unwrap();
        for name in ThemeName::ALL {
            let code = raw["themes"][name.label()]["code"].as_object().unwrap();
            assert_eq!(code.len(), CodeColors::NAMES.len() + 1, "{name}");
            for key in CodeColors::NAMES {
                assert!(code.contains_key(key), "{name} lacks code.{key}");
            }
            assert_eq!(code["ansi"].as_array().unwrap().len(), 16, "{name}");
            let k = &tokens(name).code;
            for ((key, col), json) in k.iter().zip(CodeColors::NAMES.map(|n| code[n].as_str().unwrap())) {
                assert_eq!(col.hex(), json.to_uppercase(), "{name} {key}");
            }
            // the first nine ANSI colours are the semantic tokens (docs/design/TOKENS.md section 11)
            let c = &tokens(name).colors;
            assert_eq!(
                k.ansi[..9],
                [c.line, c.err, c.ok, c.warn, k.blue, k.magenta, k.cyan, k.fg_2, c.syn_comment],
                "{name}"
            );
        }
    }

    /// The tokens are the board's palettes: every `c_*` and `a0..a15` of the script `D` in
    /// docs/design/pages/det-14 (skipped when the docs are not next to the crate). Lumen came
    /// later (desk-10) and is not on that board: its palette is tokens.json alone.
    #[test]
    fn colours_match_the_det_14_board() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/design/pages/det-14-terminal-and-lazyvim-themes-interactive.html");
        let Ok(html) = std::fs::read_to_string(&path) else {
            eprintln!("det-14 board not found, skipping");
            return;
        };
        let body = html.split("const D = ").nth(1).expect("script D");
        let board: serde_json::Value = serde_json::Deserializer::from_str(body).into_iter().next().unwrap().unwrap();
        for name in ThemeName::ALL.into_iter().filter(|n| *n != ThemeName::Lumen) {
            let (t, d) = (tokens(name), &board[name.label()]);
            let (c, k) = (&t.colors, &t.code);
            let want = |key: &str| Rgba::parse(d[key].as_str().unwrap_or_else(|| panic!("{name} {key}"))).unwrap();
            for (key, got) in [
                ("c_bg", c.bg), ("c_bg1", c.surface), ("c_bg2", c.surface_2), ("c_line", c.line), ("c_frame", c.frame),
                ("c_fg", c.fg), ("c_fg2", k.fg_2), ("c_mute", c.fg_muted), ("c_comment", c.syn_comment),
                ("c_accent", c.accent), ("c_on_accent", c.on_accent), ("c_red", c.err), ("c_green", c.ok),
                ("c_yellow", c.warn), ("c_blue", k.blue), ("c_magenta", k.magenta), ("c_cyan", k.cyan),
                ("c_string", k.string), ("c_type", k.ty), ("c_sel", k.selection), ("c_search", k.search),
            ] {
                assert_eq!(got, want(key), "{name} {key}");
            }
            for i in 0..16 {
                assert_eq!(k.ansi[i], want(&format!("a{i}")), "{name} a{i}");
            }
        }
    }

    #[test]
    fn ash_reference_values() {
        let ash = tokens(ThemeName::Ash);
        assert_eq!(ash.colors.accent, Rgba::rgb(0xE0A458));
        assert_eq!(ash.colors.accent.hex(), "#E0A458");
        assert_eq!(ash.colors.surface.hex(), "#161615");
        assert_eq!(ash.fonts.sans, "Inter");
        assert_eq!(ash.fonts.mono, "JetBrains Mono");
        assert_eq!(ash.radius, Radii { panel: 0.0, window: 0.0, control: 0.0 });
        assert_eq!(ash.shape.layout, LayoutVariant::Attached);
        assert_eq!(ash.shape.rail_width, metrics::RAIL_W);
        assert_eq!(ash.shape.dock_height, metrics::BAR_H);
        let lumen = tokens(ThemeName::Lumen);
        assert_eq!((lumen.colors.accent.hex(), lumen.colors.bg.hex()), ("#FFFFFF".into(), "#0A0A0A".into()));
        assert_eq!(lumen.shape.layout, LayoutVariant::Attached);
        // desk-10: the rail dots and the focus-ring top line, violet → red.
        let prism = lumen.prism.expect("Lumen has a prism").map(|c| c.hex());
        assert_eq!(prism, ["#9B87F5", "#5B9DFF", "#4FD1B5", "#F2C14E", "#FF6B5B"].map(String::from));
        for name in ThemeName::ALL.into_iter().filter(|n| *n != ThemeName::Lumen) {
            assert!(tokens(name).prism.is_none(), "{name}");
        }
    }

    #[test]
    fn a_theme_says_its_design() {
        assert_eq!(ThemeName::Ash.design(), Design::Classic);
        assert_eq!(ThemeName::Lumen.design(), Design::Lumen);
        let mut json: serde_json::Value = serde_json::from_str(TOKENS_JSON).unwrap();
        for d in Design::ALL {
            json["themes"]["ash"]["shape"]["design"] = d.label().into();
            assert_eq!(TokenSet::from_json(&json.to_string()).unwrap().get(ThemeName::Ash).shape.design, d);
        }
        json["themes"]["ash"]["shape"].as_object_mut().unwrap().remove("design");
        assert!(TokenSet::from_json(&json.to_string()).is_err(), "a theme that does not say it is refused");
    }

    #[test]
    fn contrast_matches_design() {
        // TOKENS.md: Ash fg on surface 12.6:1, fg-muted 5.9:1.
        let c = &tokens(ThemeName::Ash).colors;
        assert!((c.fg.contrast(c.surface) - 12.6).abs() < 0.2);
        assert!((c.fg_muted.contrast(c.surface) - 5.9).abs() < 0.2);
    }

    #[test]
    fn motion_consts_match_json() {
        let s = shared();
        assert_eq!(s.duration.instant, motion::DUR_INSTANT);
        assert_eq!(s.duration.fast, motion::DUR_FAST);
        assert_eq!(s.duration.flyout, motion::DUR_FLYOUT);
        assert_eq!(s.duration.base, motion::DUR_BASE);
        assert_eq!(s.duration.slow, motion::DUR_SLOW);
        assert_eq!(s.easing.standard, motion::EASE_STANDARD);
        assert_eq!(s.easing.enter, motion::EASE_OUT_EXPO);
        assert_eq!(s.easing.exit, motion::EASE_OUT_QUAD);
        assert_eq!(s.easing.out_cubic, motion::EASE_OUT_CUBIC);
        assert_eq!(s.spring.view, motion::SPRING_VIEW);
        assert_eq!(s.spring.workspace_switch, motion::SPRING_WORKSPACE);
        assert_eq!(s.spring.shake, motion::SPRING_SHAKE);
        assert_eq!(s.shadow.overlay.blur, 60.0);
        assert_eq!(s.scrim.power.alpha(), 0.6);
    }

    /// Cross-check every value against docs/design/TOKENS.md (skipped when the docs are not
    /// next to the crate, e.g. in a crane source-filtered build).
    #[test]
    fn matches_tokens_md() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/design/TOKENS.md");
        let Ok(md) = std::fs::read_to_string(&path) else {
            eprintln!("TOKENS.md not found, skipping");
            return;
        };
        // table rows of one `## N.` section as trimmed cells
        let rows = |section: &str| -> Vec<Vec<String>> {
            let body = md.split(&format!("\n## {section}")).nth(1).unwrap_or_else(|| panic!("section {section}"));
            let body = body.split("\n## ").next().unwrap();
            body.lines()
                .filter(|l| l.starts_with('|') && !l.starts_with("|---"))
                .skip(1)
                .map(|l| l.trim_matches('|').split('|').map(|c| c.trim().trim_matches('`').to_string()).collect())
                .collect()
        };
        // The board's tables still have the columns and rows of themes that were removed: a
        // theme's column is found by its title in the header, rows of other themes are skipped.
        let column = |section: &str, name: ThemeName| -> usize {
            let body = md.split(&format!("\n## {section}")).nth(1).unwrap();
            let header = body.lines().find(|l| l.starts_with('|')).unwrap();
            header.trim_matches('|').split('|').position(|c| c.trim() == name.title()).unwrap_or_else(|| panic!("{name} in {section}"))
        };
        let theme_rows = |section: &str| -> Vec<(ThemeName, Vec<String>)> {
            let found: Vec<_> = rows(section).into_iter().filter_map(|r| Some((ThemeName::from_label(&r[0])?, r))).collect();
            assert_eq!(found.iter().map(|(n, _)| *n).collect::<Vec<_>>(), ThemeName::ALL, "section {section}");
            found
        };
        // 1. colours: `--bg` | role | a value per theme (each maybe followed by "(12.6:1)")
        let mut n = 0;
        for row in rows("1.") {
            let css = row[0].trim_start_matches("--");
            for name in ThemeName::ALL {
                let hex = row[column("1.", name)].split_whitespace().next().unwrap();
                assert_eq!(tokens(name).colors.get(css).unwrap().hex(), hex.to_uppercase(), "{name} {css}");
            }
            n += 1;
        }
        assert_eq!(n, 17);
        // 2. fonts
        for (name, row) in theme_rows("2.") {
            assert_eq!((tokens(name).fonts.sans.as_str(), tokens(name).fonts.mono.as_str()), (row[1].as_str(), row[2].as_str()));
        }
        // 4. spacing
        let space: Vec<f32> = rows("4.").iter().map(|r| r[1].trim_end_matches("px").parse().unwrap()).collect();
        assert_eq!(shared().space, space);
        // 5. radii
        for (name, row) in theme_rows("5.") {
            let v: Vec<f32> = row[1..4].iter().map(|c| c.parse().unwrap()).collect();
            let r = tokens(name).radius;
            assert_eq!(vec![r.panel, r.window, r.control], v, "{name} radii");
        }
        // 6. structure: layout | rail (variant . width) | dock (variant . height) | scratchpad | radius | gap | default mode
        for (name, row) in theme_rows("6.") {
            let sh = tokens(name).shape;
            let layout = if sh.layout == LayoutVariant::Attached { "attached" } else { "floating" };
            assert_eq!(row[1], layout, "{name}");
            let rail = format!("{} . {}px", serde_json::to_string(&sh.rail).unwrap().trim_matches('"'), sh.rail_width);
            assert_eq!(row[2].replace('\u{b7}', "."), rail, "{name} rail");
            // (one bar and a stacked scratchpad are all that is built)
            let dock = format!("bar . {}px", sh.dock_height);
            assert_eq!(row[3].replace('\u{b7}', "."), dock, "{name} dock");
            assert_eq!(row[4], "stack", "{name}");
            assert_eq!(row[5], format!("{}px", tokens(name).radius.panel), "{name} panel radius");
            assert_eq!(row[6], format!("{}px", sh.gap), "{name} gap");
            let mode = if sh.default_mode == WindowMode::Canvas { "canvas" } else { "niri" };
            assert_eq!(row[7], mode, "{name} mode");
        }
        // 11. terminal and editor colours: `fg-2` | role | a value per theme; `ansi N` rows
        for row in rows("11.") {
            for name in ThemeName::ALL {
                let hex = row[column("11.", name)].to_uppercase();
                let k = &tokens(name).code;
                let got = match row[0].as_str() {
                    "ansi" => unreachable!(),
                    key if key.starts_with("ansi ") => k.ansi[key[5..].parse::<usize>().unwrap()],
                    key => k.iter().find(|(n, _)| *n == key).unwrap_or_else(|| panic!("code.{key}")).1,
                };
                assert_eq!(got.hex(), hex, "{name} {}", row[0]);
            }
        }
        // 9. springs
        let sp = shared().spring;
        for (name, spring) in [
            ("view", sp.view), ("workspace", sp.workspace_switch), ("canvas zoom", sp.canvas_zoom),
            ("canvas pan", sp.canvas_pan), ("scratchpad", sp.scratchpad), ("wrong password", sp.shake),
        ] {
            let row = md.lines().find(|l| l.to_lowercase().starts_with(&format!("| {name}"))).unwrap_or_else(|| panic!("{name}"));
            let cells: Vec<&str> = row.trim_matches('|').split('|').map(str::trim).collect();
            assert_eq!(cells[1].parse::<f32>().unwrap(), spring.damping, "{name}");
            assert_eq!(cells[2].parse::<f32>().unwrap(), spring.stiffness, "{name}");
        }
    }

    #[test]
    fn theme_name_roundtrip() {
        for n in ThemeName::ALL {
            assert_eq!(n.label().parse::<ThemeName>().unwrap(), n);
            assert_eq!(serde_json::to_string(&n).unwrap(), format!("\"{}\"", n.label()));
        }
        assert_eq!(ThemeName::Lumen.next(), ThemeName::Ash);
        assert_eq!(ThemeName::Ash.next(), ThemeName::Lumen);
        assert!("nope".parse::<ThemeName>().is_err());
    }
}
