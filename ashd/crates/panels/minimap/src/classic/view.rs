//! The minimap card of `08ac11d` (desk-05 canvas branch, `right 14px; bottom 14px; width 260px`):
//! header ("minimap", a click collapses it to a chip; windows and regions), the map 236×143, and a
//! footer with − / % / + / fit and the plane coordinates of the middle of the view. The state, the
//! input on the map and the idle hide are the panel's.

use gpui::{
    Context, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    ScrollEvent, StatefulInteractiveElement as _, Styled as _, Window, canvas, div, prelude::*, px,
};
use ashd_niri::{PlaneRect, canvas::visible_plane_rect, niri_ipc::{Action, CanvasRegion}};
use ashd_panel_canvas_hud::{
    classic::common::{self as old, Hover},
    common::{self, SWAP_TRAVEL},
};
use ashd_ui::{Icon, alpha, hover_wash, swap, theme};

use super::{MAP, set_collapsed};
use crate::{MinimapPanel, PIN_MARK, card_exit_reset, coordinates, draw_order, input_area, map_xform, visibility::Timings};

/// Card offset from the main area's bottom-right corner and width (desk-05).
const CARD_RIGHT: f32 = 14.0;
const CARD_BOTTOM: f32 = 14.0;
const CARD_W: f32 = 260.0;
const CARD_PAD: f32 = 12.0;
const CARD_GAP: f32 = 10.0;
/// Map content box (desk-05 `236×143`, plus a 1px border outside).
const MAP_W: f32 = MAP.0 as f32;
const MAP_H: f32 = MAP.1 as f32;
/// Footer buttons (desk-05 `28×28`, gap 6, percent label 52 wide).
const BUTTON: f32 = 28.0;
const FOOT_GAP: f32 = 6.0;
const PCT_W: f32 = 52.0;
const PCT_SIZE: f32 = 12.0;
const COORD_SIZE: f32 = 10.0;
const REGION_LABEL_SIZE: f32 = 8.0;
fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn hover_of(this: &mut MinimapPanel) -> &mut Hover {
    &mut this.classic.hover
}

impl MinimapPanel {
    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = div().size_full().relative();
        let shown = self.fade.view();
        if self.fade.animating() {
            window.request_animation_frame();
        }
        if self.fade.take_gone() {
            // the exit is over: the overlay host may drop the surface
            self.ctx.shell.refresh_overlays(cx);
        }
        let Some(common::Shown { content: (m, shown_view), fade, travel, leaving }) = shown else {
            self.wake = None;
            return root;
        };
        let t = theme(cx).clone();
        let Some(d) = common::display_ctx(&self.ctx, &t, cx) else { return root };

        // Idle hide: frames only while the opacity moves, one timer while it holds, and
        // nothing at all once it is hidden.
        self.vis.set_timings(Timings::current());
        let frame = self.vis.frame(std::time::Instant::now());
        if frame.animating {
            window.request_animation_frame();
        }
        self.arm_wake(frame.wake_at, cx);
        if !frame.drawn() {
            return root;
        }
        let interactive = frame.interactive() && !leaving;
        let view = shown_view;
        let collapsed = *self.classic.collapsed.read(cx);
        let zoom_pct = view.as_ref().map(|v| format!("{}%", (v.zoom * 100.0).round() as i64)).unwrap_or_else(|| "—".into());
        let right = d.area.origin.x + d.area.size.width - px(CARD_RIGHT);
        let bottom = d.area.origin.y + d.area.size.height - px(CARD_BOTTOM);
        let place = |el: gpui::Div| {
            div()
                .absolute()
                .left(right - px(CARD_W))
                .top(px(SWAP_TRAVEL * (1.0 - travel)))
                .w(px(CARD_W))
                .h(bottom)
                .flex()
                .flex_col()
                .justify_end()
                .opacity(frame.opacity * fade)
                // chip <-> card: the card dips and comes back when it is (un)collapsed
                .child(swap("minimap-body", collapsed, move |p| div().opacity(p).child(el)))
        };

        if collapsed {
            let chip = old::track_hover(
                old::card(&t, t.radius_control)
                    .id("minimap-expand")
                    .flex()
                    .items_center()
                    .gap(px(CARD_GAP))
                    .px(px(10.))
                    .py(px(6.))
                    .cursor_pointer()
                    .child(hover_wash(t.surface_2, None, t.radius_control))
                    .child(old::label("minimap", t.fg, &t))
                    .child(old::label(&zoom_pct, t.fg_muted, &t)),
                "expand",
                hover_of,
                cx,
            )
            .on_click(cx.listener(|this, _, _, cx| set_collapsed(&this.classic.collapsed, false, cx)));
            let chip = div()
                .flex()
                .justify_end()
                .child(input_area(chip, interactive).id("minimap-chip-area").on_hover(cx.listener(|this, inside: &bool, _, cx| this.set_card_hovered(*inside, cx))))
                .child(old::hover_reset(hover_of, cx))
                .child(card_exit_reset(cx));
            return root.child(place(chip));
        }

        let regions: Vec<CanvasRegion> = view.as_ref().map(|v| v.regions.clone()).unwrap_or_default();
        let xf = self.xform(cx).unwrap_or_else(|| map_xform(&m.windows, view.as_ref(), MAP));
        let visible = view.as_ref().map(visible_plane_rect);

        // ── map content ──
        let rect_el = |r: PlaneRect| {
            div()
                .absolute()
                .left(px(r.x as f32))
                .top(px(r.y as f32))
                .w(px((r.w as f32).max(2.0)))
                .h(px((r.h as f32).max(2.0)))
        };
        let region_els = regions.iter().map(|r| {
            let mr = xf.rect(&PlaneRect::new(r.x, r.y, r.w, r.h));
            rect_el(mr)
                .border_1()
                .border_dashed()
                .border_color(t.line)
                .overflow_hidden()
                .child(
                    div()
                        .pl(px(2.))
                        .font_family(t.font_mono.clone())
                        .text_size(px(REGION_LABEL_SIZE))
                        .line_height(px(REGION_LABEL_SIZE + 2.0))
                        .text_color(t.fg_muted)
                        .whitespace_nowrap()
                        .child(t.label_text(&r.name)),
                )
        });
        let window_els = draw_order(&m.windows)
            .into_iter()
            .map(|w| {
                let mr = xf.rect(&w.rect);
                let on_screen = visible.as_ref().is_none_or(|v| v.intersects(&w.rect));
                let el = rect_el(mr);
                let el = if w.focused {
                    el.bg(t.accent)
                } else if on_screen {
                    el.bg(alpha(t.line, 0.9))
                } else {
                    el.border_1().border_color(alpha(t.fg_muted, 0.6))
                };
                el.when(w.pinned, |el| {
                    el.child(
                        div()
                            .absolute()
                            .top(px(1.))
                            .right(px(1.))
                            .size(px(PIN_MARK))
                            .bg(if w.focused { t.on_accent } else { t.fg }),
                    )
                })
            })
            .collect::<Vec<_>>();
        let viewport_el = visible.map(|v| {
            let mr = xf.rect(&v);
            rect_el(mr).border_1().border_color(t.fg)
        });
        let dragging = self.drag.is_some();
        let bounds_cell = self.map_bounds.clone();
        let this = cx.entity().downgrade();
        let recorder = canvas(
            move |bounds, _, _| bounds_cell.set(Some(bounds)),
            move |_, _, window, _| {
                if !dragging {
                    return;
                }
                // While dragging, follow the pointer anywhere on the surface (the press
                // keeps an implicit grab), and end on release wherever it happens.
                let mv = this.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        let _ = mv.update(cx, |t, cx| t.on_drag_move(e.position, window, cx));
                    }
                });
                let up = this.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        let _ = up.update(cx, |t, cx| t.end_drag(cx));
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let map = div()
            .id("minimap-map")
            .relative()
            .flex_none()
            .w(px(MAP_W + 2.0))
            .h(px(MAP_H + 2.0))
            .bg(t.bg)
            .border_1()
            .border_color(t.line)
            .overflow_hidden()
            .cursor_pointer()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(MAP_W))
                    .h(px(MAP_H))
                    .children(region_els)
                    .children(window_els)
                    .children(viewport_el)
                    .child(recorder),
            )
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _, cx| this.on_map_down(ev, cx)))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| this.on_wheel(ev, cx)));

        // ── header ──
        let n_regions = regions.len();
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                old::track_hover(
                    div()
                        .id("minimap-collapse")
                        .cursor_pointer()
                        .child(old::label("minimap", if self.classic.hover.is("collapse") { t.fg } else { t.fg_muted }, &t)),
                    "collapse",
                    hover_of,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| set_collapsed(&this.classic.collapsed, true, cx))),
            )
            .child(old::label(
                format!("{} · {}", plural(m.windows.len(), "window", "windows"), plural(n_regions, "region", "regions")),
                t.fg_muted,
                &t,
            ));

        // ── footer ──
        let button = |id: &'static str, ic: Icon, hovered: bool| old::square_button(id, ic, BUTTON, hovered, &t);
        let zout = old::track_hover(button("minimap-zoom-out", Icon::Minus, self.classic.hover.is("zout")), "zout", hover_of, cx)
            .on_click(cx.listener(|this, _, _, cx| this.act(vec![Action::CanvasZoomOut { at_cursor: false }], cx)));
        let zin = old::track_hover(button("minimap-zoom-in", Icon::Plus, self.classic.hover.is("zin")), "zin", hover_of, cx)
            .on_click(cx.listener(|this, _, _, cx| this.act(vec![Action::CanvasZoomIn { at_cursor: false }], cx)));
        let fit = old::track_hover(button("minimap-fit", Icon::Fit, self.classic.hover.is("fit")), "fit", hover_of, cx)
            .on_click(cx.listener(|this, _, _, cx| this.act(vec![Action::CanvasFit {}], cx)));
        let pct = old::track_hover(
            div()
                .id("minimap-zoom-reset")
                .flex_none()
                .w(px(PCT_W))
                .h(px(BUTTON))
                .flex()
                .items_center()
                .justify_center()
                .rounded(old::nested_radius(&t))
                .cursor_pointer()
                .child(hover_wash(t.surface_2, None, old::nested_radius(&t)))
                .font_family(t.font_mono.clone())
                .text_size(px(PCT_SIZE))
                .text_color(t.fg)
                .child(zoom_pct),
            "pct",
            hover_of,
            cx,
        )
        .on_click(cx.listener(|this, _, _, cx| this.act(vec![Action::CanvasSetZoom { zoom: 1.0 }], cx)));
        let coords = view.as_ref().map(coordinates).unwrap_or_default();
        let footer = div()
            .flex()
            .items_center()
            .gap(px(FOOT_GAP))
            .child(zout)
            .child(pct)
            .child(zin)
            .child(fit)
            // The readout takes the rest of the row, right-aligned, clipped when long.
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .justify_end()
                    .child(old::label_sized(coords, COORD_SIZE, t.fg_muted, &t)),
            );

        let card = old::card(&t, t.radius_panel)
            .w(px(CARD_W))
            .p(px(CARD_PAD))
            .flex()
            .flex_col()
            .gap(px(CARD_GAP))
            .child(header)
            .child(map)
            .child(footer)
            .child(old::hover_reset(hover_of, cx))
            .child(card_exit_reset(cx));
        let card = input_area(card, interactive)
            .id("minimap-card-area")
            .on_hover(cx.listener(|this, inside: &bool, _, cx| this.set_card_hovered(*inside, cx)));
        root.child(place(div().child(card)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plurals() {
        assert_eq!(plural(1, "window", "windows"), "1 window");
        assert_eq!(plural(0, "region", "regions"), "0 regions");
    }
}
