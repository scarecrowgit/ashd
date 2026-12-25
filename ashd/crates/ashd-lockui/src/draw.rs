//! What both screens draw with ([`Ctx`], [`Palette`]) and the lock screen itself: a clock and
//! a date, "Press any key to unlock" or the gate (`gate.rs`), the foot row (`foot.rs`). The
//! boards: `Lock`, `LockAsk`, `LockWrong`, `LockWait`, `LockOpen`.
//!
//! Coordinates are board px; the painter's scale maps them to physical px
//! (`output scale × layout::fit_height`).

use std::time::Instant;

use ashd_gfx::{
    Painter, Text, TextLayout, TextStyle,
    text::{Generic, font_stack},
    vello,
};
use ashd_tokens::{Rgba, ThemeName, tokens};

use crate::{
    AWAIT_INPUT_HINT, Face, LockUi, Phase, Spot, foot,
    gate::{Gate, Say, Typed},
    layout as L,
    motion::mix,
    roles::roles,
};

/// Offsets of the five colours of the rainbow (`--spectrum`).
const SPECTRUM_AT: [f32; 5] = [0.0, 0.26, 0.5, 0.75, 1.0];

/// The theme's colours by role.
pub(crate) struct Palette {
    pub bg: Rgba,
    pub strong: Rgba,
    pub muted: Rgba,
    pub subtle: Rgba,
    pub line: Rgba,
    /// Behind selected text.
    pub line_2: Rgba,
    pub line_3: Rgba,
    pub accent: Rgba,
    /// The filled button under the pointer.
    pub accent_hover: Rgba,
    pub on_accent: Rgba,
    /// Secondary text on a filled card (#4A4A4A on Lumen's white).
    pub on_accent_muted: Rgba,
    /// The rainbow; a theme without one has its accent here five times.
    pub spectrum: [Rgba; 5],
}

impl Palette {
    pub fn of(theme: ThemeName) -> Self {
        let t = tokens(theme);
        let c = &t.colors;
        let r = roles(theme);
        Self {
            bg: c.bg,
            strong: r.strong,
            muted: c.fg_muted,
            subtle: r.subtle,
            line: c.line,
            line_2: c.frame,
            line_3: r.line_3,
            accent: c.accent,
            accent_hover: if t.prism.is_some() { c.fg } else { mix(c.accent, c.bg, 0.08) },
            on_accent: c.on_accent,
            on_accent_muted: mix(c.on_accent, c.accent, 0.26),
            spectrum: t.prism.unwrap_or([c.accent; 5]),
        }
    }

    pub fn spectrum_stops(&self) -> [(f32, Rgba); 5] {
        std::array::from_fn(|i| (SPECTRUM_AT[i], self.spectrum[i]))
    }
}

pub(crate) struct Ctx<'a> {
    pub(crate) text: &'a mut Text,
    pub(crate) scale: f64,
    pub(crate) sans: String,
    pub(crate) mono: String,
}

impl<'a> Ctx<'a> {
    pub(crate) fn new(theme: ThemeName, text: &'a mut Text, scale: f64) -> Self {
        let f = &tokens(theme).fonts;
        Self { text, scale, sans: font_stack(&f.sans, Generic::Sans), mono: font_stack(&f.mono, Generic::Mono) }
    }
    pub(crate) fn sans(&self, size: f32, color: Rgba) -> TextStyle {
        TextStyle::new(self.sans.clone(), size, color).line_height(L::TEXT_LINE)
    }
    /// `.s-num`: 12/16.
    pub(crate) fn mono(&self, color: Rgba) -> TextStyle {
        TextStyle::new(self.mono.clone(), 12.0, color).line_height(16.0 / 12.0).tabular()
    }
    pub(crate) fn layout(&mut self, s: &str, style: &TextStyle) -> TextLayout {
        self.text.layout(s, style, self.scale)
    }
    /// `s` cut with an ellipsis to fit `max` px.
    pub(crate) fn fit(&mut self, s: &str, style: &TextStyle, max: f64) -> TextLayout {
        let full = self.layout(s, style);
        if full.width() <= max {
            return full;
        }
        let chars: Vec<char> = s.chars().collect();
        let cut = |n: usize| chars[..n].iter().collect::<String>().trim_end().to_string() + "…";
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if self.layout(&cut(mid), style).width() <= max { lo = mid } else { hi = mid - 1 }
        }
        self.layout(&cut(lo), style)
    }
}

/// The gate as it is now; `None` while the lock is idle.
fn gate(ui: &LockUi, now: Instant) -> Option<Gate> {
    if !ui.gate_open() {
        return None;
    }
    let scanning = ui.face == Face::Scanning;
    let wait = ui.wait_secs(now);
    let n = ui.shown_len();
    let opened = ui.opened_at();
    Some(Gate {
        placeholder: match wait {
            Some(s) => format!("Try again in {s} s"),
            None if scanning => "Or type your password".into(),
            None => "Password".into(),
        },
        typed: Typed::Dots(n),
        selected: ui.selected_all(),
        caret: ui.takes_text(now) && ui.caret_visible(now),
        caps: ui.caps_lock,
        layout: ui.layout.clone(),
        submit: ui.takes_text(now) && n > 0,
        shut: wait.is_some(),
        busy: opened.is_none() && (ui.phase == Phase::Checking || scanning),
        open: opened,
        say: say(ui, now),
    })
}

/// The one line under the field.
fn say(ui: &LockUi, now: Instant) -> Option<Say> {
    if ui.phase == Phase::Unlocked {
        return None;
    }
    if let Some(e) = ui.error_text(now) {
        return Some(Say::plain(e));
    }
    if ui.phase == Phase::Checking {
        return Some(Say::working("Checking…"));
    }
    if let Some(i) = &ui.info {
        return Some(Say::plain(i));
    }
    let text = ui.face.text()?;
    Some(if ui.face == Face::Scanning { Say::working(text) } else { Say::plain(text) })
}

pub(crate) fn draw(ui: &mut LockUi, scene: &mut vello::Scene, text: &mut Text, size: (f64, f64), scale: f64, now: Instant) {
    let c = Palette::of(ui.theme);
    let k = L::fit_height(size);
    let (dw, dh) = (size.0 / k, size.1 / k);
    let mut p = Painter::new(scene, scale * k);
    let mut cx = Ctx::new(ui.theme, text, scale * k);

    let gate = gate(ui, now);
    ui.motion.sync(gate.as_ref().map(|g| (g.line_color(&c), g.working())), now);

    p.fill_rect(0.0, 0.0, dw, dh, c.bg);
    let mut hits: Vec<(Spot, [f64; 4])> = Vec::new();
    p.with_alpha(ui.content_alpha(now), dw, dh, |p| {
        let x0 = dw / 2.0 + L::COL_LEFT;
        let at = ui.wall_clock();
        let style = cx.sans(L::CLOCK_SIZE, c.strong).weight(500.0).line_height(1.0).tracking_em(L::CLOCK_TRACKING_EM);
        let l = cx.layout(&at.format("%H:%M").to_string(), &style);
        p.text(&l, x0 + L::CLOCK_DX, L::from_middle(L::CLOCK_Y, dh));
        let style = cx.sans(L::DATE_SIZE, c.muted).line_height(L::DATE_LINE);
        let l = cx.layout(&at.format("%A, %-d %B").to_string(), &style);
        p.text(&l, x0, L::from_middle(L::DATE_Y, dh) + L::TEXT_DROP);

        match &gate {
            Some(g) => {
                let top = L::from_middle(L::LOCK_GATE_Y, dh);
                hits.extend(g.draw(&ui.motion, ui.shake_offset(now), p, &mut cx, &c, (x0, top), (dw, dh), now));
            }
            None => {
                let l = cx.layout(AWAIT_INPUT_HINT, &cx.sans(L::TEXT, c.subtle));
                p.text(&l, x0, L::from_middle(L::HINT_Y, dh) + L::TEXT_DROP);
            }
        }
        hits.extend(foot::draw(ui, p, &mut cx, &c, (dw, dh), now));
    });
    ui.set_hits(size, k, hits);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lumen_has_the_boards_colours() {
        let c = Palette::of(ThemeName::Lumen);
        let hex = [c.bg, c.strong, c.muted, c.subtle, c.line, c.line_2, c.line_3, c.accent, c.accent_hover, c.on_accent, c.on_accent_muted].map(Rgba::hex);
        assert_eq!(
            hex,
            ["#0A0A0A", "#FFFFFF", "#A1A1A1", "#808080", "#222222", "#2E2E2E", "#5A5A5A", "#FFFFFF", "#EDEDED", "#0A0A0A", "#4A4A4A"]
        );
        assert_eq!(c.spectrum_stops().map(|(at, c)| (at, c.hex())), [
            (0.0, "#9B87F5".into()),
            (0.26, "#5B9DFF".into()),
            (0.5, "#4FD1B5".into()),
            (0.75, "#F2C14E".into()),
            (1.0, "#FF6B5B".into()),
        ]);
    }

    #[test]
    fn ash_has_its_accent_where_lumen_has_the_rainbow_and_stays_readable() {
        let c = Palette::of(ThemeName::Ash);
        assert!(c.spectrum.iter().all(|s| *s == c.accent));
        for (text, on) in [(c.strong, c.bg), (c.muted, c.bg), (c.subtle, c.bg), (c.on_accent, c.accent), (c.on_accent_muted, c.accent)] {
            assert!(text.contrast(on) >= 4.5, "{text} on {on}: {}", text.contrast(on));
        }
    }

    #[test]
    fn one_line_says_the_most_important_thing() {
        let t0 = Instant::now();
        let mut ui = LockUi::new(ThemeName::Lumen, "me".into());
        assert_eq!(say(&ui, t0), None);
        ui.face = Face::Scanning;
        assert_eq!(say(&ui, t0), Some(Say::working("Looking for you…")));
        ui.face = Face::NotRecognized;
        assert_eq!(say(&ui, t0), Some(Say::plain("Not recognized. Type your password.")));
        ui.set_info(Some("Password expires in 3 days".into()));
        assert_eq!(say(&ui, t0), Some(Say::plain("Password expires in 3 days")), "PAM's own text wins");
        ui.phase = Phase::Checking;
        assert_eq!(say(&ui, t0), Some(Say::working("Checking…")));
        ui.message = Some("Account expired".into());
        assert_eq!(say(&ui, t0), Some(Say::plain("Account expired")));
        ui.phase = Phase::Unlocked;
        assert_eq!(say(&ui, t0), None, "LockOpen: the line says it");
    }
}
