//! Dock (desk-05 l.1659–1744, sys-04 "Rail and dock"): bordered launcher button, a 1×24
//! separator, then the app buttons — pinned apps (`shell.json` `dock`) followed by other
//! running apps (niri windows matched to desktop entries).
//!
//! App button 34×34, 18px icon (`App::icon_path`, else a stroke glyph). The apps of the
//! glyph table (`ashd_shell_core::apps::DOCK_GLYPHS`: the det-15 kitty / mail / player glyphs,
//! the `rice-icons` marks of Zen, Obsidian, Discord, Spotify, Claude, AyuGram / Telegram and
//! the task monitors, and fm) draw their glyph instead, 19px. States: pinned but not running
//! (glyph in fg-muted / 55 % icon, no indicator: "Dock — several windows of one app"),
//! running (glyph in fg), focused (surface-2 plate, 160 ms standard), hover (surface-2).
//!
//! The indicator ("Dock — several windows of one app", [`model::indicator`]): one 4×2
//! segment per window, at most four, then a mono `+N`; the focused window's segment grows to
//! 10 (14 when it is the only window) and turns accent; windows on this desk are fg, on other
//! desks dimmed; hidden scratchpad windows are not counted. Segments ease (160 ms standard).
//!
//! Click: cycle the app's windows in MRU order ([`cycle`](crate::cycle); launch it when it has none).
//! Middle click: new window. Wheel: cycle. Right click: the menu ([`super::menu`]). Hover 300 ms:
//! the window preview ([`super::preview`]) for two or more windows, else the tooltip
//! ([`super::tooltip`]). The state, the pins and what a click does are [`crate`]'s.

use std::{cell::Cell, collections::HashMap, rc::Rc, time::Instant};

use ashd_ipc::{PanelOp, Request};
use ashd_shell_core::{ModalAnchor, PanelId, apps::dock_glyph};
use ashd_tokens::metrics::{self, classic as old};
use ashd_ui::{
    Icon,
    anim::{EASE_STANDARD, timing},
    fx::{follow, hover_wash, mix},
    icon,
    presence::Timing,
    theme,
};
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, ScrollEvent, StatefulInteractiveElement as _, Styled as _, Window, div, prelude::*, px,
};

use super::model::{self, Seg};
use crate::{DockItem, DockPanel, Mark, activate, cycle, launch, scroll_steps};

/// Id of the launcher panel (no crate dependency between panels: ids only).
const LAUNCHER: PanelId = PanelId("launcher");

/// What only this face keeps.
#[derive(Default)]
pub(crate) struct ClassicState {
    /// Where the launcher button was painted (bar-local), for the launcher's anchor.
    launcher_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// Geometry and timing (desk-05 l.1659–1682, sys-04 l.~760; the indicator and the preview:
/// "Dock — several windows of one app", "Dock — 40+ windows or tabs").
pub mod geom {
    use std::time::Duration;

    /// Dock row gap (launcher │ apps) and app-button gap.
    pub const GAP: f32 = 10.0;
    pub const APP_GAP: f32 = 4.0;
    /// Bar dock: the row's closest approach to the status block (a long row moves right).
    pub const BAR_MIN_LEFT: f32 = 28.0;
    /// Launcher glyph 15 in a 36 box (`old::DOCK_BUTTON`).
    pub const LAUNCHER_ICON: f32 = 15.0;
    pub const SEP_H: f32 = 24.0;
    /// App button.
    pub const APP: f32 = 40.0;
    /// The app glyphs in the dock row (`width="19"` in 40 px buttons).
    pub const GLYPH: f32 = 19.0;
    /// The glyph sits this much above the button's centre: room for the indicator under it.
    pub const GLYPH_LIFT: f32 = 2.0;
    /// Opacity of a pinned, not running app's (colour) icon: reads as fg-muted.
    pub const IDLE_OPACITY: f32 = 0.55;
    // ── indicator ("Indicator · under the 44 px dock tile") ──
    /// Segments: 2 high, 3 above the button's bottom, 2 apart.
    pub const IND_H: f32 = 2.0;
    pub const IND_BOTTOM: f32 = 3.0;
    pub const SEG_GAP: f32 = 2.0;
    /// A window 4 wide, the focused one 10, the focused only window 14.
    pub const SEG_W: f32 = 4.0;
    pub const SEG_FOCUSED: f32 = 10.0;
    pub const SEG_ONLY: f32 = 14.0;
    pub const MAX_SEGMENTS: usize = 4;
    /// `+N`: mono 8 / 500, 1 px after the segments.
    pub const COUNT_TEXT: f32 = 8.0;
    pub const COUNT_GAP: f32 = 1.0;
    /// A window on another desk: fg-muted at this opacity (`#696762` on the Ash surface).
    pub const DIM_ALPHA: f32 = 0.65;

    /// Tooltip: at most this wide.
    pub const TIP_MAX_W: f32 = 420.0;

    // ── preview ──
    /// The card's bottom above the bar's top (room for the caret).
    pub const PREVIEW_GAP: f32 = 14.0;
    /// The caret: the lower half of a 10 px diamond (half diagonal 7).
    pub const CARET: f32 = 7.0;
    /// Cards: 176 × 110, 10 apart, padding 12; the inner width never below the key hints.
    pub const CARD_W: f32 = 176.0;
    pub const CARD_H: f32 = 110.0;
    pub const CARD_GAP: f32 = 10.0;
    pub const CARDS_PAD: f32 = 12.0;
    pub const CARDS_MIN_INNER_W: f32 = 400.0;
    /// The app mark on a card without its picture yet / in the list header / in the pane.
    pub const CARD_MARK: f32 = 24.0;
    pub const LIST_MARK: f32 = 16.0;
    pub const PANE_MARK: f32 = 28.0;
    /// Workspace chip: 16 high, mono 9.5 / 500.
    pub const CHIP_H: f32 = 16.0;
    pub const CHIP_TEXT: f32 = 9.5;
    /// Close buttons: 20 box, 11 glyph.
    pub const CLOSE_BOX: f32 = 20.0;
    pub const CLOSE_ICON: f32 = 11.0;
    /// "New window", "Go", "Move here": the 26 px small button.
    pub const SMALL_BUTTON_H: f32 = 26.0;
    /// Key hint text (sans 11, fg-muted).
    pub const HINT_TEXT: f32 = 11.0;
    /// List: 820 wide, padding 14; the list box a fixed 380, rows 30, group headers 26; the
    /// slot under it (selection bar) 34; the preview pane 220 with a 220 × 138 picture.
    pub const LIST_W: f32 = 820.0;
    pub const LIST_PAD: f32 = 14.0;
    pub const LIST_H: f32 = 380.0;
    pub const ROW_H: f32 = 30.0;
    pub const GROUP_H: f32 = 26.0;
    pub const BAR_SLOT_H: f32 = 34.0;
    pub const PANE_W: f32 = 220.0;
    pub const PANE_H: f32 = 138.0;
}

/// The app's mark: its line glyph, else its own icon, else the generic glyph. `running` = fg (a
/// not-running app: fg-muted / 55 % icon).
pub(super) fn app_mark(item: &DockItem, running: bool, size: f32, cx: &App) -> AnyElement {
    let t = theme(cx);
    let (tint, opacity) = if running { (t.fg, 1.0) } else { (t.fg_muted, geom::IDLE_OPACITY) };
    Mark::of(item).draw(size, tint, opacity)
}

/// Left edge (output-local) of the bar's dock row of width `w`: centred on `centre`, never closer
/// than [`geom::BAR_MIN_LEFT`] to the status block's wrapper. A row too long for that grows to the
/// right.
fn bar_row_left(row_w: f32) -> f32 {
    (old::DOCK_CENTER_X - old::STATUS_W - row_w / 2.).max(geom::BAR_MIN_LEFT)
}

impl DockPanel {
    fn launcher_anchor(&self, cx: &App) -> Option<ModalAnchor> {
        let b = self.classic.launcher_bounds.get()?;
        let info = self.ctx.shell.display(self.ctx.display.as_ref()?.id, cx)?;
        Some(info.bar_to_output(b, theme(cx)))
    }

impl DockPanel {
    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let items = self.items(cx);
        let (fg, muted, s2, accent) = (t.fg, t.fg_muted, t.surface_2, t.accent);
        let dim = ashd_ui::alpha(muted, geom::DIM_ALPHA);
        let niri = self.ctx.niri.read(cx);
        let here = crate::model::here_desk(niri, self.output(cx).as_deref());
        // per window: on this desk?
        let on_here: HashMap<u64, bool> =
            niri.windows.values().map(|w| (w.id, here.is_some() && crate::model::window_desk(niri, w) == here)).collect();
        let focused_window = crate::model::current_window(niri);

        let now = Instant::now();
        self.state.items.sync(now, items.iter().map(|i| (i.key.clone(), i.clone())));
        if self.state.items.is_animating(now) {
            window.request_animation_frame();
        }
        let shown: Vec<_> = self.state.items.entries(now).to_vec();

        let launcher_open = self.ctx.shell.modal(cx).is_some_and(|m| m.panel == LAUNCHER);
        let bounds = self.classic.launcher_bounds.clone();
        let launcher = div()
            .id("dock-launcher")
            .relative()
            .flex_none()
            .size(px(old::DOCK_BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .border_color(t.line)
            .rounded(t.radius_control)
            .cursor_pointer()
            .when(launcher_open, |d| d.bg(s2).border_color(accent))
            .when(!launcher_open, |d| d.child(hover_wash(s2, None, t.radius_control)))
            .child(icon(Icon::Grid, geom::LAUNCHER_ICON).text_color(fg))
            .child(
                gpui::canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {}).absolute().top_0().left_0().size_full(),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                let anchor = this.launcher_anchor(cx);
                this.ctx.shell.request(Request::Launcher { op: PanelOp::Toggle, mode: None }, anchor, cx);
            }));

        let app_size = geom::APP;
        // The apps' width as laid out now (slots grow in and shrink away with the presence).
        let apps_w = shown.iter().map(|e| (app_size + geom::APP_GAP) * e.presence.movement(now)).sum::<f32>() - geom::APP_GAP;
        let buttons: Vec<_> = shown
            .into_iter()
            .map(|entry| {
            let (fade, grow, alive) = (entry.presence.value(now), entry.presence.movement(now), entry.is_present());
            let item = entry.value;
            let running = item.running();
            let icon_el = app_mark(&item, running, if dock_glyph(item.app.as_ref(), &item.app_id, &item.key).is_some() { geom::GLYPH } else { metrics::icon_size::DOCK }, cx);
            // The indicator: a segment per window (at most four) and the +N of the rest.
            let wins: Vec<(u64, bool, bool)> = item
                .windows
                .iter()
                .map(|id| (*id, on_here.get(id).copied().unwrap_or(false), focused_window == Some(*id)))
                .collect();
            let ind = model::indicator(&wins);
            let n = wins.len();
            let indicator = (!ind.segments.is_empty()).then(|| {
                let segments = ind.segments.iter().map(|&(id, seg)| {
                    // fg here, dimmed elsewhere; the focused one eases from that to accent
                    let base = if on_here.get(&id).copied().unwrap_or(false) { fg } else { dim };
                    let wide = model::segment_width(Seg::Focused, n);
                    follow(
                        gpui::ElementId::NamedInteger("dock-seg".into(), id),
                        if seg == Seg::Focused { 1.0 } else { 0.0 },
                        Timing::new(timing::DOCK_INDICATOR, EASE_STANDARD),
                        move |p| {
                            div().flex_none().h(px(geom::IND_H)).w(px(geom::SEG_W + (wide - geom::SEG_W) * p)).bg(mix(base, accent, p))
                        },
                    )
                });
                div()
                    .absolute()
                    .bottom(px(geom::IND_BOTTOM))
                    .left_0()
                    .right_0()
                    .h(px(geom::IND_H))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(geom::SEG_GAP))
                    .children(segments)
                    .when(ind.extra > 0, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .ml(px(geom::COUNT_GAP))
                                .font_family(t.font_mono.clone())
                                .text_size(px(geom::COUNT_TEXT))
                                .line_height(px(geom::IND_H))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(muted)
                                .child(format!("+{}", ind.extra)),
                        )
                    })
            });
            let focused = item.focused;
            let (click, aux, wheel) = (item.clone(), item.clone(), item.clone());
            let bounds = self.button_bounds.clone();
            let bounds_key = item.key.clone();
            let radius = t.radius_control;
            let key = item.key.clone();
            let hover_key = item.key.clone();
            // The focused app's plate fades in / out with the indicator (160 ms standard).
            let plate = follow(
                gpui::SharedString::from(format!("dock-plate-{key}")),
                if focused { 1.0 } else { 0.0 },
                Timing::new(timing::DOCK_INDICATOR, EASE_STANDARD),
                move |p| div().absolute().top_0().left_0().size_full().rounded(radius).bg(mix(gpui::transparent_black(), s2, p)),
            )
            .fade();
            let button = div()
                .id(gpui::SharedString::from(format!("dock-app-{key}")))
                .relative()
                .flex_none()
                .size(px(app_size))
                .flex()
                .items_center()
                .justify_center()
                .rounded(t.radius_control)
                .when(alive, |d| d.cursor_pointer())
                .child(plate)
                .child(hover_wash(s2, None, radius))
                .child(div().flex_none().mb(px(2. * geom::GLYPH_LIFT)).child(icon_el))
                .children(indicator)
                .child(
                    gpui::canvas(
                        move |b, _, _| {
                            bounds.borrow_mut().insert(bounds_key.clone(), b);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if alive || !*hovered {
                        this.hover(&hover_key, *hovered, cx);
                    }
                }))
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    if alive && ev.standard_click() {
                        this.hide_tooltip(cx);
                        activate(&this.ctx, &click, cx);
                    }
                }))
                .on_aux_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    if !alive {
                        return;
                    }
                    this.hide_tooltip(cx);
                    if ev.is_middle_click() {
                        launch(&this.ctx, &aux, cx);
                    } else if ev.is_right_click() {
                        this.open_menu(&aux, cx);
                    }
                }))
                .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _, cx| {
                    let steps = scroll_steps(ev, &mut this.state.scroll_acc);
                    if alive && steps != 0 {
                        cycle::cycle(&this.ctx.shell, &this.ctx.niri, &wheel.key, &wheel.windows, steps, cx);
                    }
                }));
            // The button sits in a slot whose width follows the presence (grows in, shrinks
            // away); the slot's margin carries the gap so a vanished app leaves no hole.
            div()
                .flex_none()
                .h(px(app_size))
                .w(px(app_size * grow))
                .ml(px(geom::APP_GAP * grow))
                .overflow_hidden()
                .opacity(fade)
                .child(button)
        })
            .collect();

        let has_apps = !buttons.is_empty();
        let apps = div().flex().flex_none().items_center().ml(px(-geom::APP_GAP)).children(buttons);
        let sep = || div().flex_none().w(px(1.)).h(px(geom::SEP_H)).bg(t.line);
        // The centre slot starts after the status block: centre the row on DOCK_CENTER_X of the
        // output, but never closer than BAR_MIN_LEFT to the status block: a long row (many apps)
        // grows to the right instead.
        let row_w = old::DOCK_BUTTON + if has_apps { 2. * geom::GAP + 1. + apps_w.max(0.) } else { 0. };
        let left = bar_row_left(row_w);
        div().size_full().relative().overflow_hidden().child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(left))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(geom::GAP))
                .child(launcher)
                .when(has_apps, |d| d.child(sep()))
                .child(apps),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_row_is_centred_until_it_would_reach_the_status_block() {
        let centre = old::DOCK_CENTER_X - old::STATUS_W;
        // a short row: centred on DOCK_CENTER_X, as before
        assert_eq!(bar_row_left(200.), centre - 100.);
        // 14 apps (launcher, separator, 14 × 44 − 4): it would start left of the slot
        let long = old::DOCK_BUTTON + 2. * geom::GAP + 1. + 14. * (geom::APP + geom::APP_GAP) - geom::APP_GAP;
        assert!(centre - long / 2. < geom::BAR_MIN_LEFT);
        assert_eq!(bar_row_left(long), geom::BAR_MIN_LEFT);
    }
}
