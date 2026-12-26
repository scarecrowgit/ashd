//! Surface registry: the layer-shell windows of every display and the root view that
//! lays out the panels in them.
//!
//! Per display: `rail`, then `bar` (niri arranges exclusive zones in creation order and draws
//! later surfaces of a layer above earlier ones: the rail is as high as the output, the bar lies
//! over its lower end, so the rail reaches the bottom when it is revealed alone over a fullscreen
//! window; the bar's negative left margin takes it back over the rail's zone; floating themes:
//! the bar first), `scratchpad` (while `Shell::scratch_visible`; in floating themes plus the
//! invisible `scratchpad-zone`), and on demand `overlay-passive` / `overlay-modal` (see
//! `overlay.rs`).
//!
//! Exclusive zones as niri (smithay) applies them: the reserved strip is
//! `exclusive_zone + margin` on the anchored edge, and surfaces created later are laid
//! out inside what is left. Floating geometry (desk-06, gap 10, 1920×1080):
//! - bar: zone `bar_h + gap`, margin gap on left/right/bottom → reserves `bar_h + 2·gap`
//!   (72): the main area ends `gap` above the bar (1008), the bar sits at 1018..1070.
//! - rail: margin gap top/left, **0 bottom** (the bar's zone already ends `gap` above the
//!   bar) → 10..1008 = 998; zone `rail_w + gap` + margin gap → main area from x = 112.
//! - scratchpad (floating): full height like the mockups (1570, 10, 340 × 1060): zone -1
//!   (ignores the bar's zone) with margin gap on top/right/bottom; the space it takes
//!   from windows is reserved by `scratchpad-zone`, a 1 px transparent surface with zone
//!   `SCRATCH_W + 2·gap` and an empty input region (main area right edge 1560). The bar
//!   draws its row only up to the main area's right edge while the scratchpad is shown.
//! - attached (Ash, Lumen): no margins; the scratchpad (zone 340) stops above the bar (1034).

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use gpui::{
    AnyView, App, AppContext as _, Bounds, Context, DisplayId, Entity, IntoElement, ParentElement as _,
    Pixels, Render, Size, Styled as _, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, canvas, div, layer_shell::*, point, prelude::*, px, size,
};
use ashd_tokens::{LayoutVariant, metrics};
use ashd_ui::{
    Design, Edge, Theme,
    anim::{SPRING_SCRATCHPAD, SpringValue},
    faced,
    lined,
    presence::{Presence, Timing},
    theme,
};
use ashd_tokens::motion::{EASE_OUT_EXPO, EASE_OUT_QUAD, EASE_STANDARD, timing};

use crate::{
    PanelId, Placement, Shell, Slot, frame,
    overlay::{self, HitState},
    panel::{PanelContext, PanelInstance},
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SurfaceKind {
    Rail,
    Bar,
    Scratchpad,
    OverlayPassive,
    OverlayModal,
    /// Floating themes only: invisible 1 px surface whose exclusive zone keeps windows
    /// out from under the full-height scratchpad (which itself uses zone -1).
    ScratchpadZone,
    /// Full output under the windows (layer Bottom), for `Placement::Desk` panels.
    Desk,
}

impl SurfaceKind {
    pub const FRAME: [SurfaceKind; 3] = [Self::Bar, Self::Rail, Self::Scratchpad];

    /// Name used in `ashd status` and logs.
    pub fn name(self) -> &'static str {
        match self {
            Self::Rail => "rail",
            Self::Bar => "bar",
            Self::Scratchpad => "scratchpad",
            Self::OverlayPassive => "overlay-passive",
            Self::OverlayModal => "overlay-modal",
            Self::ScratchpadZone => "scratchpad-zone",
            Self::Desk => "desk",
        }
    }

    /// layer-shell namespace (niri `layer-rule`s match on it).
    pub fn namespace(self) -> &'static str {
        match self {
            Self::Rail => "ashd-rail",
            Self::Bar => "ashd-bar",
            Self::Scratchpad => "ashd-scratchpad",
            Self::OverlayPassive => "ashd-overlay-passive",
            Self::OverlayModal => "ashd-overlay-modal",
            Self::ScratchpadZone => "ashd-scratchpad-zone",
            Self::Desk => "ashd-desk",
        }
    }

    /// Every kind, in the order surfaces are closed (overlays first, bar last).
    pub(crate) const CLOSE_ORDER: [SurfaceKind; 7] = [
        Self::OverlayModal,
        Self::OverlayPassive,
        Self::Desk,
        Self::ScratchpadZone,
        Self::Scratchpad,
        Self::Rail,
        Self::Bar,
    ];
}

/// Frame surfaces in creation order (= niri's exclusive-zone order) for `theme`.
pub(crate) fn frame_kinds(scratch: bool, theme: &Theme) -> Vec<SurfaceKind> {
    let mut kinds = if theme.layout == LayoutVariant::Floating {
        vec![SurfaceKind::Bar, SurfaceKind::Rail]
    } else {
        vec![SurfaceKind::Rail, SurfaceKind::Bar]
    };
    if scratch {
        kinds.extend(scratch_kinds(theme));
    }
    kinds
}

/// The scratchpad surface(s): the panel and, for floating themes, its zone keeper.
pub(crate) fn scratch_kinds(theme: &Theme) -> Vec<SurfaceKind> {
    if theme.layout == LayoutVariant::Floating {
        vec![SurfaceKind::Scratchpad, SurfaceKind::ScratchpadZone]
    } else {
        vec![SurfaceKind::Scratchpad]
    }
}

/// A GPUI display as the shell sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayInfo {
    pub id: DisplayId,
    /// niri output (connector) name, once niri told us (`DP-1`). Matched through GPUI's
    /// display uuid, which is `Uuid::new_v5(NAMESPACE_DNS, wl_output.name)`.
    pub output: Option<String>,
    /// Logical bounds of the output.
    pub bounds: Bounds<Pixels>,
}

impl DisplayInfo {
    pub fn output_label(&self) -> String {
        self.output.clone().unwrap_or_else(|| format!("display-{}", u64::from(self.id)))
    }

    pub fn size(&self) -> Size<Pixels> {
        self.bounds.size
    }

    /// A rect in bar-surface coordinates → output-local coordinates (for modal anchors).
    pub fn bar_to_output(&self, rect: Bounds<Pixels>, theme: &Theme) -> Bounds<Pixels> {
        let bar_top = self.bounds.size.height - theme.bar_h - self.floating_inset(theme);
        Bounds { origin: point(rect.origin.x + self.floating_inset(theme), rect.origin.y + bar_top), size: rect.size }
    }

    /// A rect in rail-surface coordinates → output-local coordinates.
    pub fn rail_to_output(&self, rect: Bounds<Pixels>, theme: &Theme) -> Bounds<Pixels> {
        let inset = self.floating_inset(theme);
        Bounds { origin: point(rect.origin.x + inset, rect.origin.y + inset), size: rect.size }
    }

    fn floating_inset(&self, theme: &Theme) -> Pixels {
        if theme.layout == LayoutVariant::Floating { theme.gap } else { px(0.) }
    }
}

/// `uuid::Uuid::new_v5(NAMESPACE_DNS, name)` — how GPUI derives a Wayland display uuid.
pub fn output_uuid(name: &str) -> uuid::Uuid {
    uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_DNS, name.as_bytes())
}

/// niri's logical rect of an output (position and size in logical px, scale and transform
/// applied).
fn logical_bounds(l: &ashd_niri::niri_ipc::LogicalOutput) -> Bounds<Pixels> {
    Bounds { origin: point(px(l.x as f32), px(l.y as f32)), size: size(px(l.width as f32), px(l.height as f32)) }
}

/// Logical bounds of a display: niri's logical rect of its output when niri knows it, else
/// what GPUI reports. GPUI's Wayland display bounds are the `wl_output` mode divided by the
/// *integer* `wl_output.scale` (gpui_linux `WaylandClientState::displays`), so at a fractional
/// scale they are wrong: a 2496x1664 panel at 1.5 (wl_output scale 2) reads 1248x832 instead
/// of 1664x1109, and everything laid out against the display size (strip header hint, minimap,
/// popup anchors over the bar) lands short of the right and bottom edges. At scale 1 both agree.
fn display_bounds(
    output: Option<&str>,
    niri: &[(String, Option<Bounds<Pixels>>)],
    gpui: Bounds<Pixels>,
) -> Bounds<Pixels> {
    output
        .and_then(|o| niri.iter().find(|(n, _)| n == o))
        .and_then(|(_, b)| *b)
        .filter(|b| b.size.width > px(0.) && b.size.height > px(0.))
        .unwrap_or(gpui)
}

/// The parts of a theme's `Shape` baked into frame surfaces at creation (size, exclusive
/// zone, margins). A theme switch that changes any of them recreates the frame surfaces;
/// everything else (colours, fonts, radii) is a re-render.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeKey {
    pub layout: LayoutVariant,
    pub gap: Pixels,
    pub rail_w: Pixels,
    pub bar_h: Pixels,
}

impl ShapeKey {
    pub fn of(theme: &Theme) -> Self {
        Self { layout: theme.layout, gap: theme.gap, rail_w: theme.rail_w, bar_h: theme.bar_h }
    }
}

/// Extra width of the attached scratchpad surface, left of the panel: the reach of the glow
/// around its lit frame (`metrics::light::GLOW_REACH`), rounded up to a multiple of 8 so that it
/// is whole device pixels at scale 1.25 and 1.5 too.
pub const SCRATCH_GLOW: f32 = 56.0;

/// The layer-shell options for a frame/overlay surface on `display` with `theme`.
/// Public so tests and the verification agent can assert geometry.
pub fn layer_options(kind: SurfaceKind, display: &DisplayInfo, theme: &Theme) -> WindowOptions {
    let floating = theme.layout == LayoutVariant::Floating;
    let gap = if floating { theme.gap } else { px(0.) };
    let full = Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT;
    let zero = px(0.);
    let scratch_w = px(metrics::SCRATCH_W);
    // Margins are (top, right, bottom, left). See the module docs for the zone arithmetic.
    let (layer, anchor, sz, zone, margin, keyboard) = match kind {
        SurfaceKind::Bar => (
            Layer::Top,
            Anchor::LEFT | Anchor::RIGHT | Anchor::BOTTOM,
            size(zero, theme.bar_h),
            Some(theme.bar_h + gap),
            // Attached: back over the rail's zone, to the edge of the output.
            (zero, gap, gap, if floating { gap } else { -theme.rail_w }),
            KeyboardInteractivity::None,
        ),
        SurfaceKind::Rail => (
            Layer::Top,
            Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT,
            size(theme.rail_w, zero),
            Some(theme.rail_w + gap),
            (gap, zero, zero, gap),
            KeyboardInteractivity::None,
        ),
        // The scratchpad is on the overlay layer: niri draws a fullscreen window above the top
        // layer, and the panel opened over one (Super+S) must still be seen and clicked.
        SurfaceKind::Scratchpad if floating => (
            Layer::Overlay,
            Anchor::TOP | Anchor::BOTTOM | Anchor::RIGHT,
            size(scratch_w, zero),
            Some(px(-1.)),
            (gap, gap, gap, zero),
            KeyboardInteractivity::OnDemand,
        ),
        SurfaceKind::Scratchpad => (
            Layer::Overlay,
            Anchor::TOP | Anchor::BOTTOM | Anchor::RIGHT,
            // Wider than the panel by the reach of its glow; the windows only make room for
            // the panel, and the extra strip takes no input.
            size(scratch_w + px(SCRATCH_GLOW), zero),
            Some(scratch_w),
            (zero, zero, zero, zero),
            KeyboardInteractivity::OnDemand,
        ),
        SurfaceKind::ScratchpadZone => (
            Layer::Top,
            Anchor::TOP | Anchor::BOTTOM | Anchor::RIGHT,
            size(px(1.), zero),
            Some(scratch_w + gap * 2.),
            (zero, zero, zero, zero),
            KeyboardInteractivity::None,
        ),
        SurfaceKind::OverlayPassive => {
            (Layer::Overlay, full, size(zero, zero), Some(px(-1.)), (zero, zero, zero, zero), KeyboardInteractivity::None)
        }
        SurfaceKind::Desk => {
            (Layer::Bottom, full, size(zero, zero), Some(px(-1.)), (zero, zero, zero, zero), KeyboardInteractivity::None)
        }
        SurfaceKind::OverlayModal => (
            Layer::Overlay,
            full,
            size(zero, zero),
            Some(px(-1.)),
            (zero, zero, zero, zero),
            KeyboardInteractivity::Exclusive,
        ),
    };
    WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(Bounds { origin: point(zero, zero), size: sz })),
        app_id: Some("ashd-shell".into()),
        window_background: WindowBackgroundAppearance::Transparent,
        display_id: Some(display.id),
        focus: matches!(kind, SurfaceKind::OverlayModal),
        // Layer surfaces never count as "active" windows; without this GPUI throttles
        // them to 30 fps. The shell animates at the display rate (180 Hz).
        inactive_frame_interval: None,
        low_power_frame_interval: None,
        thermal_frame_interval: None,
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: kind.namespace().into(),
            layer,
            anchor,
            exclusive_zone: zone,
            exclusive_edge: None,
            margin: Some(margin),
            keyboard_interactivity: keyboard,
        }),
        ..Default::default()
    }
}

/// Surfaces + panel instances of one display.
pub(crate) struct DisplaySurfaces {
    pub info: DisplayInfo,
    /// Frame and passive panel instances for this display.
    pub panels: Vec<PanelInstance>,
    pub windows: HashMap<SurfaceKind, WindowHandle<SurfaceRoot>>,
    /// The passive overlay was there before the modal's surface, so it lies under it.
    pub passive_below: bool,
}

impl DisplaySurfaces {
    /// Sizes of the visible surfaces (`ashd status`; the zone keeper is not listed).
    pub fn surface_sizes(&self, cx: &App) -> Vec<(SurfaceKind, Size<Pixels>)> {
        let mut out: Vec<_> = self
            .windows
            .iter()
            .filter(|(k, _)| **k != SurfaceKind::ScratchpadZone)
            .filter_map(|(k, h)| h.read(cx).ok().map(|root| (*k, root.size)))
            // The panel, not the strip its glow needs.
            .map(|(k, s)| if k == SurfaceKind::Scratchpad { (k, size(s.width.min(px(metrics::SCRATCH_W)), s.height)) } else { (k, s) })
            .collect();
        out.sort_by_key(|(k, _)| k.name());
        out
    }

    /// The panel views of a frame surface, per slot.
    fn slots(&self, kind: SurfaceKind) -> Vec<(Slot, Vec<AnyView>)> {
        let slots: &[Slot] = match kind {
            SurfaceKind::Rail => &[Slot::Rail],
            SurfaceKind::Scratchpad => &[Slot::Scratchpad],
            SurfaceKind::Bar => &[Slot::BarStart, Slot::BarCenter, Slot::BarEnd],
            _ => &[],
        };
        slots.iter().map(|s| (*s, self.slot_views(*s))).collect()
    }

    fn slot_views(&self, slot: Slot) -> Vec<AnyView> {
        self.panels.iter().filter(|p| p.placement == Placement::Frame(slot)).map(|p| p.view.clone()).collect()
    }

    /// Views of the passive (`Placement::Passive`) or desk (`Placement::Desk`) panels.
    pub fn passive_views(&self, on: Placement) -> Vec<AnyView> {
        self.panels.iter().filter(|p| p.placement == on).map(|p| p.view.clone()).collect()
    }
}

/// Root view of every shell surface.
pub struct SurfaceRoot {
    pub kind: SurfaceKind,
    pub display: DisplayId,
    pub(crate) shell: WeakEntity<Shell>,
    /// Panel views shown in this surface: per slot for frame surfaces.
    pub(crate) slots: Vec<(Slot, Vec<AnyView>)>,
    pub(crate) hit: Rc<RefCell<HitState>>,
    /// Passive overlay only: the pointer has been on this surface.
    pub(crate) visited: Rc<std::cell::Cell<bool>>,
    /// Viewport size at the last render (reported by `ashd status`).
    pub size: Size<Pixels>,
    /// Modal overlay only: the root focus target (key-ups must reach the root).
    pub(crate) focus: Option<gpui::FocusHandle>,
    /// Modal overlay only: watches that the focus stays on something drawn (`keyboard.rs`).
    pub(crate) keyboard: crate::keyboard::Watch,
    /// Modal overlay only: closed, kept until the keys pressed in it are released
    /// (`overlay.rs`, "key repeat across modal surfaces").
    pub(crate) lingering: bool,
    /// Modal overlay only: how far the panel has appeared (`overlay.rs`, "motion").
    pub(crate) presence: Presence,
    /// Modal overlay only: dismissed and leaving; drawn, but with no input.
    pub(crate) closing: bool,
    /// Modal overlay only: the panel this surface shows (it keeps showing it while it
    /// leaves, after `Shell::modal` has moved on).
    pub(crate) modal_panel: Option<PanelId>,
    /// Modal overlay only: the design its panel is drawn in (`None`: not shown yet). The theme's,
    /// but for a panel that keeps the one it was opened in.
    pub(crate) design: Option<Design>,
    /// Scratchpad only: 0 = beyond the screen edge, 1 = in place (spring 1.0 / 700).
    pub(crate) slide: SpringValue,
    /// Scratchpad only: leaving; the surface goes when the slide is done.
    pub(crate) leaving: bool,
    /// Frame surfaces: how far the content is shown. Surfaces recreated by a theme switch
    /// that changes the frame shape (their windows cannot be resized in place) fade in over
    /// the theme crossfade instead of popping. (Never tied to fullscreen: the compositor
    /// covers the bar and the rail over a fullscreen window and slides them in on an edge
    /// dwell, so they always render their real content.)
    pub(crate) appear: Presence,
}

fn appear_timings() -> (Timing, Timing) {
    (Timing::new(timing::PAGE, EASE_OUT_EXPO), Timing::new(timing::ITEM_OUT, EASE_OUT_QUAD))
}

impl SurfaceRoot {
    /// The panels of `slot`. Their contents dip while the theme changes to one of another design
    /// ([`Theme::content`]); the fill of the surface does not.
    fn slot(&self, slot: Slot, t: &Theme) -> Vec<ashd_ui::design::Faced> {
        let views = self.slots.iter().find(|(s, _)| *s == slot).map(|(_, v)| v.as_slice()).unwrap_or_default();
        views.iter().map(|v| faced(None, t.content, v.clone())).collect()
    }

    /// The strip beside the scratchpad panel that only holds its glow (`glow` wide) lets the
    /// pointer through; a leaving panel lets all of it through (`begin_leave` said so).
    fn scratch_input(&self, glow: Pixels, window: &Window) {
        if self.leaving || self.size.height <= px(0.) {
            return;
        }
        let region = (glow > px(0.))
            .then(|| vec![Bounds::new(point(glow, px(0.)), size(self.size.width - glow, self.size.height))]);
        self.hit.borrow_mut().apply(region, window);
    }

    /// The bottom row (see [`crate::frame`]).
    fn render_bar(&self, t: &Theme) -> gpui::AnyElement {
        if t.design == Design::Classic {
            return self.render_classic_bar(t);
        }
        let floating = t.layout == LayoutVariant::Floating;
        let base = div().size_full().text_color(t.fg).font_family(t.font_sans.clone());
        // One bar: status block at the left edge, dock in the middle of the output, end group at
        // the right edge. The hairline is a child, not the border: a border is painted over
        // the children, and a button's "my popup is open" line stands on it (`light::open_line`).
        let slot = |at: Slot| {
            let views = self.slot(at, t);
            div().h_full().flex().flex_row().children(views.into_iter().map(|v| div().flex_none().h_full().child(v)))
        };
        base.bg(t.ground)
            .relative()
            .when(floating, |d| d.border_1().border_color(t.frame).rounded(t.radius_panel))
            .child(div().absolute().top_0().left_0().right_0().h(px(1.)).bg(t.edge))
            .child(
                frame::bar_row(self.display, slot(Slot::BarStart), slot(Slot::BarCenter), slot(Slot::BarEnd))
                    .absolute()
                    .top(px(1.))
                    .left_0()
                    .right_0()
                    .bottom_0(),
            )
            .into_any_element()
    }

    /// The bottom row before Lumen: a bar with a border on top; the status block hugs its content
    /// (at most `STATUS_W`) inside a wrapper of a fixed width, so that the dock, which places
    /// itself by `DOCK_CENTER_X`, stands where the board puts it; the end group.
    fn render_classic_bar(&self, t: &Theme) -> gpui::AnyElement {
        let status_w = px(metrics::classic::STATUS_W);
        let row = || div().h_full().flex().flex_row();
        row()
            .w_full()
            .text_color(t.fg)
            .font_family(t.font_sans.clone())
            .bg(t.ground)
            .border_color(t.edge)
            .border_t_1()
            .child(row().flex_none().w(status_w).child(
                row().max_w(status_w).border_r_1().border_color(t.line).children(self.slot(Slot::BarStart, t)),
            ))
            .child(row().flex_1().min_w_0().relative().children(self.slot(Slot::BarCenter, t)))
            .child(row().flex_none().children(self.slot(Slot::BarEnd, t)))
            .into_any_element()
    }
}

impl Render for SurfaceRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.size = window.viewport_size();
        crate::framelog::frame(self.kind);
        let t = theme(cx).clone();
        let floating = t.layout == LayoutVariant::Floating;
        let classic = t.design == Design::Classic;
        let frame = |d: gpui::Div| {
            d.size_full()
                .bg(t.ground)
                .text_color(t.fg)
                .font_family(t.font_sans.clone())
                .border_color(t.edge)
                .when(floating, |d| d.border_1().rounded(t.radius_panel))
        };
        let now = std::time::Instant::now();
        if self.appear.is_animating(now) {
            window.request_animation_frame();
        }
        let fade = self.appear.value(now);
        let el = match self.kind {
            // The bar is opaque and lies over the lower end: the old rail ended above it.
            SurfaceKind::Rail if classic => frame(div())
                .border_r_1()
                .pb(t.bar_h)
                .flex()
                .flex_col()
                .children(self.slot(Slot::Rail, &t))
                .into_any_element(),
            SurfaceKind::Rail => {
                // The hairline is a child: the current workspace's tick stands on it.
                let rail = if floating { frame(div()) } else { lined(frame(div()), Edge::Right, cx) };
                rail.flex().flex_col().children(self.slot(Slot::Rail, &t)).into_any_element()
            }
            SurfaceKind::Scratchpad => {
                // Slides in from (and back out to) the right screen edge: the surface is
                // exactly the panel's size, so what is beyond its edge is clipped.
                let (at, moving) = self.slide.drawn_now();
                if moving {
                    window.request_animation_frame();
                }
                let width = window.viewport_size().width;
                let panel_w = width.min(px(metrics::SCRATCH_W));
                self.scratch_input(width - panel_w, window);
                // The light is on while the panel has the keyboard: then no window has it, and
                // niri's own ring is off (one rainbow at a time).
                let lit = window.is_window_active() && !self.leaving;
                crate::edges::keyboard(self.display, SurfaceKind::Scratchpad, lit, cx);
                div()
                    .size_full()
                    .relative()
                    .child(
                        frame(div())
                            .w(panel_w)
                            .absolute()
                            .top_0()
                            .left(width - panel_w + px(f32::from(width) * (1.0 - at)))
                            // Classic: a plain border, and no light.
                            .when(classic, |d| d.border_l_1())
                            // The lit frame lies over this line, so it is a child too.
                            .when(!floating && !classic, |d| {
                                d.border_color(gpui::transparent_black())
                                    .pl(px(1.))
                                    .child(div().absolute().left_0().top_0().bottom_0().w(px(1.)).bg(t.line_2))
                            })
                            .flex()
                            .flex_col()
                            .children(self.slot(Slot::Scratchpad, &t))
                            // Only the left edge is lit: the other three stand on the edges of the
                            // screen and the bar, so the ring there lies outside the surface.
                            .when(lit && !classic, |d| {
                                d.child(ashd_ui::lit_frame(0.).key("scratchpad-light").flush().top(px(-2.)).right(px(-2.)).bottom(px(-2.)))
                            }),
                    )
                    .into_any_element()
            }
            SurfaceKind::Bar => self.render_bar(&t),
            SurfaceKind::OverlayPassive | SurfaceKind::Desk => overlay::render_passive(self, window, cx).into_any_element(),
            SurfaceKind::OverlayModal => overlay::render_modal(self, window, cx).into_any_element(),
            SurfaceKind::ScratchpadZone => {
                // Nothing to draw, nothing to click: an empty input region, set once.
                let hit = self.hit.clone();
                div()
                    .size_full()
                    .child(
                        canvas(
                            move |_, window, _| {
                                let mut hit = hit.borrow_mut();
                                if hit.applied.is_none() {
                                    window.set_input_region(Some(&[]));
                                    hit.applied = Some(Vec::new());
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .size_0(),
                    )
                    .into_any_element()
            }
        };
        // Every surface: hover never outlives the pointer (see `pointer_exit_reset`).
        div()
            .size_full()
            .relative()
            .opacity(fade)
            .child(el)
            .child(crate::edges::pointer_watch(self.display, self.kind))
            .when(self.kind == SurfaceKind::OverlayPassive, |d| d.child(overlay::pointer_not_here_yet(self.visited.clone())))
            .child(overlay::pointer_exit_reset())
    }
}

// Window lifecycle. Rule (GPUI-NOTES G3): never open/close a window or build panels
// inside a `Shell` update — `open_window` renders the first frame synchronously and every
// panel may read the shell. These functions take the entity and do small, explicit updates.

/// The scratchpad's slide: starts off-screen and springs in when `animate`, else in place.
fn slide_start(kind: SurfaceKind, animate: bool) -> SpringValue {
    if kind == SurfaceKind::Scratchpad && animate {
        let mut s = SpringValue::new(0.0, SPRING_SCRATCHPAD);
        s.set_target(1.0);
        s
    } else {
        SpringValue::new(1.0, SPRING_SCRATCHPAD)
    }
}

/// Open one surface of `kind` on `display` (no entrance motion for the scratchpad: shell
/// start, theme-shape recreation).
pub(crate) fn open_surface(
    shell: &Entity<Shell>,
    display: DisplayId,
    kind: SurfaceKind,
    cx: &mut App,
) -> anyhow::Result<WindowHandle<SurfaceRoot>> {
    open_surface_with(shell, display, kind, false, false, cx)
}

/// [`open_surface`]; `animate` lets the scratchpad slide in.
pub(crate) fn open_surface_with(
    shell: &Entity<Shell>,
    display: DisplayId,
    kind: SurfaceKind,
    animate: bool,
    fade_in: bool,
    cx: &mut App,
) -> anyhow::Result<WindowHandle<SurfaceRoot>> {
    let (opts, slots) = {
        let s = shell.read(cx);
        anyhow::ensure!(!s.shutting_down, "shell is shutting down");
        let ds = s.displays.get(&display).ok_or_else(|| anyhow::anyhow!("unknown display {display:?}"))?;
        if let Some(h) = ds.windows.get(&kind) {
            return Ok(*h);
        }
        let opts = layer_options(kind, &ds.info, theme(cx));
        let slots = ds.slots(kind);
        (opts, slots)
    };
    let weak = shell.downgrade();
    let handle = cx.open_window(opts, move |_, cx| {
        cx.new(|cx| {
            if let Some(shell) = weak.upgrade() {
                cx.observe(&shell, |_, _, cx| cx.notify()).detach();
            }
            SurfaceRoot {
                kind,
                display,
                shell: weak,
                slots,
                hit: Default::default(),
                visited: Default::default(),
                size: Size::default(),
                focus: (kind == SurfaceKind::OverlayModal).then(|| cx.focus_handle()),
                keyboard: Default::default(),
                lingering: false,
                presence: overlay::initial_presence(theme(cx).design),
                closing: false,
                modal_panel: None,
                design: None,
                slide: slide_start(kind, animate),
                leaving: false,
                appear: {
                    let (enter, exit) = appear_timings();
                    let enter = if fade_in { Timing::new(timing::THEME_CROSSFADE, EASE_STANDARD) } else { enter };
                    let now = std::time::Instant::now();
                    if fade_in { Presence::entering(enter, exit, now) } else { Presence::present(enter, exit, now) }
                },
            }
        })
    })?;
    let id = display;
    tracing::info!("opened {} on {id:?}", kind.name());
    shell.update(cx, |s, _| {
        if let Some(ds) = s.displays.get_mut(&display) {
            match kind {
                SurfaceKind::OverlayPassive => ds.passive_below = false,
                SurfaceKind::OverlayModal => ds.passive_below = ds.windows.contains_key(&SurfaceKind::OverlayPassive),
                _ => {}
            }
            ds.windows.insert(kind, handle);
        }
    });
    Ok(handle)
}

pub(crate) fn close_surface(shell: &Entity<Shell>, display: DisplayId, kind: SurfaceKind, cx: &mut App) {
    let handle = shell.update(cx, |s, _| s.displays.get_mut(&display).and_then(|d| d.windows.remove(&kind)));
    if let Some(h) = handle {
        overlay::forget_window(h.window_id(), cx);
        remove_window(h, kind, 0, cx);
        let id = display;
        tracing::info!("closed {} on {id:?}", kind.name());
    }
}

/// `remove_window` fails while the window is being dispatched to (a close triggered by
/// its own event handler): retry at the end of the effect cycle so no layer surface is
/// left behind.
pub(crate) fn remove_window(h: WindowHandle<SurfaceRoot>, kind: SurfaceKind, attempt: u32, cx: &mut App) {
    // Its last word about the pointer and the keyboard never comes.
    if let Ok(display) = h.read(cx).map(|root| root.display) {
        crate::edges::closed(display, kind, cx);
    }
    if h.update(cx, |_, window, _| window.remove_window()).is_ok() {
        return;
    }
    if attempt >= 3 {
        // Already gone (the platform closed it) or never coming back: nothing to remove.
        tracing::debug!("{} window {:?} not removable (already closed?)", kind.name(), h.window_id());
        return;
    }
    cx.defer(move |cx| remove_window(h, kind, attempt + 1, cx));
}

/// Create surfaces + panel instances for displays that appeared, drop those that went,
/// refresh output names.
pub(crate) fn sync_displays(shell: &Entity<Shell>, cx: &mut App) {
    let current: Vec<(DisplayId, Option<uuid::Uuid>, Bounds<Pixels>)> =
        cx.displays().iter().map(|d| (d.id(), d.uuid().ok(), d.bounds())).collect();

    let gone: Vec<DisplayId> =
        shell.read(cx).displays.keys().copied().filter(|id| !current.iter().any(|(c, _, _)| c == id)).collect();
    for id in gone {
        tracing::info!("display {id:?} removed");
        // A modal shown there is dismissed properly (`on_close`), not just forgotten; a request or
        // an alarm goes on where the focus is now.
        if let Some(rank) = overlay::open_rank_on(shell, id, cx) {
            overlay::close_open(shell, rank != crate::ModalRank::Popup, cx);
        }
        flush_leaving(Some(id), cx);
        overlay::flush_closing(Some(id), cx);
        for kind in SurfaceKind::CLOSE_ORDER {
            close_surface(shell, id, kind, cx);
        }
        // Dropping the DisplaySurfaces releases that display's frame/passive panels.
        shell.update(cx, |s, _| {
            s.displays.remove(&id);
        });
        crate::anchors::forget_display(id, cx);
    }
    if shell.read(cx).shutting_down {
        return;
    }

    // name → logical rect as niri lays the output out (None while it is off).
    let outputs: Vec<(String, Option<Bounds<Pixels>>)> = shell
        .read(cx)
        .services
        .niri
        .state
        .read(cx)
        .outputs
        .iter()
        .map(|(name, o)| (name.clone(), o.logical.as_ref().map(logical_bounds)))
        .collect();
    let mut changed = false;
    for (id, uuid, gpui_bounds) in current {
        let output = uuid.and_then(|u| outputs.iter().find(|(n, _)| output_uuid(n) == u).map(|(n, _)| n.clone()));
        let known = shell.update(cx, |s, _| {
            let Some(ds) = s.displays.get_mut(&id) else { return false };
            let output = output.clone().or(ds.info.output.clone());
            let bounds = display_bounds(output.as_deref(), &outputs, gpui_bounds);
            let info = DisplayInfo { id, output, bounds };
            if ds.info != info {
                ds.info = info;
                changed = true;
            }
            true
        });
        if known {
            continue;
        }
        let bounds = display_bounds(output.as_deref(), &outputs, gpui_bounds);
        let info = DisplayInfo { id, output, bounds };
        tracing::info!("display {id:?} added: {} {:?} (gpui {:?})", info.output_label(), bounds.size, gpui_bounds.size);
        let (registry, ctx, scratch) = {
            let s = shell.read(cx);
            let ctx = PanelContext {
                shell: crate::ShellHandle(shell.downgrade()),
                services: s.services.clone(),
                niri: s.services.niri.state.clone(),
                niri_handle: s.services.niri.handle.clone(),
                display: Some(info.clone()),
            };
            (s.registry.clone(), ctx, s.scratch_visible)
        };
        let panels = registry.build(shell.read(cx).design, |p| !matches!(p, Placement::Modal(_)), &mut Vec::new(), &ctx, cx);
        shell.update(cx, |s, _| {
            s.displays.insert(id, DisplaySurfaces { info, panels, windows: HashMap::new(), passive_below: false });
        });
        changed = true;
        for kind in frame_kinds(scratch, theme(cx)) {
            if let Err(e) = open_surface(shell, id, kind, cx) {
                tracing::error!("cannot open {} on {id:?}: {e:#}", kind.name());
            }
        }
    }
    if changed {
        shell.update(cx, |_, cx| cx.notify());
    }
    // Something may have waited for a modal that went with its display.
    overlay::resume_waiting(shell, cx);
}

/// Recreate the frame surfaces of every display if the theme's frame geometry changed
/// since they were created (rail width, bar height, floating gap/margins). Layer-shell
/// margins and anchors cannot change on a live surface (GPUI-NOTES §2 item 9), so this
/// closes bar/rail/scratchpad and reopens them in creation order ([`frame_kinds`]: exclusive
/// zones). Panel instances are kept — only their windows are new.
pub(crate) fn sync_shape(shell: &Entity<Shell>, cx: &mut App) {
    let key = ShapeKey::of(theme(cx));
    let (old, ids, scratch) = {
        let s = shell.read(cx);
        (s.shape, s.displays.keys().copied().collect::<Vec<_>>(), s.scratch_visible)
    };
    if old == Some(key) || shell.read(cx).shutting_down {
        return;
    }
    shell.update(cx, |s, _| s.shape = Some(key));
    let Some(old) = old else { return };
    tracing::info!("frame shape changed {old:?} -> {key:?}: recreating frame surfaces");
    for id in ids {
        flush_leaving(Some(id), cx);
        for kind in [SurfaceKind::ScratchpadZone, SurfaceKind::Scratchpad, SurfaceKind::Rail, SurfaceKind::Bar] {
            close_surface(shell, id, kind, cx);
        }
        for kind in frame_kinds(scratch, theme(cx)) {
            if let Err(e) = open_surface_with(shell, id, kind, false, true, cx) {
                tracing::error!("cannot reopen {} on {id:?}: {e:#}", kind.name());
            }
        }
    }
    shell.update(cx, |_, cx| cx.notify());
}

/// The theme is of another design now: called once, at the middle of the crossfade, while the
/// contents of every surface are invisible ([`Theme::content`]) and before the first frame that
/// draws the other layout. No layer surface is recreated.
///
/// - ordinary popups close, without a fade; a request or an alarm stays and gets `on_design` and
///   `on_open`; a panel with `KEEPS_DESIGN` stays as it is (`overlay.rs`);
/// - panels of the old design alone are dropped, those of the new one alone are built;
/// - every other panel is told ([`crate::Panel::on_design`]).
pub(crate) fn sync_design(shell: &Entity<Shell>, cx: &mut App) {
    let design = theme(cx).design;
    if shell.read(cx).design == design || shell.read(cx).shutting_down {
        return;
    }
    tracing::info!("design: {}", design.label());
    overlay::design_closes(shell, cx);
    let (registry, base, displays) = {
        let s = shell.read(cx);
        let ctx = PanelContext {
            shell: crate::ShellHandle(shell.downgrade()),
            services: s.services.clone(),
            niri: s.services.niri.state.clone(),
            niri_handle: s.services.niri.handle.clone(),
            display: None,
        };
        (s.registry.clone(), ctx, s.displays.values().map(|d| d.info.clone()).collect::<Vec<_>>())
    };
    // Dropped at the end, when no surface draws them any more.
    let mut gone = Vec::new();

    let mut have = shell.update(cx, |s, _| {
        s.design = design;
        s.modal_panels.clone()
    });
    let kept = have.clone();
    let modals = registry.build(design, |p| matches!(p, Placement::Modal(_)), &mut have, &base, cx);
    gone.append(&mut have);
    shell.update(cx, |s, _| s.modal_panels = modals.clone());
    overlay::design_changed(shell, design, &modals, &kept, cx);

    for info in displays {
        let id = info.id;
        let ctx = PanelContext { display: Some(info), ..base.clone() };
        let Some(mut have) = shell.read(cx).displays.get(&id).map(|d| d.panels.clone()) else { continue };
        let kept = have.clone();
        let panels = registry.build(design, |p| !matches!(p, Placement::Modal(_)), &mut have, &ctx, cx);
        gone.append(&mut have);
        let windows = shell.update(cx, |s, _| {
            let Some(d) = s.displays.get_mut(&id) else { return Vec::new() };
            d.panels = panels.clone();
            d.windows.iter().map(|(k, h)| (*k, *h, d.slots(*k))).collect()
        });
        for (_, h, slots) in &windows {
            let slots = slots.clone();
            let _ = h.update(cx, |root, _, cx| {
                root.slots = slots;
                cx.notify();
            });
        }
        for p in panels.iter().filter(|p| kept.iter().any(|k| k.same(p))) {
            let on = match p.placement {
                Placement::Frame(Slot::Rail) => SurfaceKind::Rail,
                Placement::Frame(Slot::Scratchpad) => SurfaceKind::Scratchpad,
                Placement::Frame(_) => SurfaceKind::Bar,
                Placement::Desk => SurfaceKind::Desk,
                Placement::Passive | Placement::Modal(_) => SurfaceKind::OverlayPassive,
            };
            let window = windows.iter().find(|(k, _, _)| *k == on).map(|(_, h, _)| *h);
            tell_design(p, design, window, cx);
        }
    }
    drop(gone);
    overlay::refresh_passive(shell, cx);
    shell.update(cx, |_, cx| cx.notify());
    overlay::resume_waiting(shell, cx);
}

/// `on_design`, with the window the panel is drawn in when it can be had.
pub(crate) fn tell_design(p: &PanelInstance, design: Design, window: Option<WindowHandle<SurfaceRoot>>, cx: &mut App) {
    let told = window.is_some_and(|h| h.update(cx, |_, window, cx| p.on_design(design, Some(window), cx)).is_ok());
    if !told {
        p.on_design(design, None, cx);
    }
}

// ── the scratchpad slides ─────────────────────────────────────────────────────
//
// Showing creates the surface and springs the panel in from the right screen edge (spring
// 1.0 / 700, `SPRING_SCRATCHPAD`); hiding keeps the surface until the same spring has taken
// the panel out again. While it leaves the surface has no input and no exclusive zone (the
// windows re-flow at once, niri animates them), and the floating zone keeper is gone.
// Showing again while it leaves turns the spring around from where it is: no restart, no
// second surface.

/// Scratchpad surfaces that are sliding out, until their timer removes them.
#[derive(Default)]
struct LeavingFrames {
    list: Vec<LeavingFrame>,
    next: u64,
}

struct LeavingFrame {
    handle: WindowHandle<SurfaceRoot>,
    display: DisplayId,
    kind: SurfaceKind,
    token: u64,
}

impl gpui::Global for LeavingFrames {}

/// Exit is over when the slide is within this fraction of the distance (0.5 % = under 2 px).
const SLIDE_DONE: f32 = 0.005;

/// The exclusive zone an attached scratchpad claims; floating ones keep -1 (zone keeper).
fn attached_zone(theme: &Theme) -> Option<Pixels> {
    (theme.layout == LayoutVariant::Attached).then(|| px(metrics::SCRATCH_W))
}

fn begin_leave(shell: &Entity<Shell>, display: DisplayId, kind: SurfaceKind, cx: &mut App) {
    let handle = shell.update(cx, |s, _| s.displays.get_mut(&display).and_then(|d| d.windows.remove(&kind)));
    let Some(h) = handle else { return };
    let attached = attached_zone(theme(cx)).is_some();
    let left = h.update(cx, |root, window, cx| {
        root.leaving = true;
        root.slide.set_target(0.0); // towards the edge
        if attached {
            window.set_exclusive_zone(px(0.));
        }
        root.hit.borrow_mut().apply(Some(Vec::new()), window);
        cx.notify();
        root.slide.settle_within(SLIDE_DONE, std::time::Instant::now())
    });
    let Ok(wait) = left else {
        remove_window(h, kind, 0, cx);
        return;
    };
    let token = {
        let l = cx.default_global::<LeavingFrames>();
        l.next += 1;
        l.list.push(LeavingFrame { handle: h, display, kind, token: l.next });
        l.next
    };
    let on = display;
    tracing::info!("{} on {:?} leaves ({} ms)", kind.name(), on, wait.as_millis());
    cx.spawn(async move |cx| {
        cx.background_executor().timer(wait + std::time::Duration::from_millis(16)).await;
        cx.update(|cx| finish_leave(token, cx));
    })
    .detach();
}

fn finish_leave(token: u64, cx: &mut App) {
    let l = cx.default_global::<LeavingFrames>();
    let Some(ix) = l.list.iter().position(|l| l.token == token) else { return };
    let gone = l.list.remove(ix);
    remove_window(gone.handle, gone.kind, 0, cx);
    tracing::info!("{} on {:?} removed after its exit", gone.kind.name(), gone.display);
}

/// Turn a leaving surface of `kind` back into the live one. False: none was leaving.
fn revive_leaving(shell: &Entity<Shell>, display: DisplayId, kind: SurfaceKind, cx: &mut App) -> bool {
    let l = cx.default_global::<LeavingFrames>();
    let Some(ix) = l.list.iter().position(|l| l.display == display && l.kind == kind) else { return false };
    let back = l.list.remove(ix);
    let zone = attached_zone(theme(cx));
    let ok = back
        .handle
        .update(cx, |root, window, cx| {
            root.leaving = false;
            root.slide.set_target(1.0);
            if let Some(zone) = zone {
                window.set_exclusive_zone(zone);
            }
            // The next render gives it its input region back (`scratch_input`).
            cx.notify();
        })
        .is_ok();
    if !ok {
        remove_window(back.handle, kind, 0, cx);
        return false;
    }
    shell.update(cx, |s, _| {
        if let Some(ds) = s.displays.get_mut(&display) {
            ds.windows.insert(kind, back.handle);
        }
    });
    let on = display;
    tracing::info!("{} on {:?}: exit reversed", kind.name(), on);
    true
}

/// Remove the leaving scratchpad surfaces of `display` (all displays: `None`) now.
pub(crate) fn flush_leaving(display: Option<DisplayId>, cx: &mut App) {
    let l = cx.default_global::<LeavingFrames>();
    let (gone, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut l.list).into_iter().partition(|l| display.is_none_or(|d| l.display == d));
    l.list = keep;
    for g in gone {
        remove_window(g.handle, g.kind, 0, cx);
    }
}

pub(crate) fn set_scratch_visible(shell: &Entity<Shell>, visible: bool, cx: &mut App) {
    let ids: Vec<DisplayId> = shell.update(cx, |s, _| {
        if s.scratch_visible == visible {
            return Vec::new();
        }
        s.scratch_visible = visible;
        s.displays.keys().copied().collect()
    });
    for id in ids {
        if visible {
            // Appended after the bar and rail: the floating scratchpad (zone -1) stacks
            // above the bar's transparent right end, its zone keeper only narrows windows.
            for kind in scratch_kinds(theme(cx)) {
                if kind == SurfaceKind::Scratchpad && revive_leaving(shell, id, kind, cx) {
                    continue;
                }
                if let Err(e) = open_surface_with(shell, id, kind, true, false, cx) {
                    tracing::error!("cannot open {}: {e:#}", kind.name());
                }
            }
        } else {
            close_surface(shell, id, SurfaceKind::ScratchpadZone, cx);
            begin_leave(shell, id, SurfaceKind::Scratchpad, cx);
        }
    }
    shell.update(cx, |_, cx| cx.notify());
}

#[cfg(test)]
mod tests {
    use ashd_niri::niri_ipc::{LogicalOutput, Transform};

    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) }
    }

    #[test]
    fn fractional_scale_uses_niri_logical_size() {
        // Surface Laptop 4: 2496x1664 at 1.5; GPUI divides by wl_output's integer scale 2.
        let l = LogicalOutput { x: 0, y: 0, width: 1664, height: 1109, scale: 1.5, transform: Transform::Normal };
        let niri = vec![("eDP-1".to_string(), Some(logical_bounds(&l)))];
        let gpui = rect(0., 0., 1248., 832.);
        assert_eq!(display_bounds(Some("eDP-1"), &niri, gpui), rect(0., 0., 1664., 1109.));
    }

    #[test]
    fn the_bar_lies_over_the_lower_end_of_the_rail() {
        // over a fullscreen window the rail alone reaches the bottom of the output
        for name in ashd_tokens::ThemeName::ALL {
            let t = Theme::get(name);
            assert_eq!(frame_kinds(false, &t), vec![SurfaceKind::Rail, SurfaceKind::Bar], "{name}: later is above");
            let floating = Theme { layout: LayoutVariant::Floating, ..t };
            assert_eq!(frame_kinds(false, &floating), vec![SurfaceKind::Bar, SurfaceKind::Rail]);
        }
    }

    #[test]
    fn falls_back_to_gpui_bounds() {
        let gpui = rect(0., 0., 1920., 1080.);
        let niri = vec![("DP-1".to_string(), None), ("DP-2".to_string(), Some(rect(1920., 0., 0., 0.)))];
        // output not known yet, unknown name, output off, degenerate rect
        assert_eq!(display_bounds(None, &niri, gpui), gpui);
        assert_eq!(display_bounds(Some("HDMI-A-1"), &niri, gpui), gpui);
        assert_eq!(display_bounds(Some("DP-1"), &niri, gpui), gpui);
        assert_eq!(display_bounds(Some("DP-2"), &niri, gpui), gpui);
    }
}
