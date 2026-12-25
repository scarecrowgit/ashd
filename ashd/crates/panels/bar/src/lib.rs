//! The bar (kit/mock Bar.png, BarStates.png): 52 px at the bottom of the output, two panels of
//! this crate, with the dock (`ashd-panel-dock`) in the middle of the output between them.
//!
//! - [`BarPanel`] (`Slot::BarStart`), the status block: clock and date, the cpu and mem meters,
//!   the settings button (network, volume, battery, Bluetooth devices kept in the bar), the
//!   cup of "stay awake" while that is on, the keyboard layout, now playing (only while there is a player), the bell with the number of
//!   new notifications. It hugs its content; on a narrow screen it gives things up in a fixed
//!   order so that the dock can stay in the middle ([`geom::fit`]).
//! - [`BarEndPanel`] (`Slot::BarEnd`): a running recording, the column map with "2/3" (the zoom
//!   on a canvas), strip | canvas, the scratchpad, the session menu.
//!
//! Every control is as high as the bar, down to the edge of the screen. It has no plate: under the
//! pointer it turns white ([`lights`]), and while its popup is open a white line stands on the
//! bar's top edge over it (`ashd_ui::open_line`).
//!
//! Owner: shell frame.

mod btface;
pub mod colmap;
mod end;
mod fixture;
pub mod geom;
mod nowplaying;
mod status;
mod tip;

use std::{cell::RefCell, collections::HashMap, rc::Rc};

pub use end::BarEndPanel;
use gpui::{
    App, Bounds, Div, ElementId, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, SharedString,
    Stateful, Styled as _, TextRun, Window, canvas, div, font, px,
};
use ashd_shell_core::{ModalAnchor, PanelContext, PanelId};
use ashd_tokens::metrics::text;
use ashd_ui::{Theme, anim::motion, follow, hovered, mix, presence::Timing, theme};
pub use status::{BarPanel, layout_code};
pub use tip::BarTipPanel;

/// Panel ids of the popups the bar opens (no crate dependency between panels).
pub mod ids {
    use ashd_shell_core::PanelId;
    pub const QUICK_SETTINGS: PanelId = PanelId("quick-settings");
    pub const NOTIFICATION_CENTER: PanelId = PanelId("notification-center");
    pub const CALENDAR: PanelId = PanelId("calendar");
    pub const SESSION: PanelId = PanelId("session");
    pub const MEDIA: PanelId = PanelId("media");
}

/// Colours and fades of the bar: 180 ms on the moving curve.
pub(crate) const FADE: Timing = Timing::new(motion::lumen::HOVER, motion::EASE_MOVE);

/// Last painted bounds of the bar's controls (bar-surface px), for popup anchors. Also
/// publishes them as shell-core named anchors (`ashd_shell_core::anchors`), so popups
/// opened from a keybind / the CLI sit where a click would have put them.
#[derive(Clone, Default)]
pub(crate) struct BoundsStore(Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>, Option<gpui::DisplayId>);

/// Named anchors (`ashd_shell_core::anchors::names`) each tracked control publishes.
fn anchor_names(key: &'static str) -> &'static [&'static str] {
    use ashd_shell_core::anchors::names::*;
    match key {
        "clock" => &[CLOCK],
        "netvol" => &[NETWORK, VOLUME],
        "bell" => &[BELL],
        "session" => &[SESSION],
        "media" => &[MEDIA],
        _ => &[],
    }
}

impl BoundsStore {
    pub fn new(ctx: &PanelContext) -> Self {
        Self(Rc::default(), ctx.display.as_ref().map(|d| d.id))
    }

    /// An invisible absolute child that records its parent's bounds under `key`.
    pub fn track(&self, key: &'static str) -> impl IntoElement {
        let store = self.0.clone();
        let display = self.1;
        canvas(
            move |bounds, _, cx| {
                store.borrow_mut().insert(key, bounds);
                if let Some(d) = display {
                    for name in anchor_names(key) {
                        ashd_shell_core::anchors::publish(d, ashd_shell_core::SurfaceKind::Bar, name, bounds, cx);
                    }
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Output-local anchor of control `key` on the panel's display.
    pub fn anchor(&self, key: &'static str, ctx: &PanelContext, cx: &App) -> Option<ModalAnchor> {
        let bounds = *self.0.borrow().get(key)?;
        let info = ctx.shell.display(ctx.display.as_ref()?.id, cx)?;
        Some(info.bar_to_output(bounds, theme(cx)))
    }

    /// Control `key` is not shown (this frame): forget its bounds and named anchors.
    pub fn forget(&self, key: &'static str, cx: &mut App) {
        self.0.borrow_mut().remove(key);
        if let Some(d) = self.1 {
            for name in anchor_names(key) {
                ashd_shell_core::anchors::forget(d, name, cx);
            }
        }
    }
}

/// Whether `panel` is the open modal on this panel's display.
pub(crate) fn is_open(panel: PanelId, ctx: &PanelContext, cx: &App) -> bool {
    let Some(m) = ctx.shell.modal(cx) else { return false };
    m.panel == panel && ctx.display.as_ref().is_none_or(|d| d.id == m.display)
}

/// A control of the bar: as high as the bar, its content in a row.
pub(crate) fn control(id: impl Into<ElementId>) -> Stateful<Div> {
    // From the top, not in the middle of the row: at a scale of 1.5 the button and the bar are not the
    // same number of pixels high, and half a pixel up there swallowed the line on the bar's edge.
    div().id(id.into()).relative().self_start().flex_none().h(px(geom::BUTTON_H)).flex().items_center().cursor_pointer()
}

/// Something built with a colour that is `rest` and turns `strong` under the pointer and while
/// `on` (its popup is open, its mode is chosen).
pub(crate) fn eased<E: IntoElement + 'static>(on: bool, rest: Hsla, t: &Theme, build: impl FnOnce(Hsla) -> E + 'static) -> impl IntoElement {
    let strong = t.strong;
    follow("lights-on", if on { 1. } else { 0. }, FADE, move |on| {
        hovered("lights-hover", move |p| build(mix(rest, strong, on.max(p))))
    })
    .fade()
}

/// [`eased`] glyph and text of a [`control`], over the whole height of the bar.
pub(crate) fn lights<E: IntoElement + 'static>(on: bool, rest: Hsla, t: &Theme, build: impl FnOnce(Hsla) -> E + 'static) -> impl IntoElement {
    eased(on, rest, t, move |c| line_up(div()).child(build(c)))
}

/// A row over the whole height of the bar. 16 px things in 51 stand on half a pixel, which GPUI
/// rounds up the screen and the boards down: hence the pixel at the top.
pub(crate) fn line_up(el: Div) -> Div {
    el.h_full().pt(px(1.)).flex().flex_none().items_center()
}

/// 12/16 mono on one line: every figure of the bar.
pub(crate) fn num(s: impl Into<SharedString>, color: Hsla, t: &Theme) -> Div {
    let (size, line) = text::NUM;
    div()
        .flex_none()
        .font_family(t.font_mono.clone())
        .text_size(px(size))
        .line_height(px(line))
        .whitespace_nowrap()
        .text_color(color)
        .child(s.into())
}

/// Width of `s` on one line as GPUI lays it out: whole px, rounded up. (With the exact widths the
/// block came out up to 6 px wider than reckoned, and pushed the dock out of the middle.)
pub(crate) fn text_width(s: &str, family: &SharedString, size: f32, weight: FontWeight, window: &Window) -> f32 {
    if s.is_empty() {
        return 0.0;
    }
    let mut f = font(family.clone());
    f.weight = weight;
    let run = TextRun { len: s.len(), font: f, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line(s.to_string().into(), px(size), &[run], None);
    f32::from(line.width).ceil()
}

/// [`text_width`] of a figure ([`num`]).
pub(crate) fn num_width(s: &str, t: &Theme, window: &Window) -> f32 {
    text_width(s, &t.font_mono, text::NUM.0, FontWeight::NORMAL, window)
}
