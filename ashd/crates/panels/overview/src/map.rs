//! The page of the canvas map (board CanvasMap): the whole plane of one canvas workspace on dots,
//! with the frames of its groups, its windows as tiles, what the output shows now and the jump
//! trail; the search line over it, the saved views on the right, the key hints under it. All in
//! output-local px: the page covers the main area, the rail and the bar stay in sight.

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    PathBuilder, Pixels, Render, StatefulInteractiveElement as _, Styled as _, Window, canvas, div, fill, point,
    prelude::FluentBuilder as _, px, size,
};
use ashd_niri::{PlaneRect, canvas::target_center};
use ashd_panel_canvas_hud::common;
use ashd_shell_core::hit_area;
use ashd_ui::{
    Icon, hover_wash, hovered, icon,
    kit::{self, KeyTone},
    lit,
    metrics::radius,
    mix, row_tick, theme,
};

use crate::{
    CanvasMapPanel, geom, glyph, labels,
    model::{CanvasRow, Group, Row},
    out_size, search,
    view::{ask, hints},
};

/// Plane → output transform: `map = (plane - origin) * scale + shift`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapXform {
    pub origin: (f64, f64),
    pub scale: f64,
    pub shift: (f64, f64),
}

impl MapXform {
    /// Fit `bounds` into the rect `into`, keeping the aspect, centred, no larger than `max`.
    pub fn fit(bounds: PlaneRect, into: PlaneRect, max: f64) -> Self {
        let scale = (into.w / bounds.w.max(1.0)).min(into.h / bounds.h.max(1.0)).min(max);
        let shift = (into.x + (into.w - bounds.w * scale) / 2.0, into.y + (into.h - bounds.h * scale) / 2.0);
        Self { origin: (bounds.x, bounds.y), scale, shift }
    }

    pub fn to_map(&self, p: (f64, f64)) -> (f64, f64) {
        ((p.0 - self.origin.0) * self.scale + self.shift.0, (p.1 - self.origin.1) * self.scale + self.shift.1)
    }

    pub fn to_plane(&self, m: (f64, f64)) -> (f64, f64) {
        ((m.0 - self.shift.0) / self.scale + self.origin.0, (m.1 - self.shift.1) / self.scale + self.origin.1)
    }

    /// `r` on the output, on whole pixels: a hairline between two of them is two dim ones.
    pub fn rect(&self, r: &PlaneRect) -> PlaneRect {
        let (x, y) = self.to_map((r.x, r.y));
        let (right, bottom) = self.to_map((r.right(), r.bottom()));
        PlaneRect::new(x.round(), y.round(), (right.round() - x.round()).max(2.0), (bottom.round() - y.round()).max(2.0))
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

/// The room for the plane on an output of `w × h` with a bar `bar_h` high.
fn plane(w: f32, h: f32, bar_h: f32) -> PlaneRect {
    let right = geom::views_left(w) - geom::PLANE_GAP;
    let bottom = h - bar_h - geom::PLANE_BOTTOM;
    PlaneRect::new(
        geom::ASK_LEFT as f64,
        geom::PLANE_TOP as f64,
        (right - geom::ASK_LEFT).max(200.0) as f64,
        (bottom - geom::PLANE_TOP).max(150.0) as f64,
    )
}

/// Where canvas `c` stands in `plane`: the frames and names of the groups fit in as well.
fn transform(c: &CanvasRow, trail: &[(f64, f64)], plane: PlaneRect) -> MapXform {
    let pad = geom::GROUP_PAD as f64;
    let top = pad + geom::GROUP_NAME_UP as f64;
    let into = PlaneRect::new(plane.x + pad, plane.y + top, plane.w - 2.0 * pad, plane.h - top - pad);
    let max = c.visible().map_or(1.0, |v| plane.w * geom::VIEW_SHARE as f64 / v.w.max(1.0));
    MapXform::fit(map_bounds(c, trail), into, max)
}

/// The dots of the plane over the whole main area; the grid starts at the output's corner.
fn dots(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b: Bounds<Pixels>, _, window: &mut Window, _| {
            let (left, top): (f32, f32) = (b.origin.x.into(), b.origin.y.into());
            let (right, bottom): (f32, f32) = (b.right().into(), b.bottom().into());
            let first = |from: f32| ((from / geom::DOT_STEP).ceil() + 0.5) * geom::DOT_STEP - geom::DOT / 2.0;
            let mut y = first(top);
            while y < bottom {
                let mut x = first(left);
                while x < right {
                    let dot = Bounds { origin: point(px(x), px(y)), size: size(px(geom::DOT), px(geom::DOT)) };
                    window.paint_quad(fill(dot, color).corner_radii(px(geom::DOT / 2.0)));
                    x += geom::DOT_STEP;
                }
                y += geom::DOT_STEP;
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// An absolute box at `r`.
fn at(r: PlaneRect) -> Div {
    div().absolute().left(px(r.x as f32)).top(px(r.y as f32)).w(px(r.w as f32)).h(px(r.h as f32))
}

fn percent(zoom: f64) -> String {
    format!("{}%", (zoom * 100.0).round() as i64)
}

/// "G Group" of the board is not here: there is no such function.
const KEYS: [(&[&str], &str); 5] =
    [(&["Enter"], "Go there"), (&["0"], "Fit everything"), (&["P"], "Pin to the screen"), (&["Tab"], "All windows"), (&["Esc"], "Back")];

impl Render for CanvasMapPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl CanvasMapPanel {
    pub(crate) fn render_lumen(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let (w, h) = out_size(&self.ctx, cx);
        let area = common::main_area(size(px(w), px(h)), &t, false);
        let bar_h = f32::from(t.bar_h);
        let plane = plane(w, h, bar_h);
        let row = self.row().cloned();
        let shown = row.as_ref().and_then(|r| r.canvas.as_ref().map(|c| (r, c)));
        let trail = row.as_ref().map(|r| self.trail(r.ws)).unwrap_or_default();
        let xf = shown.map(|(_, c)| transform(c, &trail, plane));

        // #1E1E1E on the board: a little under a hairline
        let ground = div()
            .id("map-ground")
            .w(area.size.width)
            .h(area.size.height)
            .relative()
            .bg(t.bg)
            .occlude()
            .child(dots(mix(t.bg, t.line, 0.83)))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                let p = ev.position();
                let p = (f64::from(f32::from(p.x)), f64::from(f32::from(p.y)));
                if let Some(xf) = xf.filter(|_| plane.contains(p)) {
                    this.fly_to(xf.to_plane(p), None, cx);
                }
            }));
        let found = self.searching().then_some(self.matches.len());
        let count = match shown {
            Some((_, c)) => search::count(c.windows.len(), found),
            None if self.here_is_empty => search::count(0, None),
            None => search::count_off_canvas(self.model.wins.len()),
        };
        let line = ask(self.query.text(), count, w - geom::ASK_LEFT - geom::ASK_RIGHT, cx).occlude();
        let keys = if shown.is_some() { &KEYS[..] } else { &KEYS[3..] };
        let root = div()
            .id("canvas-map")
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .font_family(t.font_sans.clone())
            .text_color(t.fg)
            // everything else stands inside this one's bounds
            .child(div().absolute().left(area.origin.x).top(area.origin.y).child(hit_area(ground)));
        let root = match (shown, xf) {
            (Some((row, c)), Some(xf)) => {
                let (under, over) = self.frames(c, &xf, &plane, cx);
                root.children(under)
                    .child(self.trail_line(&trail, &xf, cx))
                    .children(self.tiles(c, &xf, cx))
                    .children(over)
                    .child(self.views(row, c, w, cx))
            }
            _ => root.child(
                div()
                    .absolute()
                    .left(area.origin.x)
                    .top(area.origin.y)
                    .w(area.size.width)
                    .h(area.size.height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(self.nothing(cx)),
            ),
        };
        root.child(div().absolute().left(px(geom::ASK_LEFT)).top(px(geom::ASK_TOP)).child(line)).child(hints(keys, &self.aside, h, cx)).children(
            self.toast.clone().map(|text| {
                div().absolute().left(px(geom::ASK_LEFT)).bottom(px(bar_h + geom::PLANE_BOTTOM)).child(
                    kit::small(text, cx)
                        .text_color(t.fg)
                        .px(px(16.))
                        .py(px(11.))
                        .bg(t.surface)
                        .border_1()
                        .border_color(t.line_2)
                        .rounded(px(radius::popup())),
                )
            }),
        )
    }
}

impl CanvasMapPanel {
    /// Why there is no map.
    fn nothing(&self, cx: &App) -> Div {
        let muted = theme(cx).fg_muted;
        let text = |s: &'static str| kit::body(s, cx).text_color(muted);
        let row = div().flex().items_center().gap(px(8.));
        if self.here_is_empty {
            return row.child(text("Nothing on this canvas"));
        }
        let key = self.binds.read(cx).keys_for("toggle-workspace-mode", false).map(str::to_string);
        row.child(text("No workspace is a canvas."))
            .when_some(key, |d, key| d.child(kit::keycap(key, KeyTone::Subtle, cx)).child(text("turns one into a canvas")))
    }

    /// The last jumps on canvas `ws`.
    pub(crate) fn trail(&self, ws: u64) -> Vec<(f64, f64)> {
        let mine: Vec<_> = self.history.iter().filter(|j| j.ws == ws).map(|j| j.center).collect();
        mine[mine.len().saturating_sub(geom::TRAIL_LEN)..].to_vec()
    }

    fn trail_line(&self, trail: &[(f64, f64)], xf: &MapXform, cx: &App) -> impl IntoElement + use<> {
        let pts: Vec<(f64, f64)> = trail.iter().map(|p| xf.to_map(*p)).collect();
        let color = theme(cx).line_3;
        canvas(
            |_, _, _| {},
            move |_, _, window: &mut Window, _| {
                if pts.len() < 2 {
                    return;
                }
                let mut pb = PathBuilder::stroke(px(1.)).dash_array(&[px(3.), px(4.)]);
                for (i, (x, y)) in pts.iter().enumerate() {
                    let p = point(px(*x as f32), px(*y as f32));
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
        .size_full()
    }

    /// Frames and names of the regions and of the clusters of two windows and more, then the frame of
    /// the view and its label: `(under the tiles, over them)`. Where the texts stand: `labels.rs`. A
    /// click on a name fits the group.
    fn frames(&self, c: &CanvasRow, xf: &MapXform, plane: &PlaneRect, cx: &mut Context<Self>) -> (Vec<AnyElement>, Vec<AnyElement>) {
        let t = theme(cx).clone();
        let shown: Vec<_> = c.groups.iter().filter(|g| g.region || g.windows.len() > 1).collect();
        // a region has the air its owner gave it
        let frame = |g: &Group| if g.region { xf.rect(&g.rect) } else { xf.rect(&g.rect).padded(geom::GROUP_PAD as f64) };
        let named: Vec<_> = shown.iter().map(|g| (frame(g), g.name.as_str())).collect();
        let mut texts: Vec<PlaneRect> = c.windows.iter().filter_map(|(_, r)| labels::tile_text(&xf.rect(r))).collect();
        let places = labels::names(&named, &texts, plane.right());
        texts.extend(places.iter().flatten());

        let under = named.iter().map(|(r, _)| at(*r).border_1().border_color(t.line).rounded(px(radius::control())).into_any_element()).collect();
        let mut over: Vec<AnyElement> = Vec::new();
        if let (Some(view), Some(visible)) = (&c.view, c.visible()) {
            let r = xf.rect(&visible);
            over.push(at(r).border_1().border_color(t.subtle).into_any_element());
            let text = format!("what you see now, {}", percent(view.target_zoom));
            if let Some(place) = labels::view(&r, &text, &texts, plane) {
                over.push(at(place).flex().justify_end().child(kit::num(text, cx).text_color(t.fg_muted)).into_any_element());
            }
        }
        for (i, (g, place)) in shown.iter().zip(places).enumerate() {
            let Some(place) = place else { continue };
            let rect = g.rect;
            let (subtle, fg) = (t.subtle, t.fg);
            let name = kit::clip(kit::label(g.name.clone(), cx)).max_w(px(place.w as f32));
            over.push(
                div()
                    .id(("map-group", i))
                    .absolute()
                    .left(px(place.x as f32))
                    .top(px(place.y as f32))
                    // the frame of the view does not strike a name through
                    .bg(t.bg)
                    .occlude()
                    .cursor_pointer()
                    .child(hovered("name", move |p| name.text_color(mix(subtle, fg, p))))
                    .on_click(cx.listener(move |this, _, _, cx| this.fly_fit(rect, 1.12, cx)))
                    .into_any_element(),
            );
        }
        (under, over)
    }

    /// The windows, the chosen one last: its light falls on the others.
    fn tiles(&self, c: &CanvasRow, xf: &MapXform, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut ids: Vec<&(u64, PlaneRect)> = c.windows.iter().collect();
        ids.sort_by_key(|(id, _)| self.sel == Some(*id));
        ids.into_iter().map(|(id, r)| self.tile(*id, xf.rect(r), c.pinned.contains(id), cx)).collect()
    }

    /// A window: glyph and title at its top. A click chooses it, a double click goes there.
    fn tile(&self, id: u64, r: PlaneRect, pinned: bool, cx: &mut Context<Self>) -> AnyElement {
        let Some(w) = self.model.wins.get(&id) else { return div().into_any_element() };
        let t = theme(cx).clone();
        let dimmed = self.dimmed(id);
        let on = self.sel == Some(id) && !dimmed;
        let ink = if on { t.strong } else { t.fg_muted };
        let (tw, th) = (r.w as f32, r.h as f32);
        let fits = |(min_w, min_h): (f32, f32)| tw >= min_w && th >= min_h;
        let ic = icon(glyph(&self.ctx, &w.app_id, cx), 16.).flex_none().text_color(ink);
        let inside = if fits(geom::TILE_TITLE) {
            let title = kit::clip(kit::small(w.label().to_string(), cx).text_color(ink)).flex_1();
            Some(
                div()
                    .px(px(10.))
                    .py(px(9.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(ic)
                    .child(title),
            )
        } else if fits(geom::TILE_GLYPH) {
            Some(div().size_full().flex().items_center().justify_center().child(ic))
        } else {
            None
        };
        let tile = at(r)
            .id(("map-tile", id))
            .bg(t.surface)
            .border_1()
            .border_color(if on { t.line_3 } else { t.line_2 })
            .when(dimmed, |d| d.opacity(0.3))
            .occlude()
            .cursor_pointer()
            .child(hover_wash(t.surface_2, None, px(0.)))
            .children(inside)
            .when(pinned && fits(geom::TILE_PIN), |d| {
                d.child(icon(Icon::Pin, 12.).absolute().right(px(9.)).bottom(px(9.)).text_color(t.subtle))
            })
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.click_count() >= 2 { this.focus_window(id, cx) } else { this.select(id, cx) }
            }));
        lit(0., tile).key(("map-tile-light", id)).lit(on).into_any_element()
    }

    /// The saved views, "Everything" and "Save this view".
    fn views(&self, row: &Row, c: &CanvasRow, w: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let slots = self.map_key_name().map(|key| self.saved.slots(&key)).unwrap_or_default();
        let saved = slots.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| (i as u8 + 1, s)));
        let mut rows: Vec<AnyElement> = Vec::new();
        for (slot, s) in saved {
            let here = c.view.as_ref().is_some_and(|v| {
                let (x, y) = target_center(v);
                (s.cx - x).abs() < 5.0 && (s.cy - y).abs() < 5.0 && (s.zoom - v.target_zoom).abs() < 0.01
            });
            let group = c.groups.iter().find(|g| g.rect.contains((s.cx, s.cy)));
            let name = group.map_or_else(|| format!("View {slot}"), |g| g.name.clone());
            let el = view_row(slot.to_string(), name, percent(s.zoom), here, cx);
            rows.push(el.on_click(cx.listener(move |this, _, _, cx| this.go_view(slot, cx))).into_any_element());
        }
        let all = view_row("0".into(), "Everything".into(), "fit".into(), false, cx);
        rows.push(all.on_click(cx.listener(|this, _, _, cx| this.fit_all(cx))).into_any_element());
        div()
            .id(("map-views", row.ws))
            .absolute()
            .left(px(geom::views_left(w)))
            .top(px(geom::VIEWS_TOP))
            .w(px(geom::VIEWS_W))
            .occlude()
            .flex()
            .flex_col()
            .child(kit::heading("Views", cx).mb(px(10.)))
            .children(rows)
            .child(
                div().mt(px(14.)).flex().child(
                    // the keyboard stays with the search line
                    kit::link("map-save", "Save this view").focusable(false).on_click(cx.listener(|this, _, _, cx| this.save_next(cx))),
                ),
            )
    }
}

/// A row of the views: the key, the name, what it is.
fn view_row(key: String, name: String, detail: String, here: bool, cx: &App) -> gpui::Stateful<Div> {
    let t = theme(cx);
    let text = kit::clip(kit::body(name, cx)).flex_1();
    div()
        .id(gpui::SharedString::from(format!("map-view-{key}")))
        .relative()
        .h(px(geom::VIEW_ROW_H))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .pt(px(1.))
        .cursor_pointer()
        // plate and tick stand outside the text, which has no padding of its own
        .child(
            hover_wash(t.surface_2, None, px(radius::row()))
                .left(px(-geom::PLATE_OUT))
                .w(px(geom::VIEWS_W + 2.0 * geom::PLATE_OUT))
                .top(px(1.))
                .h(px(geom::VIEW_ROW_H - 1.0)),
        )
        .child(div().absolute().top_0().left_0().right_0().h(px(1.)).bg(t.line))
        .child(kit::keycap(key, KeyTone::Subtle, cx))
        .child(if here { text.font_weight(FontWeight::MEDIUM).text_color(t.strong) } else { text })
        .child(kit::meta(detail, cx).flex_none())
        .child(div().absolute().top_0().h_full().w_0().right(px(-geom::PLATE_OUT)).child(row_tick(here, 20., cx)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::model;

    #[test]
    fn xform_round_trips_and_keeps_aspect() {
        let into = PlaneRect::new(96.0, 112.0, 1272.0, 850.0);
        let xf = MapXform::fit(PlaneRect::new(-1000.0, 0.0, 12000.0, 7000.0), into, 1.0);
        let p = (5000.0, 3000.0);
        let back = xf.to_plane(xf.to_map(p));
        assert!((back.0 - p.0).abs() < 1e-6 && (back.1 - p.1).abs() < 1e-6);
        let r = xf.rect(&PlaneRect::new(0.0, 0.0, 1000.0, 1000.0));
        assert!((r.w - r.h).abs() <= 1.0, "one scale for both axes");
        let all = xf.rect(&PlaneRect::new(-1000.0, 0.0, 12000.0, 7000.0));
        assert!(all.x >= into.x && all.y >= into.y && all.right() <= into.right() && all.bottom() <= into.bottom(), "{all:?}");
    }

    /// Board CanvasMap: the plane stands between the search line, the hints and the views; on the
    /// Surface (1664×1109) too.
    #[test]
    fn the_plane_keeps_clear_of_what_is_around_it() {
        assert_eq!(plane(1920.0, 1080.0, 52.0), PlaneRect::new(96.0, 112.0, 1272.0, 850.0));
        assert_eq!(plane(1664.0, 1109.0, 52.0), PlaneRect::new(96.0, 112.0, 1240.0, 879.0));
        let m = model();
        let c = m.rows.iter().find_map(|r| r.canvas.as_ref()).unwrap();
        let plane = plane(1920.0, 1080.0, 52.0);
        let xf = transform(c, &[], plane);
        for g in &c.groups {
            let r = xf.rect(&g.rect).padded(geom::GROUP_PAD as f64);
            assert!(r.y - geom::GROUP_NAME_UP as f64 >= plane.y - 1.0 && r.x >= plane.x - 1.0 && r.right() <= plane.right() + 1.0, "{r:?}");
        }
    }

    #[test]
    fn one_window_does_not_fill_the_map() {
        let m = model();
        let mut c = m.rows.iter().find_map(|r| r.canvas.clone()).unwrap();
        c.windows.truncate(1);
        c.groups.clear();
        if let Some(v) = &mut c.view {
            v.regions.clear();
        }
        let plane = plane(1920.0, 1080.0, 52.0);
        let view = transform(&c, &[], plane).rect(&c.visible().unwrap());
        assert!((view.w - plane.w / 2.0).abs() <= 1.0, "{view:?}");
    }
}
