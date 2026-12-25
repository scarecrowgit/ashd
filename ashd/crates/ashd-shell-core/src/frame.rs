//! Frame geometry shared by shell-core (surfaces) and the frame panels (rail, bar, dock):
//! the per-theme shape of the bottom row and the fullscreen signal.
//!
//! Bottom row per `DockVariant` (desk-05..08, desk-10; the built-in themes use `Bar`):
//! - `Bar` (Ash, Lumen): one full-width bar `bar_h` high ([`bar_row`]): status block at the left
//!   edge, as wide as its content, dock in the middle of the output, end group at the right edge.
//! - `Split` (desk-06): a 560 status pill, then — between the status pill and the right
//!   edge of the main area — three pills spread with `space-between`: launcher + workspace
//!   label, dock apps, mode switch + session.
//! - `Pill` (desk-07): the 560 status pill, then one pill (radius = 2 × panel
//!   radius) centred in the rest of the row: launcher │ apps │ mode switch │ session.
//!
//! Floating layouts inset everything by the theme gap; the main area (windows) is the
//! rectangle between rail, scratchpad and bottom row, also `gap` apart from each.

use std::collections::HashMap;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, DisplayId, Div, Element, ElementId, Global, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, Style, StyleRefinement, Styled, Window, div, point, px, size,
};
use ashd_niri::NiriState;
use ashd_tokens::{DockVariant, LayoutVariant, metrics};
use ashd_ui::Theme;

/// Pill padding / inner gap (desk-06 l.1665 `gap: 12px; padding: 0 12px`; desk-07 l.1631
/// `padding: 0 8px`).
pub const SPLIT_PILL_PAD_X: f32 = 12.0;
pub const DOCK_PILL_PAD_X: f32 = 8.0;
pub const PILL_GAP: f32 = 12.0;
/// Separator inside the dock pill: 1×24 `line`.
pub const PILL_SEP_H: f32 = 24.0;

/// The theme's gap if the layout is floating, else 0.
pub fn inset(t: &Theme) -> Pixels {
    if t.layout == LayoutVariant::Floating { t.gap } else { px(0.) }
}

/// A floating frame box: `surface` fill, 1px `frame` border, panel radius (status pill,
/// split pills, the rail / scratchpad of floating themes).
pub fn frame_box(t: &Theme) -> Div {
    div().bg(t.surface).border_1().border_color(t.frame).rounded(t.radius_panel)
}

/// Corner radius of the `Pill` dock (desk-07 `16px` = 2 × 8).
pub fn dock_pill_radius(t: &Theme) -> Pixels {
    t.radius_panel * 2.
}

/// Dock app button (desk-05 `34`, raised to 40 in the 52 bar so the indicator clears the glyph; desk-06..08 `38`).
pub fn dock_app_size(t: &Theme) -> f32 {
    match t.dock {
        DockVariant::Bar => 40.0,
        DockVariant::Split | DockVariant::Pill => 38.0,
    }
}

/// Inner radius of a control nested in a bordered control (segment in the mode switch,
/// column in a rail thumbnail): the control radius minus the 1px border (desk-07 `3px`
/// in `4px`).
pub fn nested_radius(t: &Theme) -> Pixels {
    (t.radius_control - px(1.)).max(px(0.))
}

// ── the bar's row ─────────────────────────────────────────────────────────────

/// What the last frame of a bar measured, output-local px along x. The status block reads it to
/// decide which of its items fit: room for it is [`BarFit::room`].
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct BarFit {
    /// The bar.
    pub width: f32,
    /// Natural widths of the status block, the dock and the end group.
    pub status: f32,
    pub dock: f32,
    pub end: f32,
    /// Left edge of the dock.
    pub dock_left: f32,
}

impl BarFit {
    /// How wide the status block may be while the dock stands in the middle of the output.
    pub fn room(&self) -> f32 {
        ((self.width - self.dock) / 2. - metrics::bar::DOCK_ROOM).max(0.)
    }
}

/// Left edge of a dock `dock` wide in a bar `width` wide: in the middle of the output; where that
/// would reach into the status block, right after the block; and never into the end group as long
/// as there is another way.
pub fn dock_left(width: f32, status: f32, dock: f32, end: f32) -> f32 {
    let room = metrics::bar::DOCK_ROOM;
    let after_status = if status > 0. { status + room } else { 0. };
    let before_end = width - end - if end > 0. { room } else { 0. } - dock;
    ((width - dock) / 2.).min(before_end).max(after_status).round()
}

#[derive(Default)]
struct BarFits(HashMap<DisplayId, BarFit>);

impl Global for BarFits {}

/// The last measurement of `display`'s bar (`None` before its first frame).
pub fn bar_fit(display: DisplayId, cx: &App) -> Option<BarFit> {
    cx.try_global::<BarFits>()?.0.get(&display).copied()
}

/// The bar's three groups in one row. Each is laid out at its natural width and the full height.
pub(crate) fn bar_row(display: DisplayId, status: Div, dock: Div, end: Div) -> BarRow {
    BarRow { display, parts: [status, dock, end].map(|d| d.into_any_element()), style: StyleRefinement::default() }
}

pub(crate) struct BarRow {
    display: DisplayId,
    parts: [AnyElement; 3],
    style: StyleRefinement,
}

impl Styled for BarRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Element for BarRow {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        use gpui::Refineable as _;
        let mut style = Style::default();
        style.refine(&self.style);
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        b: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let space = size(AvailableSpace::MaxContent, AvailableSpace::Definite(b.size.height));
        let [status, dock, end] = self.parts.each_mut().map(|p| f32::from(p.layout_as_root(space, window, cx).width));
        let width = f32::from(b.size.width);
        let left = dock_left(width, status, dock, end);
        for (part, x) in self.parts.iter_mut().zip([0., left, width - end]) {
            part.prepaint_at(b.origin + point(px(x), px(0.)), window, cx);
        }
        let fit = BarFit { width, status, dock, end, dock_left: left };
        let fits = &mut cx.default_global::<BarFits>().0;
        if fits.insert(self.display, fit) != Some(fit) {
            // The status block may choose another form now.
            window.request_animation_frame();
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        for part in &mut self.parts {
            part.paint(window, cx);
        }
    }
}

/// Right padding of the bottom row inside the bar surface: in floating layouts the row
/// ends at the main area's right edge, i.e. left of the scratchpad while it is shown
/// (desk-06: dock row `580 + 980 = 1560` = scratchpad left − gap).
pub fn bar_row_right_pad(t: &Theme, scratch_visible: bool) -> Pixels {
    if t.layout == LayoutVariant::Floating && scratch_visible { px(metrics::SCRATCH_W) + t.gap } else { px(0.) }
}

/// Whether a fullscreen window covers `output`: the visible workspace is a fullscreen
/// workspace (the compositor's `fullscreen-workspaces`; exact), else the active window is
/// fullscreen. Only the *passive overlay chrome* (strip header, canvas chip, minimap) asks:
/// it lives on the overlay layer, which the compositor draws over fullscreen windows. The
/// bar and the rail are on the top layer and never ask: the compositor covers them and
/// reveals them on an edge dwell, and they must always render their real content.
///
/// niri-ipc has no fullscreen flag for a window on an ordinary workspace;
/// a fullscreen tile is exactly the output's logical size (measured in the nested session:
/// `fullscreen-window` → tile 1920×1080; `maximize-column` → 1424×984, never the output
/// size while the bar's exclusive zone exists). Floating windows are excluded (a floating
/// window can be sized to the output by hand).
pub fn is_fullscreen(niri: &NiriState, output: &str) -> bool {
    let Some(ws) = niri.active_workspace(output) else { return false };
    if ashd_niri::is_fullscreen_workspace(ws) {
        return true;
    }
    let Some(o) = niri.outputs.get(output).and_then(|o| o.logical) else { return false };
    let Some(w) = ws.active_window_id.and_then(|id| niri.windows.get(&id)) else { return false };
    let (tw, th) = w.layout.tile_size;
    !w.is_floating && (tw - o.width as f64).abs() < 0.5 && (th - o.height as f64).abs() < 0.5
}

#[cfg(test)]
mod tests {
    use ashd_niri::niri_ipc::{Event, LogicalOutput, Output, Transform, Window, WindowLayout, Workspace};

    use super::*;

    #[test]
    fn the_dock_stands_in_the_middle_of_the_output() {
        // Bar.png: 11 apps, 42 + 19 + 11 × 42 = 523 wide
        assert_eq!(dock_left(1920., 605., 523., 360.), 699.);
        // the Surface: the middle would be under the status block, so it starts after it
        assert_eq!(dock_left(1664., 605., 523., 360.), 629.);
        // pushed left by a wide end group, but never over the status block
        assert_eq!(dock_left(1664., 300., 700., 500.), 440.);
        assert_eq!(dock_left(1664., 605., 900., 360.), 629.);
        assert_eq!(dock_left(1920., 0., 523., 0.), 699.);
        let fit = BarFit { width: 1664., status: 605., dock: 523., end: 360., dock_left: 629. };
        assert_eq!(fit.room(), 546.5);
    }

    fn output() -> Output {
        Output {
            name: "DP-1".into(),
            make: String::new(),
            model: String::new(),
            serial: None,
            physical_size: None,
            modes: vec![],
            current_mode: None,
            is_custom_mode: false,
            vrr_supported: false,
            vrr_enabled: false,
            logical: Some(LogicalOutput { x: 0, y: 0, width: 1920, height: 1080, scale: 1.0, transform: Transform::Normal }),
            max_bpc: None,
        }
    }

    fn win(id: u64, tile: (f64, f64), floating: bool) -> Window {
        Window {
            id,
            title: None,
            app_id: None,
            pid: None,
            workspace_id: Some(1),
            is_focused: true,
            is_floating: floating,
            is_urgent: false,
            layout: WindowLayout {
                pos_in_scrolling_layout: Some((1, 1)),
                tile_size: tile,
                window_size: (tile.0 as i32, tile.1 as i32),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0.0, 0.0),
                pos_in_canvas: None,
                is_pinned: false,
            },
            focus_timestamp: None,
            hidden_from_workspace_id: None,
        }
    }

    fn state(w: Window) -> NiriState {
        let mut n = NiriState::default();
        n.outputs.insert("DP-1".into(), output());
        n.apply(Event::WorkspacesChanged {
            workspaces: vec![Workspace {
                id: 1,
                idx: 1,
                name: None,
                output: Some("DP-1".into()),
                is_urgent: false,
                is_active: true,
                is_focused: true,
                active_window_id: Some(w.id),
                mode: Default::default(),
                is_hidden: false,
                fullscreen_window_id: None,
                fullscreen_origin_id: None,
            }],
        });
        n.apply(Event::WindowsChanged { windows: vec![w] });
        n
    }

    #[test]
    fn fullscreen_is_an_output_sized_tile() {
        assert!(is_fullscreen(&state(win(7, (1920.0, 1080.0), false)), "DP-1"));
        assert!(!is_fullscreen(&state(win(7, (1424.0, 984.0), false)), "DP-1"));
        assert!(!is_fullscreen(&state(win(7, (1920.0, 1080.0), true)), "DP-1"));
        assert!(!is_fullscreen(&state(win(7, (1920.0, 1080.0), false)), "HDMI-A-1"));
    }

    #[test]
    fn a_fullscreen_workspace_is_fullscreen_whatever_the_tile_size() {
        let mut n = state(win(7, (1424.0, 984.0), false));
        assert!(!is_fullscreen(&n, "DP-1"));
        let mut fs = n.workspaces[&1].clone();
        fs.id = 2;
        fs.idx = 0;
        fs.fullscreen_origin_id = Some(1);
        fs.fullscreen_window_id = None; // its window has just left: still covered until the switch
        n.apply(Event::WorkspacesChanged { workspaces: vec![fs] });
        assert!(is_fullscreen(&n, "DP-1"));
    }

    #[test]
    fn labels_are_in_caps_unless_the_theme_says_otherwise() {
        for name in ashd_tokens::ThemeName::ALL {
            assert_eq!(Theme::get(name).label_text("scroll · 2 cols").as_ref(), "SCROLL · 2 COLS", "{name}");
        }
        let t = Theme { label_caps: false, ..Theme::get(ashd_tokens::ThemeName::Ash) };
        assert_eq!(t.label_text("scroll · 2 cols").as_ref(), "scroll · 2 cols");
    }

    #[test]
    fn bottom_row_geometry() {
        let ash = Theme::get(ashd_tokens::ThemeName::Ash);
        assert_eq!(bar_row_right_pad(&ash, true), px(0.));
        // desk-07: floating, gap 10, panel radius 8, control radius 4
        let floating = Theme { layout: LayoutVariant::Floating, gap: px(10.), radius_panel: px(8.), radius_control: px(4.), ..ash };
        assert_eq!(bar_row_right_pad(&floating, true), px(350.));
        assert_eq!(bar_row_right_pad(&floating, false), px(0.));
        assert_eq!(dock_pill_radius(&floating), px(16.));
        assert_eq!(nested_radius(&floating), px(3.));
    }
}
