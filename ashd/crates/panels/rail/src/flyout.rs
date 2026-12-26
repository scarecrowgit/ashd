//! The card beside the hovered number of the rail. No board draws it: it is the popup box without
//! the light (hovering is not focus), 268 wide: "Workspace 2" and "scroll · 3 cols", the columns
//! as cells of the bar's map, the windows (click focuses), Rename / Move / Canvas.
//! In: 120 ms, 4 px from the rail outwards and a fade; out: 100 ms.

use gpui::{
    AnimationExt as _, App, Bounds, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, point, prelude::*, px, relative, size,
};
use ashd_niri::niri_ipc::{Action, WorkspaceReferenceArg};
use ashd_shell_core::{Panel, PanelContext, PanelId, Placement, apps::app_for_app_id, apps::app_glyph, apps::dock_glyph, frame, hit_area};
use ashd_tokens::metrics;
use ashd_ui::{
    Icon,
    anim::{EASE_OUT_QUAD, EASE_STANDARD, timing, tween},
    kit, theme,
};

use crate::{
    geom::{self, Card},
    hover::RailHover,
    rename, workspace_title,
};

pub struct RailFlyoutPanel {
    pub ctx: PanelContext,
    pub(crate) hover: Entity<RailHover>,
}

struct Row {
    id: u64,
    title: String,
    glyph: Icon,
    active: bool,
}

impl RailFlyoutPanel {
    /// Card bounds in output-local px for the entry whose rail-local top is `top`.
    fn card_bounds(&self, top: f32, card: Card, cx: &App) -> Option<Bounds<gpui::Pixels>> {
        let t = theme(cx);
        let info = self.ctx.shell.display(self.ctx.display.as_ref()?.id, cx)?;
        let entry = Bounds { origin: point(px(0.), px(top)), size: size(t.rail_w, px(geom::entry_h(card == Card::Fullscreen))) };
        let rail = info.rail_to_output(entry, t);
        let h = px(geom::flyout_height(card));
        let x = rail.origin.x + t.rail_w + px(geom::FLYOUT_OFFSET_X);
        // Keep the card above the bar.
        let max_y = info.size().height - frame::inset(t) * 2. - t.bar_h - px(metrics::popup::GAP) - h;
        let y = (rail.origin.y + px(geom::FLYOUT_OFFSET_Y)).min(max_y).max(px(0.));
        Some(Bounds { origin: point(x, y), size: size(px(geom::FLYOUT_W), h) })
    }
}

impl Panel for RailFlyoutPanel {
    const ID: PanelId = PanelId("rail-flyout");
    const PLACEMENT: Placement = Placement::Passive;

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let hover = crate::hover::for_display(ctx.display.as_ref().map(|d| d.id), &ctx.shell, cx);
        cx.observe(&hover, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.niri, |this, _, cx| {
            if this.hover.read(cx).is_live() {
                cx.notify();
            }
        })
        .detach();
        cx.observe(&ctx.services.apps.state, |_, _, cx| cx.notify()).detach();
        Self { ctx, hover }
    }

    fn is_live(&self, cx: &App) -> bool {
        self.hover.read(cx).is_live()
    }
}

impl Render for RailFlyoutPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl RailFlyoutPanel {
    pub(crate) fn render_lumen(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = div().size_full().relative();
        let h = self.hover.read(cx);
        let (Some((ws_id, top)), closing, generation) = (h.shown, h.closing, h.generation) else {
            return root;
        };
        let t = theme(cx).clone();
        let niri = self.ctx.niri.read(cx);
        let Some(ws) = niri.workspaces.get(&ws_id).cloned() else { return root };
        let strip = niri.strip(ws_id);
        let canvas = niri.is_canvas(ws_id);
        let canvas_windows = niri.canvas_windows(ws_id);
        let fullscreen = ws.fullscreen_origin_id.is_some();
        let ws_number = niri.desk_number(ws_id).map_or(ws.idx.max(1), |n| n.min(u8::MAX as usize) as u8);
        let origin_name = niri.desk(ws_id).and_then(|d| d.name.clone()).filter(|n| !n.is_empty());
        let leaving_window = niri.fullscreen_window(ws_id).or_else(|| niri.windows_on(ws_id).into_iter().next()).map(|w| w.id);
        let ws_focused = ws.is_focused;
        let apps = self.ctx.services.apps.state.read(cx).apps.clone();
        let rows: Vec<Row> = niri
            .windows_on(ws_id)
            .into_iter()
            .take(geom::MAX_ROWS)
            .map(|w| {
                let app_id = w.app_id.clone().unwrap_or_default();
                let app = app_for_app_id(&apps, &app_id);
                let name = app.map(|a| a.name.clone()).unwrap_or_else(|| app_id.clone());
                Row {
                    id: w.id,
                    title: w.title.clone().filter(|s| !s.is_empty()).unwrap_or(name),
                    glyph: dock_glyph(app, &app_id, &app_id).unwrap_or_else(|| app_glyph(app, &app_id)),
                    active: ws.active_window_id == Some(w.id),
                }
            })
            .collect();
        let kind = if fullscreen { Card::Fullscreen } else { Card::Desk { rows: rows.len(), canvas: canvas && !canvas_windows.is_empty() } };
        let Some(card) = self.card_bounds(top, kind, cx) else { return root };
        let active_window = ws.active_window_id;

        let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
        let meta = match (fullscreen, canvas) {
            (true, _) => match &origin_name {
                Some(n) => format!("fullscreen · {ws_number} {n}"),
                None if ws_number > 0 => format!("fullscreen · {ws_number}"),
                None => "fullscreen".to_string(),
            },
            (_, true) => format!("canvas · {}", count(canvas_windows.len(), "window")),
            _ => format!("scroll · {}", count(strip.columns.len(), "col")),
        };
        let title: SharedString = if fullscreen {
            rows.first().map(|r| r.title.clone()).unwrap_or_else(|| "Fullscreen".into()).into()
        } else {
            workspace_title(ws_number, ws.name.as_deref()).into()
        };
        let header = div()
            .px(px(geom::FLYOUT_PAD))
            .h(px(geom::FLYOUT_TITLE_H))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .child(kit::clip(kit::body(title, cx).font_weight(FontWeight::MEDIUM).text_color(t.strong)).flex_1())
            .child(kit::label(meta, cx));

        // The strip as the bar's map draws it, over the card's width; a canvas as its map.
        let preview = if canvas && !canvas_windows.is_empty() {
            let w = geom::FLYOUT_W - 2.0 * geom::FLYOUT_PAD - 2.0;
            crate::canvas_map(&canvas_windows, w, geom::CANVAS_MAP_H, &t)
        } else {
            let total: f64 = strip.columns.iter().map(|c| c.width.max(1.0)).sum();
            div().h(px(geom::STRIP_H)).flex().flex_none().gap(px(geom::STRIP_GAP)).children(strip.columns.iter().map(|c| {
                let on = active_window.is_some_and(|w| c.windows.contains(&w));
                let color = if on { t.light() } else { t.line_2 };
                let mut cell = div().h_full().min_w(px(2.)).flex_basis(relative(0.)).border_1().border_color(color).when(on, |d| d.bg(color));
                cell.style().flex_grow = Some((c.width.max(1.0) / total * 100.0) as f32);
                cell
            }))
        };

        let list = div().px(px(geom::FLYOUT_LIST_PAD)).flex().flex_col().children(if rows.is_empty() {
            vec![kit::item("rail-flyout-empty", false).disabled(true).title("Empty").into_any_element()]
        } else {
            rows.into_iter()
                .map(|r| {
                    let id = r.id;
                    kit::item(("rail-flyout-win", id), r.active)
                        .icon(r.glyph)
                        .title(r.title)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.ctx.shell.niri_action(Action::FocusWindow { id }, cx);
                            this.hover.update(cx, |h, cx| h.dismiss(cx));
                        }))
                        .into_any_element()
                })
                .collect::<Vec<_>>()
        });

        let action = |id: &'static str, text: &'static str| kit::button(id, text).small().focusable(false).flex_1();
        let ws_ref = WorkspaceReferenceArg::Id(ws_id);
        let move_ref = ws_ref.clone();
        let current_name = ws.name.clone().unwrap_or_default();
        let ws_idx = ws_number;
        let display = self.ctx.display.as_ref().map(|d| d.id);
        let actions = div()
            .flex()
            .gap(px(geom::ACTION_GAP))
            .child(action("rail-flyout-rename", "Rename").on_click(cx.listener(move |this, _, _, cx| {
                rename::begin(
                    rename::RenameTarget { workspace: ws_id, idx: ws_idx, name: current_name.clone(), display },
                    Some(card),
                    &this.ctx.shell,
                    cx,
                );
                this.hover.update(cx, |h, cx| h.dismiss(cx));
            })))
            .child(action("rail-flyout-move", "Move").on_click(cx.listener(move |this, _, _, cx| {
                this.ctx.shell.niri_action(
                    Action::MoveWindowToWorkspace { window_id: None, reference: move_ref.clone(), focus: false },
                    cx,
                );
                this.hover.update(cx, |h, cx| h.dismiss(cx));
            })))
            // Switch this workspace's mode (`set-workspace-mode` acts on the focused
            // workspace: focus it first). On a canvas the button offers going back.
            .child(action("rail-flyout-canvas", if canvas { "Scroll" } else { "Canvas" }).on_click(cx.listener(
                move |this, _, _, cx| {
                    use ashd_niri::niri_ipc::WorkspaceMode;
                    let mode = if canvas { WorkspaceMode::Strip } else { WorkspaceMode::Canvas };
                    let handle = this.ctx.niri_handle.clone();
                    cx.spawn(async move |_, _| {
                        if !ws_focused
                            && handle.action(Action::FocusWorkspace { reference: WorkspaceReferenceArg::Id(ws_id) }).await.is_err()
                        {
                            return;
                        }
                        handle.send_action(Action::SetWorkspaceMode { mode });
                    })
                    .detach();
                    this.hover.update(cx, |h, cx| h.dismiss(cx));
                },
            )));

        // A fullscreen workspace: one action, back to its desk (the compositor moves the window back).
        let leave = div().flex().child(
            action("rail-flyout-leave", "Leave fullscreen").disabled(leaving_window.is_none()).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(id) = leaving_window {
                    this.ctx.shell.niri_action(Action::FullscreenWindow { id: Some(id) }, cx);
                }
                this.hover.update(cx, |h, cx| h.dismiss(cx));
            })),
        );
        // The popup box keeps the pointer from everything under it, so the card's own hover is felt by a
        // layer inside it.
        let inside = div().id("rail-flyout-card").absolute().top_0().left_0().size_full().on_hover(cx.listener(|this, inside: &bool, _, cx| {
            let inside = *inside;
            this.hover.update(cx, |h, cx| h.set_in_card(inside, cx));
        }));
        let card_el = kit::popup(cx)
            .lit(false)
            .w(px(geom::FLYOUT_W))
            .py(px(geom::FLYOUT_PAD_Y))
            .child(header)
            .when(!fullscreen, |d| d.child(preview.mx(px(geom::FLYOUT_PAD)).mt(px(geom::FLYOUT_GAP))))
            .child(list.mt(px(geom::FLYOUT_GAP)))
            .child(kit::rule(cx).mt(px(geom::FLYOUT_GAP)))
            .child(if fullscreen { leave } else { actions }.px(px(geom::FLYOUT_PAD)).mt(px(geom::FLYOUT_PAD_Y)))
            .child(inside);

        // The hit area includes the 16px bridge to the rail, so the pointer can travel
        // from the button to the card without leaving both.
        let bridge = px(geom::FLYOUT_OFFSET_X);
        let x = card.origin.x - bridge;
        let hit = hit_area(div().pl(bridge).child(card_el))
            .id("rail-flyout")
            .on_hover(cx.listener(|this, inside: &bool, _, cx| {
                let inside = *inside;
                this.hover.update(cx, |h, cx| h.set_in_bridge(inside, cx));
            }));
        let positioned = div().absolute().top(card.origin.y).left(x).child(hit);
        let el = if closing {
            positioned
                .with_animation(("rail-flyout-out", generation), tween(timing::SUBMENU_OUT, EASE_OUT_QUAD), move |el, p| {
                    el.opacity(1.0 - p).left(x - px(4.0 * p))
                })
                .into_any_element()
        } else {
            positioned
                .with_animation(("rail-flyout-in", generation), tween(timing::SUBMENU_IN, EASE_STANDARD), move |el, p| {
                    el.opacity(p).left(x - px(4.0 * (1.0 - p)))
                })
                .into_any_element()
        };
        root.child(el)
    }
}
