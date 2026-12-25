//! The page of the canvas map ("how do I get there"): the whole plane of one canvas workspace with
//! its groups, windows, the viewport and the jump trail; on the left the groups (fly targets),
//! the five saved views and the windows nearest first.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement, MouseButton, ObjectFit,
    ParentElement as _, PathBuilder, Pixels, Render, SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window,
    canvas, div, fill, img, point, px, size,
};
use ashd_niri::PlaneRect;
use ashd_ui::{Icon, Theme, alpha, hover_wash, icon, theme};

use crate::{
    CanvasMapPanel, geom, glyph,
    model::{self, CanvasRow},
    view::{caps, ghost, kc, mono, sans},
};

/// Share of the larger side added around the canvas bounds.
const PAD_SHARE: f64 = 0.04;

/// Plane → map transform: `map = (plane - origin) * scale + shift`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapXform {
    pub origin: (f64, f64),
    pub scale: f64,
    pub shift: (f64, f64),
}

impl MapXform {
    /// Fit `bounds` (padded) into `w × h`, keeping the aspect, centred.
    pub fn fit(bounds: PlaneRect, w: f64, h: f64) -> Self {
        let pad = (bounds.w.max(bounds.h) * PAD_SHARE).max(1.0);
        let b = bounds.padded(pad);
        let scale = (w / b.w.max(1.0)).min(h / b.h.max(1.0));
        let shift = ((w - b.w * scale) / 2.0, (h - b.h * scale) / 2.0);
        Self { origin: (b.x, b.y), scale, shift }
    }

    pub fn to_map(&self, p: (f64, f64)) -> (f64, f64) {
        ((p.0 - self.origin.0) * self.scale + self.shift.0, (p.1 - self.origin.1) * self.scale + self.shift.1)
    }

    pub fn to_plane(&self, m: (f64, f64)) -> (f64, f64) {
        ((m.0 - self.shift.0) / self.scale + self.origin.0, (m.1 - self.shift.1) / self.scale + self.origin.1)
    }

    pub fn rect(&self, r: &PlaneRect) -> PlaneRect {
        let (x, y) = self.to_map((r.x, r.y));
        PlaneRect::new(x, y, r.w * self.scale, r.h * self.scale)
    }
}

/// What the map's plane covers: windows, regions, the view and the jump trail.
pub fn map_bounds(c: &CanvasRow, trail: &[(f64, f64)]) -> PlaneRect {
    let mut b = c.bounds().unwrap_or(PlaneRect::new(0.0, 0.0, 1920.0, 1080.0));
    for p in trail {
        b = b.union(&PlaneRect::new(p.0, p.1, 1.0, 1.0));
    }
    b
}

/// The plane's dot grid (`line` dots every `step` px), painted.
fn dots(step: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b: Bounds<Pixels>, _, window: &mut Window, _| {
            let (w, h): (f32, f32) = (b.size.width.into(), b.size.height.into());
            let mut y = step / 2.0;
            while y < h {
                let mut x = step / 2.0;
                while x < w {
                    window.paint_quad(fill(Bounds { origin: point(b.origin.x + px(x), b.origin.y + px(y)), size: size(px(1.), px(1.)) }, color));
                    x += step;
                }
                y += step;
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Look of a window tile.
struct TileLook {
    selected: bool,
    focused: bool,
    glyph: Icon,
}

/// A window tile: its picture (the app's glyph until one arrives), app badge, title on hover /
/// when selected. A click focuses the window (and closes the map); the right button selects it.
fn tile(
    panel: &CanvasMapPanel,
    id: u64,
    r: PlaneRect,
    look: TileLook,
    cx: &mut Context<CanvasMapPanel>,
) -> AnyElement {
    let t = theme(cx).clone();
    let Some(w) = panel.model.wins.get(&id) else { return div().into_any_element() };
    let bw = if look.selected { 2.0 } else { 1.0 };
    let (tw, th) = (r.w as f32, r.h as f32);
    let bd = if look.selected {
        t.accent
    } else if look.focused {
        t.fg
    } else {
        t.line
    };
    let group: SharedString = format!("ov-tile-{id}").into();
    let badge = (tw.min(th) * 0.28).clamp(geom::BADGE_MIN, geom::BADGE_MAX);
    let show_badge = panel.shots.image(id).is_some() && th >= badge + 8.0 && tw >= badge + 8.0;
    let gc = if look.selected || look.focused { t.accent } else { t.fg_muted };
    div()
        .id(("ov-tile", id))
        .group(group.clone())
        .absolute()
        .left(px(r.x as f32))
        .top(px(r.y as f32))
        .w(px(tw.max(2.0)))
        .h(px(th.max(2.0)))
        .border(px(bw))
        .border_color(bd)
        .bg(if look.selected { t.surface_2 } else { t.surface })
        .overflow_hidden()
        .cursor_pointer()
        .child(match panel.shots.image(id) {
            Some(i) => img(i).size_full().object_fit(ObjectFit::Cover).into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(icon(look.glyph, (tw.min(th) * 0.4).clamp(geom::GLYPH_MIN, geom::GLYPH_MAX)).text_color(t.fg_muted))
                .into_any_element(),
        })
        .when(show_badge, |d| {
            d.child(
                div()
                    .absolute()
                    .left(px(5.))
                    .bottom(px(5.))
                    .size(px(badge))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(t.surface_2)
                    .border_1()
                    .border_color(t.line)
                    .rounded(t.radius_control)
                    .child(icon(look.glyph, (badge - 6.0).clamp(10.0, 15.0)).text_color(gc)),
            )
        })
        .when(th >= 22.0, |d| {
            d.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top_0()
                    .px(px(6.))
                    .py(px(3.))
                    .bg(alpha(t.bg, 0.88))
                    .font_family(t.font_mono.clone())
                    .text_size(px(10.5))
                    .line_height(px(14.))
                    .text_color(t.fg)
                    .truncate()
                    .opacity(if look.selected { 1.0 } else { 0.0 })
                    .group_hover(group, |s| s.opacity(1.0))
                    .child(SharedString::from(w.label().to_string())),
            )
        })
        // A click (or a tap) goes to the window; the right button only selects it.
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.focus_window(id, cx);
        }))
        .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.select(id, cx);
        }))
        .into_any_element()
}

/// The modal's output size.
fn out_size(panel: &CanvasMapPanel, cx: &App) -> (f32, f32) {
    panel
        .ctx
        .shell
        .modal_display(cx)
        .map(|d| {
            let s = d.size();
            (f32::from(s.width), f32::from(s.height))
        })
        .unwrap_or((1920.0, 1080.0))
}

impl Render for CanvasMapPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        div()
            .id("canvas-map")
            .size_full()
            .relative()
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .bg(alpha(t.bg, 0.97))
            .font_family(t.font_sans.clone())
            .text_color(t.fg)
            .child(self.map_page(&t, cx))
            .children(self.toast.clone().map(|text| {
                div().absolute().left_0().right_0().bottom(px(22.)).flex().justify_center().child(
                    div()
                        .px(px(14.))
                        .py(px(9.))
                        .bg(t.surface_2)
                        .relative()
                        .border_1()
                        .border_color(t.line)
                        .rounded(t.radius_control)
                        .child(div().absolute().left(px(-1.)).top(px(-1.)).bottom(px(-1.)).w(px(2.)).bg(t.accent))
                        .shadow(t.shadow_overlay())
                        .font_family(t.font_mono.clone())
                        .text_size(px(12.))
                        .text_color(t.fg)
                        .child(text),
                )
            }))
    }
}

impl CanvasMapPanel {
    fn look(&self, id: u64, cx: &App) -> TileLook {
        let w = self.model.wins.get(&id);
        TileLook {
            selected: self.sel == Some(id),
            focused: w.is_some_and(|w| w.focused),
            glyph: glyph(&self.ctx, w.map_or("", |w| w.app_id.as_str()), cx),
        }
    }

    /// The map's size for the modal's output.
    fn map_size(&self, cx: &App) -> (f32, f32) {
        let (w, h) = out_size(self, cx);
        (
            (w - geom::MAP_ASIDE_W - 2.0 * geom::MAP_PAD_X).max(200.0),
            (h - geom::HEADER_H - geom::MAP_PAD_TOP - geom::MAP_FOOT_H).max(150.0),
        )
    }

    fn map_page(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.model.map_canvas(self.sel).cloned() else {
            return div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .child(self.map_header(None, t, cx))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(sans("no canvas workspace · Super+G turns one into a canvas", 13., FontWeight::NORMAL, t.fg_muted, t)),
                )
                .into_any_element();
        };
        let c = row.canvas.clone().unwrap_or_default();
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .child(self.map_header(Some((&row, &c)), t, cx))
            .child(div().flex_1().min_h_0().flex().child(self.map_aside(&row, &c, t, cx)).child(self.map_area(&row, &c, t, cx)))
            .into_any_element()
    }

    fn map_header(&mut self, row: Option<(&model::Row, &CanvasRow)>, t: &Theme, cx: &mut Context<Self>) -> Div {
        let crumb = row
            .map(|(r, c)| {
                let mut s = format!("{} › {}", r.output, r.label());
                if let Some(v) = c.visible() {
                    let center = v.center();
                    if let Some(g) = c.groups.iter().find(|g| g.rect.contains(center)) {
                        s.push_str(&format!(" › {}", g.name));
                    }
                }
                s
            })
            .unwrap_or_default();
        let zoom = row
            .and_then(|(_, c)| c.view.as_ref())
            .map(|v| format!("{}%", (v.target_zoom * 100.0).round() as i64))
            .unwrap_or_else(|| "–".into());
        let can_back = self.hist_ix > 0 && !self.history.is_empty();
        let can_fwd = self.hist_ix + 1 < self.history.len();
        let square = |id: &'static str, ic: Icon, on: bool| {
            div()
                .id(id)
                .size(px(32.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(t.line)
                .rounded(t.radius_control)
                .cursor_pointer()
                .child(hover_wash(t.surface_2, None, t.radius_control))
                .child(icon(ic, 14.).text_color(if on { t.fg } else { t.line }))
        };
        let zbtn = |id: &'static str, text: &'static str| {
            div()
                .id(id)
                .w(px(30.))
                .h(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_color(t.fg)
                .child(hover_wash(t.surface_2, None, t.radius_control))
                .child(text)
        };
        div()
            .h(px(geom::HEADER_H))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(geom::PAD_X))
            .border_b_1()
            .border_color(t.line)
            .child(
                ghost("map-back", t)
                    .child(icon(Icon::ChevronLeft, 14.).text_color(t.fg))
                    .child("overview")
                    .child(kc("Tab", t))
                    .on_click(cx.listener(|this, _, _, _| this.open_overview())),
            )
            .child(mono(crumb, 14., t.fg, t).font_weight(FontWeight::MEDIUM))
            .child(div().flex_1())
            .when(row.is_some(), |d| {
                d.child(square("map-hist-back", Icon::ChevronLeft, can_back).on_click(cx.listener(|this, _, _, cx| this.history_step(-1, cx))))
                    .child(square("map-hist-fwd", Icon::ChevronRight, can_fwd).on_click(cx.listener(|this, _, _, cx| this.history_step(1, cx))))
                    .child(kc("[", t))
                    .child(kc("]", t))
                    .child(
                        div()
                            .ml(px(8.))
                            .h(px(32.))
                            .flex()
                            .items_center()
                            .border_1()
                            .border_color(t.line)
                            .rounded(t.radius_control)
                            .font_family(t.font_mono.clone())
                            .text_size(px(12.))
                            .child(zbtn("map-zoom-out", "−").on_click(cx.listener(|this, _, _, cx| this.zoom_step(false, cx))))
                            .child(div().min_w(px(54.)).flex().justify_center().text_color(t.fg).child(zoom))
                            .child(zbtn("map-zoom-in", "+").on_click(cx.listener(|this, _, _, cx| this.zoom_step(true, cx)))),
                    )
                    .child(
                        ghost("map-fit", t)
                            .child(icon(Icon::Fit, 14.).text_color(t.fg))
                            .child("fit all")
                            .child(kc("f", t))
                            .on_click(cx.listener(|this, _, _, cx| this.fit_all(cx))),
                    )
            })
    }

    fn map_aside(&mut self, _row: &model::Row, c: &CanvasRow, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let visible = c.visible();
        // groups
        let mut groups = div().flex().flex_col().gap(px(6.)).child(caps("groups", t));
        if c.groups.is_empty() {
            groups = groups.child(sans("no windows on this canvas", 12., FontWeight::NORMAL, t.fg_muted, t));
        }
        for (i, g) in c.groups.iter().enumerate() {
            let (here, in_view) = match &visible {
                Some(v) => match model::bearing(g.rect.center(), v) {
                    (None, _) => ("here".to_string(), true),
                    (Some(a), _) => (a.to_string(), false),
                },
                None => (String::new(), false),
            };
            let rect = g.rect;
            groups = groups.child(
                div()
                    .id(("map-group", i))
                    .h(px(34.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .border_1()
                    .border_color(if in_view { t.accent } else { t.line })
                    .rounded(t.radius_control)
                    .cursor_pointer()
                    .child(hover_wash(t.surface_2, None, t.radius_control))
                    .child(sans(g.name.clone(), 12.5, FontWeight::MEDIUM, t.fg, t).flex_1().truncate())
                    .child(mono(g.windows.len().to_string(), 11., t.fg_muted, t))
                    .child(mono(here, 11., t.fg_muted, t).w(px(34.)).flex().justify_end())
                    .on_click(cx.listener(move |this, _, _, cx| this.fly_fit(rect, 1.12, cx))),
            );
        }
        // saved views
        let key = self.map_key_name().unwrap_or_default();
        let slots = self.saved.slots(&key);
        let mut views = div().flex().flex_col().gap(px(6.)).child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(caps("views · 1–5", t))
                .child(
                    div()
                        .id("map-save")
                        .cursor_pointer()
                        .child(sans("save this view · Ctrl+n", 11., FontWeight::NORMAL, t.accent, t))
                        .on_click(cx.listener(|this, _, _, cx| this.save_next(cx))),
                ),
        );
        for (i, s) in slots.iter().enumerate() {
            let slot = i as u8 + 1;
            let current = match (s, c.view.as_ref()) {
                (Some(s), Some(v)) => {
                    let (x, y) = ashd_niri::canvas::target_center(v);
                    (s.cx - x).abs() < 5.0 && (s.cy - y).abs() < 5.0 && (s.zoom - v.target_zoom).abs() < 0.01
                }
                _ => false,
            };
            let text = match s {
                Some(s) => {
                    let group = c.groups.iter().find(|g| g.rect.contains((s.cx, s.cy))).map(|g| g.name.clone());
                    match group {
                        Some(g) => format!("{g} · {}%", (s.zoom * 100.0).round() as i64),
                        None => format!("saved · {}, {}", s.cx.round() as i64, s.cy.round() as i64),
                    }
                }
                None => format!("empty · Ctrl+{slot} saves"),
            };
            views = views.child(
                div()
                    .id(("map-view", i))
                    .h(px(30.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .border_1()
                    .border_color(if current { t.accent } else { t.line })
                    .rounded(t.radius_control)
                    .cursor_pointer()
                    .child(hover_wash(t.surface_2, None, t.radius_control))
                    .child(kc(slot.to_string(), t))
                    .child(sans(text, 12., FontWeight::NORMAL, if s.is_some() { t.fg } else { t.fg_muted }, t).truncate())
                    .on_click(cx.listener(move |this, _, _, cx| this.go_view(slot, cx))),
            );
        }
        // windows, nearest first
        let mut near = div().flex().flex_col().gap(px(2.)).min_h_0().child(caps("windows · nearest first", t).mb(px(4.)));
        for (id, d, arrow) in model::nearest(c) {
            let Some(w) = self.model.wins.get(&id) else { continue };
            let glyph = glyph(&self.ctx, &w.app_id, cx);
            let on = self.sel == Some(id);
            let (dist, dc) = match arrow {
                None if visible.is_some() => ("in view".to_string(), t.ok),
                None => (String::new(), t.fg_muted),
                Some(a) => (format!("{a} {}", model::fmt_distance(d)), t.fg_muted),
            };
            near = near.child(
                div()
                    .id(("map-near", id))
                    .h(px(26.))
                    .px(px(6.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .rounded(t.radius_control)
                    .when(on, |d| d.bg(t.surface_2))
                    .cursor_pointer()
                    .child(icon(glyph, 13.).text_color(t.fg_muted))
                    .child(mono(w.label().to_string(), 11.5, t.fg, t).flex_1().min_w_0().truncate())
                    .child(mono(dist, 10.5, dc, t).whitespace_nowrap())
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                        if ev.click_count() >= 2 { this.focus_window(id, cx) } else { this.select(id, cx) }
                    })),
            );
        }
        div()
            .id("map-aside")
            .w(px(geom::MAP_ASIDE_W))
            .flex_none()
            .border_r_1()
            .border_color(t.line)
            .px(px(18.))
            .py(px(16.))
            .flex()
            .flex_col()
            .gap(px(18.))
            .overflow_y_scroll()
            .child(groups)
            .child(views)
            .child(near)
            .into_any_element()
    }

    fn map_area(&mut self, row: &model::Row, c: &CanvasRow, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (mw, mh) = self.map_size(cx);
        let trail: Vec<(f64, f64)> = {
            let mine: Vec<_> = self.history.iter().filter(|j| j.ws == row.ws).collect();
            mine.iter().rev().take(geom::TRAIL_LEN).rev().map(|j| j.center).collect()
        };
        let xf = MapXform::fit(map_bounds(c, &trail), mw as f64, mh as f64);
        let rect = |r: PlaneRect| {
            let m = xf.rect(&r);
            div().absolute().left(px(m.x as f32)).top(px(m.y as f32)).w(px((m.w as f32).max(2.0))).h(px((m.h as f32).max(2.0)))
        };
        let bounds_cell = self.map_bounds.clone();
        let mut map = div()
            .id("map")
            .relative()
            .w(px(mw))
            .h(px(mh))
            .bg(t.bg)
            .overflow_hidden()
            .cursor_crosshair()
            .child(dots(geom::DOT_STEP_MAP, t.line))
            .child(
                canvas(move |b: Bounds<Pixels>, _, _| bounds_cell.set(Some(b)), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            );
        for (i, g) in c.groups.iter().enumerate() {
            let r = g.rect;
            map = map.child(rect(r).border_1().border_dashed().border_color(t.line)).child({
                let m = xf.rect(&r);
                div()
                    .id(("map-group-label", i))
                    .absolute()
                    .left(px(m.x as f32 - 1.0))
                    .top(px(m.y as f32 - 22.0))
                    .h(px(20.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .border_1()
                    .border_color(t.line)
                    .bg(t.surface)
                    .rounded(t.radius_control)
                    .cursor_pointer()
                    .child(mono(g.name.clone(), 10.5, t.fg_muted, t).font_weight(FontWeight::MEDIUM).whitespace_nowrap())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.fly_fit(r, 1.12, cx);
                    }))
            });
        }
        if trail.len() > 1 {
            let pts: Vec<(f32, f32)> = trail.iter().map(|p| xf.to_map(*p)).map(|(x, y)| (x as f32, y as f32)).collect();
            let color = alpha(t.accent, 0.6);
            map = map.child(
                canvas(
                    |_, _, _| {},
                    move |b: Bounds<Pixels>, _, window: &mut Window, _| {
                        let mut pb = PathBuilder::stroke(px(1.)).dash_array(&[px(3.), px(4.)]);
                        for (i, (x, y)) in pts.iter().enumerate() {
                            let p = point(b.origin.x + px(*x), b.origin.y + px(*y));
                            if i == 0 { pb.move_to(p) } else { pb.line_to(p) }
                        }
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, color);
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        }
        for (id, r) in &c.windows {
            let look = self.look(*id, cx);
            map = map.child(tile(self, *id, xf.rect(r), look, cx));
        }
        let zoom_pct = c.view.as_ref().map(|v| (v.target_zoom * 100.0).round() as i64);
        if let Some(v) = c.visible() {
            let m = xf.rect(&v);
            map = map.child(
                div()
                    .absolute()
                    .left(px(m.x as f32))
                    .top(px(m.y as f32))
                    .w(px((m.w as f32).max(4.0)))
                    .h(px((m.h as f32).max(4.0)))
                    .border_2()
                    .border_color(t.fg)
                    .bg(alpha(t.fg, 0.04))
                    .child(
                        div()
                            .absolute()
                            .left(px(-2.))
                            .bottom_full()
                            .px(px(6.))
                            .py(px(2.))
                            .bg(t.fg)
                            .text_color(t.bg)
                            .font_family(t.font_mono.clone())
                            .text_size(px(10.))
                            .font_weight(FontWeight::MEDIUM)
                            .whitespace_nowrap()
                            .child(SharedString::from(format!("{} · {}%", row.output, zoom_pct.unwrap_or(100)))),
                    ),
            );
        }
        map = map.on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
            let Some(b) = this.map_bounds.get() else { return };
            let pos = ev.position();
            let m = (f32::from(pos.x - b.origin.x) as f64, f32::from(pos.y - b.origin.y) as f64);
            this.fly_to(xf.to_plane(m), None, cx);
        }));
        let info = match c.visible() {
            Some(v) => {
                let (x, y) = v.center();
                format!("view {}, {} · zoom {}%", x.round() as i64, y.round() as i64, zoom_pct.unwrap_or(100))
            }
            None => String::new(),
        };
        div()
            .flex_1()
            .min_w_0()
            .relative()
            .pt(px(geom::MAP_PAD_TOP))
            .px(px(geom::MAP_PAD_X))
            .flex()
            .flex_col()
            .child(map)
            .child(
                div()
                    .mt(px(12.))
                    .flex()
                    .gap(px(18.))
                    .child(sans(info, 11., FontWeight::NORMAL, t.fg_muted, t))
                    .child(div().flex_1())
                    .child(sans(
                        "click the map to fly there · ←↑→↓ pan · ⇧ pans further · + − zoom · double-click a window focuses it · dotted line is your jump trail",
                        11.,
                        FontWeight::NORMAL,
                        t.fg_muted,
                        t,
                    )),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xform_round_trips_and_keeps_aspect() {
        let xf = MapXform::fit(PlaneRect::new(-1000.0, 0.0, 12000.0, 7000.0), 1540.0, 898.0);
        let p = (5000.0, 3000.0);
        let back = xf.to_plane(xf.to_map(p));
        assert!((back.0 - p.0).abs() < 1e-6 && (back.1 - p.1).abs() < 1e-6);
        let r = xf.rect(&PlaneRect::new(0.0, 0.0, 1000.0, 1000.0));
        assert!((r.w - r.h).abs() < 1e-9, "one scale for both axes");
        let all = xf.rect(&PlaneRect::new(-1000.0, 0.0, 12000.0, 7000.0));
        assert!(all.x >= 0.0 && all.y >= 0.0 && all.right() <= 1540.0 + 1e-6 && all.bottom() <= 898.0 + 1e-6);
    }
}
