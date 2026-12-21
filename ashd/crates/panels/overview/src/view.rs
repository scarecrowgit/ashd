//! Layout of the overview page (header, workspace rows, aside) and the bits the canvas map
//! shares (keycaps, labels, window tiles, the plane's dot grid).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, Focusable as _, FontWeight, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Pixels, Render, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window,
    ObjectFit, StyledImage as _, canvas, div, fill, img, point, px, size,
};
use ashd_niri::PlaneRect;
use ashd_ui::{Icon, Theme, alpha, hover_wash, icon, theme};

use crate::{
    OverviewPanel, Page, geom,
    map::MapXform,
    model::{self, Mode, ModeFilter, Row},
    thumb,
};

// ── small pieces ──────────────────────────────────────────────────────────────

/// The board's 16 px keycap (mono 9.5, `line` border, 2 px bottom).
pub(crate) fn kc(text: impl Into<SharedString>, t: &Theme) -> Div {
    div()
        .h(px(16.))
        .min_w(px(16.))
        .px(px(4.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .border_1()
        .border_b_2()
        .border_color(t.line)
        .rounded(t.radius_control)
        .font_family(t.font_mono.clone())
        .text_size(px(9.5))
        .text_color(t.fg_muted)
        .child(text.into())
}

pub(crate) fn mono(text: impl Into<SharedString>, size_px: f32, color: Hsla, t: &Theme) -> Div {
    div().font_family(t.font_mono.clone()).text_size(px(size_px)).line_height(px(size_px * 1.35)).text_color(color).child(text.into())
}

pub(crate) fn sans(text: impl Into<SharedString>, size_px: f32, weight: FontWeight, color: Hsla, t: &Theme) -> Div {
    div()
        .font_family(t.font_sans.clone())
        .text_size(px(size_px))
        .line_height(px(size_px * 1.35))
        .font_weight(weight)
        .text_color(color)
        .child(text.into())
}

/// Section caption (mono 9.5, label caps per theme, `fg-muted`).
pub(crate) fn caps(text: &str, t: &Theme) -> Div {
    mono(t.label_text(&text.to_uppercase()), 9.5, t.fg_muted, t).flex_none()
}

/// A bordered ghost button (h 32): `[icon] label [keys…]`.
pub(crate) fn ghost(id: impl Into<gpui::ElementId>, t: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(geom::ACTION_H))
        .px(px(10.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .border_1()
        .border_color(t.line)
        .rounded(t.radius_control)
        .cursor_pointer()
        .font_family(t.font_sans.clone())
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.fg)
        .child(hover_wash(t.surface_2, Some(t.line), t.radius_control))
}

/// A segmented filter (`all outputs | DP-1 | …`): accent fill on the active item.
pub(crate) fn seg(id: &'static str, items: Vec<(String, bool)>, t: &Theme, on: impl Fn(usize, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let on = std::rc::Rc::new(on);
    div()
        .id(id)
        .flex()
        .flex_none()
        .gap(px(2.))
        .p(px(2.))
        .border_1()
        .border_color(t.line)
        .rounded(t.radius_control)
        .children(items.into_iter().enumerate().map(|(i, (label, active))| {
            let on = on.clone();
            div()
                .id(i)
                .h(px(26.))
                .px(px(10.))
                .flex()
                .items_center()
                .cursor_pointer()
                .rounded(t.radius_control)
                .font_family(t.font_sans.clone())
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .when(active, |d| d.bg(t.accent).text_color(t.on_accent))
                .when(!active, |d| d.text_color(t.fg_muted).child(hover_wash(t.surface_2, None, t.radius_control)))
                .child(label)
                .on_click(move |_, window, cx| on(i, window, cx))
        }))
}

/// The plane's dot grid (`line` dots every `step` px), painted.
pub(crate) fn dots(step: f32, color: Hsla) -> impl IntoElement {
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
pub(crate) struct TileLook {
    pub selected: bool,
    pub focused: bool,
    pub dim: f32,
    pub badge_glyph: Icon,
}

/// A window tile: schematic thumbnail, app badge, title on hover / when selected. A click
/// focuses the window (and closes the overview); the right button selects it.
pub(crate) fn tile(
    panel: &OverviewPanel,
    id: u64,
    r: PlaneRect,
    look: TileLook,
    cx: &mut Context<OverviewPanel>,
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
    let show_badge = th >= badge + 8.0 && tw >= badge + 8.0;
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
        .opacity(look.dim)
        .overflow_hidden()
        .cursor_pointer()
        .child(match panel.shots.image(id) {
            Some(i) => img(i).size_full().object_fit(ObjectFit::Cover).into_any_element(),
            None => thumb::thumbnail(w.kind, id, (tw - 2.0 * bw).max(0.0), (th - 2.0 * bw).max(0.0), cx).into_any_element(),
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
                    .child(icon(look.badge_glyph, (badge - 6.0).clamp(10.0, 15.0)).text_color(gc)),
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
        // A click (or a tap) goes to the window; the right button only selects it, for the
        // aside's actions.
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
pub(crate) fn out_size(panel: &OverviewPanel, cx: &App) -> (f32, f32) {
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

// ── the page ──────────────────────────────────────────────────────────────────

impl Render for OverviewPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.take_pending_focus(window, cx);
        let t = theme(cx).clone();
        let body = match self.page {
            Page::Overview => self.overview_page(&t, cx),
            Page::Map => self.map_page(&t, cx),
        };
        div()
            .id("overview")
            .size_full()
            .relative()
            .occlude()
            .track_focus(&self.focus)
            .key_context("Overview")
            .on_action(cx.listener(Self::on_back))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                // a click on the board (not the field) gives the keys back to the board
                if !this.input.read(cx).is_focused(window) {
                    this.focus.focus(window, cx);
                }
            }))
            .bg(alpha(t.bg, 0.97))
            .font_family(t.font_sans.clone())
            .text_color(t.fg)
            .child(body)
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

impl OverviewPanel {
    fn overview_page(&mut self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (out_w, _) = out_size(self, cx);
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .child(self.header(t, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.rows(t, out_w, cx))
                    .child(self.aside(t, cx)),
            )
            .into_any_element()
    }

    fn header(&mut self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let q = self.q();
        let info = if q.is_empty() { "type to find a window".to_string() } else { self.model.results_info(&q) };
        let search = div()
            .id("ov-search")
            .w(px(geom::SEARCH_W))
            .h(px(geom::SEARCH_H))
            .ml(px(14.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .border_1()
            .border_color(t.accent)
            .rounded(t.radius_control)
            .bg(t.bg)
            .font_family(t.font_sans.clone())
            .text_size(px(13.))
            .text_color(t.fg)
            .child(icon(Icon::Search, 14.).text_color(t.fg_muted))
            .child(div().flex_1().min_w_0().flex().child(self.input.clone()))
            .child(mono(info, 10.5, t.fg_muted, t).flex_none().whitespace_nowrap())
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.input.read(cx).focus_handle(cx).focus(window, cx);
            }));

        let mut outs = vec![("all outputs".to_string(), self.out_filter.is_none())];
        let names: Vec<String> = self.model.outputs.iter().map(|o| o.name.clone()).collect();
        outs.extend(names.iter().map(|n| (n.clone(), self.out_filter.as_deref() == Some(n.as_str()))));
        let this = cx.entity().downgrade();
        let outs_seg = seg("ov-outs", outs, t, move |i, _, cx| {
            let pick = if i == 0 { None } else { names.get(i - 1).cloned() };
            this.update(cx, |p, cx| {
                p.out_filter = pick;
                cx.notify();
            })
            .ok();
        });
        let modes = ModeFilter::ALL.iter().map(|m| (m.label().to_string(), *m == self.mode_filter)).collect();
        let this = cx.entity().downgrade();
        let modes_seg = seg("ov-modes", modes, t, move |i, _, cx| {
            this.update(cx, |p, cx| {
                p.mode_filter = ModeFilter::ALL[i];
                cx.notify();
            })
            .ok();
        });
        let has_canvas = self.model.rows.iter().any(|r| r.canvas.is_some());
        div()
            .h(px(geom::HEADER_H))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(geom::PAD_X))
            .border_b_1()
            .border_color(t.line)
            .child(sans("Overview", 14., FontWeight::SEMIBOLD, t.fg, t))
            .child(search)
            .child(div().flex_1())
            .when(self.model.outputs.len() > 1, |d| d.child(outs_seg))
            .child(modes_seg)
            .when(has_canvas, |d| {
                d.child(
                    ghost("ov-to-map", t)
                        .child(icon(Icon::Canvas, 14.).text_color(t.fg))
                        .child("canvas map")
                        .child(kc("Tab", t))
                        .on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Map, cx))),
                )
            })
    }

    fn rows(&mut self, t: &Theme, out_w: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let q = self.q();
        // px per logical px: the widest output's width maps to STRIP_W
        let widest = self.model.outputs.iter().map(|o| o.width).fold(0.0, f64::max);
        let scale = geom::STRIP_W as f64 / if widest > 0.0 { widest } else { 2560.0 };
        let avail = (out_w - geom::ASIDE_W - geom::PAD_X * 2.0 - geom::LABEL_W - geom::ROW_GAP * 2.0 - 90.0).max(geom::STRIP_W);
        let mut list = div().id("ov-rows").flex_1().min_w_0().overflow_y_scroll().px(px(geom::PAD_X)).pt(px(4.)).pb(px(20.)).flex().flex_col();
        let rows: Vec<Row> = self.visible_rows().into_iter().cloned().collect();
        let mut current: Option<String> = None;
        for row in rows {
            if current.as_deref() != Some(row.output.as_str()) {
                current = Some(row.output.clone());
                let title = self.model.output(&row.output).map(|o| o.title()).unwrap_or_else(|| row.output.clone());
                list = list.child(
                    div()
                        .h(px(geom::OUTPUT_HEAD_H))
                        .mt(px(4.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(10.))
                        .child(mono(t.label_text(&title.to_uppercase()), 9.5, t.fg, t))
                        .child(div().flex_1().h(px(1.)).bg(t.line)),
                );
            }
            list = list.child(self.row(&row, &q, scale, avail, t, cx));
        }
        list
    }

    fn row(&mut self, row: &Row, q: &str, scale: f64, avail: f32, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let dim = if !q.is_empty() && row.mode != Mode::Empty && !self.model.row_hit(row, q) { 0.35 } else { 1.0 };
        let group: SharedString = format!("ov-row-{}", row.ws).into();
        let ws = row.ws;
        let count = match row.mode {
            Mode::Empty => "drop here · Shift+↓".to_string(),
            _ => {
                let mut s = format!("{} window{}", row.order.len(), if row.order.len() == 1 { "" } else { "s" });
                if let Some(st) = &row.strip {
                    s.push_str(&format!(" · {} column{}", st.columns.len(), if st.columns.len() == 1 { "" } else { "s" }));
                }
                s
            }
        };
        let mode = if row.fullscreen { "fullscreen" } else { row.mode.word() };
        let bar = if row.focused {
            t.accent
        } else if row.active {
            t.line
        } else {
            gpui::transparent_black()
        };
        let label = div()
            .id(("ov-row-label", ws))
            .w(px(geom::LABEL_W))
            .flex_none()
            .pl(px(10.))
            .border_l_2()
            .border_color(bar)
            .flex()
            .flex_col()
            .gap(px(3.))
            .cursor_pointer()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(8.))
                    .child(mono(row.num(), 15., t.fg, t).font_weight(FontWeight::MEDIUM))
                    .child(sans(row.display_name(), 13., FontWeight::MEDIUM, if row.mode == Mode::Empty { t.fg_muted } else { t.fg }, t).truncate()),
            )
            .when(!mode.is_empty(), |d| d.child(mono(mode, 10.5, t.fg_muted, t)))
            .child(mono(count, 10.5, t.fg_muted, t))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(first) = this.model.row(ws).and_then(|r| r.order.first().copied()) {
                    this.select(first, cx);
                }
            }));

        let content: AnyElement = match row.mode {
            Mode::Scroll => self.strip(row, q, scale, avail, t, cx),
            Mode::Canvas => self.canvas_row(row, q, t, cx),
            Mode::Empty => div()
                .w(px(geom::EMPTY_W))
                .h(px(geom::EMPTY_H))
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_dashed()
                .border_color(t.line)
                .rounded(t.radius_control)
                .child(sans(if row.last { "empty · niri keeps one at the end" } else { "empty" }, 11., FontWeight::NORMAL, t.fg_muted, t))
                .into_any_element(),
        };
        let sel_ws = self.sel.and_then(|id| self.model.wins.get(&id)).map(|w| w.ws);
        let can_move = sel_ws.is_some_and(|s| s != ws) && !row.fullscreen;
        div()
            .id(("ov-row", ws))
            .group(group.clone())
            .flex()
            .flex_none()
            .items_start()
            .gap(px(geom::ROW_GAP))
            .py(px(geom::ROW_PAD_Y))
            .border_t_1()
            .border_color(t.line)
            .opacity(dim)
            .child(label)
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(8.)).child(content))
            .when(can_move, |d| {
                d.child(
                    div()
                        .id(("ov-move-here", ws))
                        .h(px(22.))
                        .px(px(8.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .border_1()
                        .border_color(t.line)
                        .rounded(t.radius_control)
                        .cursor_pointer()
                        .font_family(t.font_sans.clone())
                        .text_size(px(10.5))
                        .text_color(t.fg_muted)
                        .whitespace_nowrap()
                        .opacity(0.0)
                        .group_hover(group, |s| s.opacity(1.0))
                        .child("move here")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(id) = this.sel {
                                this.move_to(id, ws, cx);
                            }
                        })),
                )
            })
            .into_any_element()
    }

    /// A scroll workspace: its column strip, the bracket for what the output shows and the
    /// parts off screen shaded. Wider than the column: shifted to keep the bracket in sight.
    fn strip(&mut self, row: &Row, q: &str, scale: f64, avail: f32, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(s) = &row.strip else { return div().into_any_element() };
        let h = geom::STRIP_H as f64;
        let gap = geom::TILE_GAP as f64;
        let (vx, vw) = s.view.map_or((0.0, 0.0), |(o, w)| (o * scale, w * scale));
        let full = (s.total * scale).max(vx + vw).max(if vw > 0.0 { vw } else { geom::STRIP_W as f64 });
        let width = (full as f32).min(avail);
        let shift = if (full as f32) > avail { ((vx + vw / 2.0) as f32 - avail / 2.0).clamp(0.0, full as f32 - avail) } else { 0.0 };
        let mut inner = div().absolute().top_0().left(px(-shift)).w(px(full as f32)).h(px(geom::STRIP_H));
        for c in &s.columns {
            let n = c.windows.len().max(1) as f64;
            let hh = (h - (n - 1.0) * gap) / n;
            for (ri, id) in c.windows.iter().enumerate() {
                let r = PlaneRect::new(c.x * scale, ri as f64 * (hh + gap), (c.width * scale - gap).max(4.0), hh);
                let look = self.look(*id, q, cx);
                inner = inner.child(tile(self, *id, r, look, cx));
            }
        }
        // floating windows: small tiles stacked after the strip
        for (i, id) in s.floating.iter().enumerate() {
            let r = PlaneRect::new(s.total * scale + gap + i as f64 * 34.0, h - 30.0, 30.0, 30.0);
            let look = self.look(*id, q, cx);
            inner = inner.child(tile(self, *id, r, look, cx));
        }
        if vw > 0.0 {
            let shade = alpha(t.bg, 0.5);
            inner = inner
                .child(div().absolute().top_0().left_0().w(px(vx.max(0.0) as f32)).h(px(geom::STRIP_H)).bg(shade))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left(px((vx + vw) as f32))
                        .w(px((full - vx - vw).max(0.0) as f32))
                        .h(px(geom::STRIP_H))
                        .bg(shade),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(vx as f32))
                        .top(px(-geom::BRACKET_OVER))
                        .w(px(vw as f32))
                        .h(px(geom::STRIP_H + 2.0 * geom::BRACKET_OVER))
                        .border_l_2()
                        .border_r_2()
                        .border_color(t.fg)
                        .child(
                            div().absolute().inset_0().border_t_1().border_b_1().border_dashed().border_color(alpha(t.fg, 0.55)),
                        ),
                );
        }
        div()
            .relative()
            .w(px(width))
            .h(px(geom::STRIP_H + 2.0 * geom::BRACKET_OVER))
            .overflow_hidden()
            .child(div().absolute().top(px(geom::BRACKET_OVER)).left_0().size_full().child(inner))
            .into_any_element()
    }

    pub(crate) fn look(&self, id: u64, q: &str, cx: &App) -> TileLook {
        let w = self.model.wins.get(&id);
        TileLook {
            selected: self.sel == Some(id),
            focused: w.is_some_and(|w| w.focused),
            dim: if !q.is_empty() && !self.model.hit(id, q) { 0.22 } else { 1.0 },
            badge_glyph: self.glyph(w.map_or("", |w| w.app_id.as_str()), cx),
        }
    }

    /// A canvas workspace: minimap (click: the canvas map) and a card per group.
    fn canvas_row(&mut self, row: &Row, q: &str, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(c) = &row.canvas else { return div().into_any_element() };
        let bounds = c.bounds().unwrap_or(PlaneRect::new(0.0, 0.0, 1920.0, 1080.0));
        let mh = geom::MINI_H;
        let mw = (mh * (bounds.w / bounds.h.max(1.0)) as f32).clamp(geom::MINI_W_MIN, geom::MINI_W_MAX);
        let xf = MapXform::fit(bounds, mw as f64, mh as f64);
        let rect = |r: PlaneRect| {
            let m = xf.rect(&r);
            div().absolute().left(px(m.x as f32)).top(px(m.y as f32)).w(px((m.w as f32).max(2.0))).h(px((m.h as f32).max(2.0)))
        };
        let mut mini = div()
            .id(("ov-mini", row.ws))
            .relative()
            .flex_none()
            .w(px(mw))
            .h(px(mh))
            .border_1()
            .border_color(t.line)
            .bg(t.bg)
            .overflow_hidden()
            .cursor_pointer()
            .child(dots(geom::DOT_STEP_MINI, t.line));
        for g in &c.groups {
            mini = mini.child(
                rect(g.rect).border_1().border_dashed().border_color(t.line).child(
                    div().absolute().left(px(3.)).top(px(2.)).child(mono(g.name.clone(), 8.5, t.fg_muted, t).whitespace_nowrap()),
                ),
            );
        }
        for (id, r) in &c.windows {
            let on = self.sel == Some(*id);
            let m = xf.rect(r);
            let gs = ((m.w.min(m.h) as f32) - 6.0).clamp(6.0, 12.0);
            let dim = if !q.is_empty() && !self.model.hit(*id, q) { 0.2 } else { 1.0 };
            let glyph = self.glyph(self.model.wins.get(id).map_or("", |w| w.app_id.as_str()), cx);
            mini = mini.child(
                rect(*r)
                    .bg(if on { t.accent } else { t.surface_2 })
                    .border_1()
                    .border_color(if on { t.accent } else { t.fg_muted })
                    .opacity(dim)
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(m.w > 10.0 && m.h > 10.0, |d| d.child(icon(glyph, gs).text_color(if on { t.on_accent } else { t.fg_muted }))),
            );
        }
        if let Some(v) = c.visible() {
            mini = mini.child(rect(v).border(px(1.5)).border_color(t.fg).bg(alpha(t.fg, 0.06)));
        }
        let zoom = c.view.as_ref().map(|v| format!("{}%", (v.target_zoom * 100.0).round() as i64)).unwrap_or_default();
        mini = mini
            .child(div().absolute().right(px(4.)).bottom(px(3.)).child(mono(zoom, 9., t.fg_muted, t)))
            .on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Map, cx)));

        let visible = c.visible();
        let ws = row.ws;
        let mut cards = div().flex().flex_wrap().gap(px(8.)).w(px(geom::GROUP_CARD_W * 2.0 + 8.0)).flex_none();
        for (gi, g) in c.groups.iter().enumerate() {
            let center = g.rect.center();
            let (in_view, here) = match &visible {
                Some(v) => match model::bearing(center, v) {
                    (None, _) => (true, "in view".to_string()),
                    (Some(a), d) => (false, format!("{a} {}", model::fmt_distance(d))),
                },
                None => (false, String::new()),
            };
            let dim = if !q.is_empty() && !g.windows.iter().any(|id| self.model.hit(*id, q)) { 0.35 } else { 1.0 };
            let glyphs: Vec<Icon> = g
                .windows
                .iter()
                .take(4)
                .map(|id| self.glyph(self.model.wins.get(id).map_or("", |w| w.app_id.as_str()), cx))
                .collect();
            let n = g.windows.len();
            let rect_g = g.rect;
            cards = cards.child(
                div()
                    .id(("ov-group", (ws << 8) | gi as u64))
                    .w(px(geom::GROUP_CARD_W))
                    .h(px(geom::GROUP_CARD_H))
                    .px(px(10.))
                    .py(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .border_1()
                    .border_color(if in_view { t.accent } else { t.line })
                    .rounded(t.radius_control)
                    .bg(t.surface)
                    .opacity(dim)
                    .cursor_pointer()
                    .text_color(t.fg_muted)
                    .child(hover_wash(t.surface_2, None, t.radius_control))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_baseline()
                            .child(sans(g.name.clone(), 12.5, FontWeight::MEDIUM, t.fg, t).truncate())
                            .child(mono(here, 10.5, t.fg_muted, t)),
                    )
                    .child(div().flex().gap(px(6.)).children(glyphs.into_iter().map(|g| icon(g, 15.).text_color(t.fg_muted))))
                    .child(mono(format!("{n} window{} · fly ⏎", if n == 1 { "" } else { "s" }), 10.5, t.fg_muted, t))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.fly_fit_on(ws, rect_g, 1.12, cx);
                        this.ctx.shell.close_modal(cx);
                    })),
            );
        }
        div().flex().gap(px(14.)).items_start().child(mini).child(cards).into_any_element()
    }

    // ── aside ─────────────────────────────────────────────────────────────────

    fn aside(&mut self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let q = self.q();
        let mut aside = div().w(px(geom::ASIDE_W)).flex_none().border_l_1().border_color(t.line).flex().flex_col().min_h_0();
        if !q.is_empty() {
            let results = self.model.results(&q);
            let mut list = div()
                .id("ov-results")
                .px(px(18.))
                .pt(px(16.))
                .pb(px(8.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .max_h(px(geom::RESULTS_MAX_H))
                .overflow_y_scroll()
                .child(caps("results · ⏎ focuses", t).mb(px(4.)));
            if results.is_empty() {
                list = list.child(sans("no window matches", 12., FontWeight::NORMAL, t.fg_muted, t));
            }
            for id in results {
                let Some(w) = self.model.wins.get(&id) else { continue };
                let on = self.sel == Some(id);
                let ws_label = self.model.row_of(id).map(|r| r.label()).unwrap_or_default();
                let glyph = self.glyph(&w.app_id, cx);
                list = list.child(
                    div()
                        .id(("ov-result", id))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(10.))
                        .px(px(8.))
                        .py(px(7.))
                        .border_l_2()
                        .border_color(if on { t.accent } else { gpui::transparent_black() })
                        .when(on, |d| d.bg(t.surface_2))
                        .cursor_pointer()
                        .child(icon(glyph, 16.).text_color(t.fg))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .min_w_0()
                                .flex_1()
                                .child(mono(w.label().to_string(), 12., t.fg, t).truncate())
                                .child(mono(format!("{ws_label} · {}", self.model.result_where(id)), 10.5, t.fg_muted, t).truncate()),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.focus_window(id, cx)))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| this.select(id, cx))),
                );
            }
            aside = aside.child(list);
        }
        aside = aside.child(self.detail(t, cx));
        aside.child(div().flex_1()).child(legend(t))
    }

    fn detail(&mut self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let section = div().p(px(18.)).flex().flex_col().gap(px(14.)).border_t_1().border_color(t.line);
        let Some(id) = self.sel.filter(|id| self.model.wins.contains_key(id)) else {
            return section.child(sans("no windows open", 12.5, FontWeight::NORMAL, t.fg_muted, t));
        };
        let w = self.model.wins[&id].clone();
        let row = self.model.row_of(id).cloned();
        let glyph = self.glyph(&w.app_id, cx);
        let mut sub = format!("{} · {}", w.app, w.app_id);
        if let Some(pid) = w.pid {
            sub.push_str(&format!(" · pid {pid}"));
        }
        let (vis, vis_ok) = self.model.visible_text(id);
        let field = |k: &str, v: String, c: Hsla| {
            div()
                .flex()
                .child(mono(k.to_string(), 12., t.fg_muted, t).w(px(geom::DETAIL_LABEL_W)).flex_none())
                .child(mono(v, 12., c, t).flex_1().min_w_0().truncate())
        };
        let other = row.as_ref().and_then(|r| self.model.other_output(&r.output)).map(|o| o.name.clone());
        let can_up = self.model.neighbour_ws(id, -1).is_some();
        let can_down = self.model.neighbour_ws(id, 1).is_some();
        let action = |id_: &'static str, text: String, keys: &[&str], color: Hsla| {
            let mut b = ghost(id_, t).text_color(color).child(div().flex_1().child(text));
            for k in keys {
                b = b.child(kc(k.to_string(), t));
            }
            b
        };
        let focus_btn = div()
            .id("ov-act-focus")
            .h(px(geom::ACTION_H))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .bg(t.accent)
            .border_1()
            .border_color(t.accent)
            .rounded(t.radius_control)
            .cursor_pointer()
            .font_family(t.font_sans.clone())
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.on_accent)
            .child(hover_wash(t.accent_hover(), Some(t.accent_pressed()), t.radius_control))
            .child(div().flex_1().child("Focus window"))
            .child(kc("⏎", t).border_color(alpha(t.on_accent, 0.35)).text_color(t.on_accent))
            .on_click(cx.listener(move |this, _, _, cx| this.focus_window(id, cx)));
        let mut buttons = div().flex().flex_col().gap(px(6.)).child(focus_btn);
        if can_up {
            buttons = buttons.child(action("ov-act-up", "Move to workspace above".into(), &["⇧", "↑"], t.fg).on_click(cx.listener(|this, _, _, cx| this.move_vertical(-1, cx))));
        }
        if can_down {
            buttons = buttons.child(action("ov-act-down", "Move to workspace below".into(), &["⇧", "↓"], t.fg).on_click(cx.listener(|this, _, _, cx| this.move_vertical(1, cx))));
        }
        if let Some(o) = other {
            buttons = buttons.child(action("ov-act-other", format!("Move to {o}"), &["o"], t.fg).on_click(cx.listener(|this, _, _, cx| this.move_other_output(cx))));
        }
        buttons = buttons.child(action("ov-act-close", "Close".into(), &["x"], t.err).on_click(cx.listener(|this, _, _, cx| this.close_window(cx))));

        let targets: Vec<Row> = self.model.rows.iter().filter(|r| Some(r.ws) != row.as_ref().map(|r| r.ws) && !r.fullscreen).cloned().collect();
        let chips = div().flex().flex_wrap().gap(px(4.)).children(targets.into_iter().map(|r| {
            let ws = r.ws;
            let name = match r.mode {
                Mode::Empty => "new".to_string(),
                _ => r.display_name(),
            };
            div()
                .id(("ov-send", ws))
                .h(px(26.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(4.))
                .border_1()
                .when(r.mode == Mode::Empty, |d| d.border_dashed())
                .border_color(t.line)
                .rounded(t.radius_control)
                .cursor_pointer()
                .child(hover_wash(t.surface_2, None, t.radius_control))
                .child(mono(r.num(), 11., t.fg, t))
                .when(!name.is_empty(), |d| d.child(mono(name, 11., t.fg_muted, t)))
                .when(self.model.outputs.len() > 1, |d| d.child(mono(r.output.clone(), 9.5, t.fg_muted, t)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(id) = this.sel {
                        this.move_to(id, ws, cx);
                    }
                }))
        }));

        section
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .size(px(geom::DETAIL_GLYPH))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .border_1()
                            .border_color(t.line)
                            .rounded(t.radius_control)
                            .child(icon(glyph, 22.).text_color(t.accent)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .min_w_0()
                            .child(sans(w.label().to_string(), 15., FontWeight::MEDIUM, t.fg, t).truncate())
                            .child(mono(sub, 11., t.fg_muted, t).truncate()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(field("workspace", row.as_ref().map(|r| r.label()).unwrap_or_default(), t.fg))
                    .child(field("output", row.as_ref().map(|r| r.output.clone()).unwrap_or_default(), t.fg))
                    .child(field("where", self.model.where_text(id), t.fg))
                    .child(field("size", self.model.size_text(id, f64::from(ashd_tokens::render::niri_gaps(ashd_tokens::tokens(ashd_ui::current_theme_name(cx))))), t.fg))
                    .child(field("visible", vis, if vis_ok { t.ok } else { t.fg_muted }))
                    .child(field("state", self.model.state_text(id), t.accent)),
            )
            .child(buttons)
            .child(div().flex().flex_col().gap(px(6.)).child(caps("or send to", t)).child(chips))
    }
}

/// The key legend at the bottom of the aside.
fn legend(t: &Theme) -> Div {
    let line = |keys: &[&str], text: &str| {
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(div().w(px(70.)).flex().gap(px(3.)).children(keys.iter().map(|k| kc(k.to_string(), t))))
            .child(sans(text.to_string(), 11., FontWeight::NORMAL, t.fg_muted, t))
    };
    div()
        .px(px(18.))
        .py(px(14.))
        .border_t_1()
        .border_color(t.line)
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(line(&["←", "→"], "windows in the workspace"))
        .child(line(&["↑", "↓"], "workspaces"))
        .child(line(&["⇧", "←→"], "move column"))
        .child(line(&["1–9"], "jump to workspace · ⇧ sends"))
        .child(line(&["a–z"], "typing searches"))
        .child(line(&["click"], "focuses · right-click selects"))
}
