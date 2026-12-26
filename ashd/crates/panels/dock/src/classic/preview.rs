//! The old window preview of a dock button ("Dock — several windows of one app", "Dock — 40+
//! windows or tabs"), above the button with a caret at it.
//!
//! - **Up to five windows: cards.** One 176 × 110 card per window with its picture (the app's mark
//!   on the card's surface until it arrives), the workspace chip (accent = this desk), the title and
//!   a close button; a header ("kitty · 4 windows · 2 here", "New window") and the key hints.
//! - **Six or more: a searchable list** with a preview pane. The match is in accent. Rows are
//!   grouped by desk, this one first, with sticky group headers; the list is a fixed 380 px and the
//!   panel never changes size. "Move here" pulls the window to this desk; "Select all matching",
//!   then "Close N" (err); closing more than ten asks once.
//!
//! The state, the keys, the pictures and when it opens and closes are [`crate::preview`]'s. What
//! that asks of a face is here: the rows in their order ([`DockWindowsPanel::classic_rows`]) and
//! the scroll offset that shows one ([`scroll_to`]).

use std::sync::Arc;

use ashd_shell_core::Panel as _;
use ashd_tokens::LayoutVariant;
use ashd_ui::{
    ButtonKind, CheckState, FieldState, Icon, alpha, button_small, checkbox_box, field,
    fx::{hover_ring, hover_wash},
    icon, keycap, label, theme,
};
use gpui::{
    AnyElement, App, ClickEvent, Context, DispatchPhase, FontWeight, HighlightStyle, InteractiveElement as _, IntoElement,
    MouseButton, MouseMoveEvent, ObjectFit, ParentElement as _, PathBuilder, RenderImage, ScrollEvent,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, StyledText, Window, canvas, div, img, point,
    prelude::*, px,
};

use super::{
    dock::{app_mark, geom},
    model::{self, Entry, Group},
};
use crate::{
    DockItem, menu,
    model::find_ci,
    preview::{CloseRow, DockWindowsPanel, Mode},
    scroll_steps,
};

/// Width of the cards popup for `n` cards (at least as wide as its key hints).
fn cards_width(n: usize) -> f32 {
    let n = n.max(1) as f32;
    let row = n * geom::CARD_W + (n - 1.0) * geom::CARD_GAP;
    row.max(geom::CARDS_MIN_INNER_W) + 2.0 * geom::CARDS_PAD + 2.0
}

/// The largest picture this face shows (the list's pane), in logical px.
pub(crate) const PICTURE: (f32, f32) = (geom::PANE_W - 2.0, geom::PANE_H - 2.0);

/// The scroll offset that shows row `row` of `rows`, from `offset`.
pub(crate) fn scroll_to(rows: &[&Entry], row: usize, offset: f32) -> f32 {
    let groups = model::groups(rows);
    let (tops, total) = model::layout(&groups);
    model::scroll_to_row(&groups, &tops, total, row, offset, geom::LIST_H - 2.0)
}

impl DockWindowsPanel {
    /// The app's windows in this face's order: this desk first, then the others.
    pub(crate) fn classic_entries(&self, cx: &App) -> Vec<Entry> {
        let Some(t) = &self.target else { return Vec::new() };
        model::entries(self.ctx.niri.read(cx), &t.item.app_id, self.here(cx), &self.order)
    }

    /// The rows of the list: what the filter leaves of `entries`.
    pub(crate) fn classic_rows<'a>(&self, entries: &'a [Entry]) -> Vec<&'a Entry> {
        model::filter(entries, &self.query, self.app_id())
    }
}

// ── view ──────────────────────────────────────────────────────────────────────

/// The workspace chip (`02`), accent when it is this desk.
fn chip(number: Option<usize>, here: bool, cx: &App) -> gpui::Div {
    let t = theme(cx);
    let c = if here { t.accent } else { t.fg_muted };
    div()
        .h(px(geom::CHIP_H))
        .px(px(4.))
        .flex()
        .flex_none()
        .items_center()
        .border_1()
        .border_color(if here { t.accent } else { t.line })
        .rounded(t.radius_control.min(px(2.)))
        .font_family(t.font_mono.clone())
        .text_size(px(geom::CHIP_TEXT))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c)
        .child(model::chip(number))
}

/// `[←][→] pick`.
fn hint(keys: &[&'static str], what: &'static str, cx: &App) -> gpui::Div {
    let t = theme(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .children(keys.iter().map(|k| keycap(*k, cx)))
        .child(div().text_size(px(geom::HINT_TEXT)).text_color(t.fg_muted).child(what))
}

/// A window's picture in a `w`×`h` box, or the app's mark on the surface.
fn picture(image: Option<Arc<RenderImage>>, mark: AnyElement, w: f32, h: f32) -> AnyElement {
    match image {
        Some(i) => img(i).w(px(w)).h(px(h)).object_fit(ObjectFit::Contain).into_any_element(),
        None => mark,
    }
}

impl DockWindowsPanel {
    /// The highlighted card (picked with ←→, else the app's focused window).
    pub(crate) fn classic_highlighted(&self, entries: &[Entry]) -> Option<u64> {
        self.pick.filter(|p| entries.iter().any(|e| e.id == *p)).or_else(|| entries.iter().find(|e| e.focused).map(|e| e.id))
    }

    fn classic_header(&self, entries: &[Entry], cx: &mut Context<Self>) -> gpui::Div {
        let t = theme(cx).clone();
        let item = self.target.as_ref().map(|t| t.item.clone());
        let name = item.as_ref().map_or_else(String::new, crate::item_name);
        let new_window = div()
            .id("dock-windows-new")
            .relative()
            .h(px(geom::SMALL_BUTTON_H))
            .px(px(12.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .rounded(t.radius_control)
            .cursor_pointer()
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.fg)
            .child(hover_wash(t.surface_2, None, t.radius_control))
            .child(icon(Icon::Plus, 14.).text_color(t.fg))
            .child("New window")
            .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                if ev.standard_click() {
                    this.new_window(cx);
                }
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(if self.mode == Mode::List { 12. } else { 10. }))
            .when(self.mode == Mode::List, |d| {
                d.children(item.as_ref().map(|i| app_mark(i, true, geom::LIST_MARK, cx)))
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(t.font_sans.clone())
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.fg)
                    .child(name),
            )
            .child(label(model::count_label(entries), cx))
            .child(div().flex_1())
            .child(new_window)
    }

    fn classic_cards(&self, entries: &[Entry], cx: &mut Context<Self>) -> gpui::Div {
        let t = theme(cx).clone();
        let item = self.target.as_ref().map(|t| t.item.clone());
        let selected = self.classic_highlighted(entries);
        let cards = entries.iter().map(|e| {
            let id = e.id;
            let sel = selected == Some(id);
            let mark = match &item {
                Some(i) => app_mark(i, true, geom::CARD_MARK, cx),
                None => icon(Icon::Window, geom::CARD_MARK).text_color(t.fg_muted).into_any_element(),
            };
            let thumb = div()
                .id(("dock-card", id))
                .relative()
                .w(px(geom::CARD_W))
                .h(px(geom::CARD_H))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .bg(t.surface_2)
                .border_1()
                .border_color(if sel { t.accent } else { t.line })
                .rounded(t.radius_control)
                .cursor_pointer()
                .when(sel, |d| d.shadow(ring(t.accent)))
                .when(!sel, |d| d.child(hover_ring(alpha(t.accent, 0.55), px(1.), t.radius_control)))
                .child(picture(self.thumbs.image(id), mark, geom::CARD_W - 2.0, geom::CARD_H - 2.0))
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    if ev.standard_click() {
                        this.go(id, cx);
                    }
                }));
            let close = div()
                .id(("dock-card-close", id))
                .relative()
                .size(px(geom::CLOSE_BOX))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(t.radius_control)
                .cursor_pointer()
                .child(hover_wash(t.surface_2, None, t.radius_control))
                .child(icon(Icon::Close, geom::CLOSE_ICON).text_color(t.fg_muted))
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    if ev.standard_click() {
                        this.close_window(id, cx);
                    }
                }));
            div()
                .w(px(geom::CARD_W))
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(6.))
                .child(thumb)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .min_w_0()
                        .child(chip(e.number, e.here, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_family(t.font_mono.clone())
                                .text_size(px(11.5))
                                .text_color(if sel { t.fg } else { t.fg_muted })
                                .child(e.title.clone()),
                        )
                        .child(close),
                )
        });
        let cards: Vec<_> = cards.collect();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(geom::CARDS_PAD))
            .child(self.classic_header(entries, cx).pb(px(10.)).border_b_1().border_color(t.line))
            .child(div().flex().gap(px(geom::CARD_GAP)).children(cards))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(16.))
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(t.line)
                    .child(hint(&["←", "→"], "pick", cx))
                    .child(hint(&["↵"], "focus", cx))
                    .child(hint(&["w"], "close", cx))
                    .child(hint(&["scroll"], "cycle on the icon", cx)),
            )
    }

    fn classic_list(&self, entries: &[Entry], cx: &mut Context<Self>) -> gpui::Div {
        let t = theme(cx).clone();
        let item = self.target.as_ref().map(|t| t.item.clone());
        let rows = model::filter(entries, &self.query, self.app_id());
        let cursor = self.cursor.min(rows.len().saturating_sub(1));
        let groups = model::groups(&rows);
        let (tops, _) = model::layout(&groups);
        let q = self.query.trim().to_string();

        let field = field(FieldState::Focus, cx)
            .bg(t.bg)
            .child(icon(Icon::Search, 14.).text_color(t.fg_muted))
            .child(div().flex_1().min_w_0().text_size(px(12.5)).child(self.input.clone()))
            .child(
                div()
                    .flex_none()
                    .font_family(t.font_mono.clone())
                    .text_size(px(11.))
                    .text_color(t.fg_muted)
                    .child(model::shown_label(rows.len(), entries.len(), &q)),
            );

        let group_header = |g: &Group, cx: &App| {
            div()
                .h(px(geom::GROUP_H))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .bg(t.surface)
                .child(chip(g.number, g.here, cx))
                .child(label(g.label(), cx))
                .child(div().flex_1().h(px(1.)).bg(t.line))
        };
        let mut children: Vec<AnyElement> = Vec::new();
        for g in &groups {
            children.push(group_header(g, cx).into_any_element());
            for (k, e) in rows.iter().enumerate().take(g.rows.end).skip(g.rows.start) {
                children.push(self.classic_row(e, k, k == cursor, &q, cx));
            }
        }
        let offset = -f32::from(self.scroll.offset().y);
        let sticky = model::sticky(&tops, offset).and_then(|(g, push)| {
            groups.get(g).map(|g| div().absolute().top(px(push)).left_0().right_0().child(group_header(g, cx)))
        });
        let empty = rows.is_empty().then(|| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .child(icon(Icon::Search, 20.).text_color(t.fg_muted))
                .child(
                    div()
                        .font_family(t.font_sans.clone())
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.fg)
                        .child(format!("Nothing matches “{q}”")),
                )
                .child(div().text_size(px(12.)).text_color(t.fg_muted).child("Esc clears the filter"))
        });
        let list = div().h(px(geom::LIST_H)).flex_none().border_1().border_color(t.line).rounded(t.radius_control).child(
            div()
                .relative()
                .size_full()
                .overflow_hidden()
                .child(
                    div()
                        .id("dock-windows-list")
                        .size_full()
                        .flex()
                        .flex_col()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .on_scroll(cx.listener(|_, _: &ScrollEvent, _, cx| cx.notify()))
                        .children(children),
                )
                .children(sticky)
                .children(empty),
        );

        // The slot under the list: selection bar, "select all matching", or nothing (the
        // panel keeps its size).
        let n_ticked = self.ticked.len();
        let bar = div().h(px(geom::BAR_SLOT_H)).flex_none().flex().items_center().gap(px(10.)).px(px(10.));
        let slot = if n_ticked > 0 {
            let what = if self.confirm { format!("close {n_ticked} windows?") } else { format!("{n_ticked} selected") };
            let close_label = if self.confirm { format!("Close {n_ticked} — sure") } else { format!("Close {n_ticked}") };
            bar.border_1()
                .border_color(t.accent)
                .rounded(t.radius_control)
                .child(
                    div()
                        .font_family(t.font_mono.clone())
                        .text_size(px(12.))
                        .text_color(if self.confirm { t.err } else { t.accent })
                        .child(what),
                )
                .child(div().flex_1())
                .child(button_small("dock-windows-clear", "Clear", ButtonKind::Ghost, cx).text_color(t.fg_muted).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.refocus(window, cx);
                        this.ticked.clear();
                        this.confirm = false;
                        cx.notify();
                    }),
                ))
                .child(
                    button_small("dock-windows-close-n", close_label, ButtonKind::Danger, cx)
                        .border_color(t.err)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.refocus(window, cx);
                            this.close_listed(cx);
                        })),
                )
                .into_any_element()
        } else if !q.is_empty() && !rows.is_empty() {
            let ids: Vec<u64> = rows.iter().map(|e| e.id).collect();
            bar.border_1()
                .border_color(t.line)
                .rounded(t.radius_control)
                .child(label(format!("{} match", model::shown_label(rows.len(), entries.len(), &q)), cx))
                .child(div().flex_1())
                .child(button_small("dock-windows-select-all", "Select all matching", ButtonKind::Secondary, cx).on_click(
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.refocus(window, cx);
                        this.ticked.extend(ids.iter().copied());
                        this.confirm = false;
                        cx.notify();
                    }),
                ))
                .into_any_element()
        } else {
            bar.into_any_element()
        };

        let pane = self.classic_pane(rows.get(cursor).copied(), item.as_ref(), cx);
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(geom::LIST_PAD))
            .child(self.classic_header(entries, cx))
            .child(field)
            .child(
                div()
                    .flex()
                    .gap(px(14.))
                    .child(div().flex_1().min_w_0().flex().flex_col().gap(px(8.)).child(list).child(slot))
                    .child(pane),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(16.))
                    .child(hint(&["↑", "↓"], "move", cx))
                    .child(hint(&["↵"], "go", cx))
                    .child(hint(&["space"], "select", cx))
                    .child(hint(&["ctrl", "w"], "close", cx))
                    .child(hint(&["esc"], "clear", cx)),
            )
    }

    fn classic_row(&self, e: &Entry, k: usize, on: bool, q: &str, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let id = e.id;
        let ticked = self.ticked.contains(&id);
        let mut title = StyledText::new(e.title.clone());
        if let Some(r) = (!q.is_empty()).then(|| find_ci(&e.title, q)).flatten() {
            title = title.with_highlights([(
                r,
                HighlightStyle { color: Some(t.accent), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() },
            )]);
        }
        let tick = div()
            .id(("dock-row-tick", id))
            .flex_none()
            .cursor_pointer()
            .child(checkbox_box(if ticked { CheckState::Checked } else { CheckState::Unchecked }, cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.refocus(window, cx);
                if !this.ticked.remove(&id) {
                    this.ticked.insert(id);
                }
                this.confirm = false;
                cx.notify();
            }));
        let close = div()
            .id(("dock-row-close", id))
            .relative()
            .size(px(geom::CLOSE_BOX))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(t.radius_control)
            .cursor_pointer()
            .child(hover_wash(t.surface, None, t.radius_control))
            .child(icon(Icon::Close, geom::CLOSE_ICON).text_color(t.fg_muted))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.refocus(window, cx);
                this.close_window(id, cx);
            }));
        div()
            .id(("dock-row", id))
            .h(px(geom::ROW_H))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .pl(px(8.))
            .pr(px(10.))
            .border_l_2()
            .border_color(if on { t.accent } else { gpui::transparent_black() })
            .when(on, |d| d.bg(t.surface_2))
            .cursor_pointer()
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.set_cursor(k, cx);
                }
            }))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.standard_click() {
                    this.go(id, cx);
                }
            }))
            .child(tick)
            .child(icon(Icon::Window, 14.).text_color(if on { t.accent } else { t.fg_muted }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(t.font_sans.clone())
                    .text_size(px(12.5))
                    .text_color(t.fg)
                    .child(title),
            )
            .child(close)
            .into_any_element()
    }

    /// The preview pane right of the list: the cursor row's picture, title, where, Go / Move here.
    fn classic_pane(&self, e: Option<&Entry>, item: Option<&DockItem>, cx: &mut Context<Self>) -> gpui::Div {
        let t = theme(cx).clone();
        let mark = match item {
            Some(i) => app_mark(i, true, geom::PANE_MARK, cx),
            None => icon(Icon::Window, geom::PANE_MARK).text_color(t.fg_muted).into_any_element(),
        };
        let pic = div()
            .w(px(geom::PANE_W))
            .h(px(geom::PANE_H))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .bg(t.surface_2)
            .border_1()
            .border_color(t.accent)
            .rounded(t.radius_control)
            .child(picture(e.and_then(|e| self.thumbs.image(e.id)), mark, geom::PANE_W - 2.0, geom::PANE_H - 2.0));
        let col = div().w(px(geom::PANE_W)).flex_none().flex().flex_col().gap(px(8.)).child(pic);
        let Some(e) = e else { return col };
        let id = e.id;
        let where_ = if e.here {
            format!("workspace {} · here", model::chip(e.number))
        } else {
            format!("workspace {}", model::chip(e.number))
        };
        let here = e.here;
        col.child(
            div()
                .font_family(t.font_sans.clone())
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.fg)
                .line_clamp(2)
                .child(e.title.clone()),
        )
        .child(
            div()
                .truncate()
                .font_family(t.font_mono.clone())
                .text_size(px(10.5))
                .text_color(t.fg_muted)
                .child(self.app_id().to_string()),
        )
        .child(label(where_, cx).text_size(px(9.5)))
        .child(
            div()
                .flex()
                .gap(px(6.))
                .mt(px(4.))
                .child(button_small("dock-windows-go", "Go", ButtonKind::Primary, cx).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| this.go(id, cx),
                )))
                .when(!here, |d| {
                    d.child(button_small("dock-windows-move", "Move here", ButtonKind::Secondary, cx).on_click(
                        cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.refocus(window, cx);
                            this.move_here(id, cx);
                        }),
                    ))
                }),
        )
    }
}

/// The selected card's 1 px accent ring outside its border.
fn ring(color: gpui::Hsla) -> Vec<gpui::BoxShadow> {
    vec![gpui::BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.),
        inset: false,
    }]
}

impl DockWindowsPanel {
    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let root = div().size_full().relative();
        let Some(target) = self.target.clone() else { return root };
        self.scale = window.scale_factor();
        let t = theme(cx).clone();
        let entries = self.classic_entries(cx);
        if entries.is_empty() {
            // every window closed: nothing left to pick from
            if self.open {
                self.close(cx);
            }
            return root;
        }

        // Above the button like the other popups out of the bar (a little higher: the caret).
        let output = self.ctx.shell.modal_display(cx);
        let output_w: f32 = output.as_ref().map_or(1920.0, |d| d.size().width.into());
        let margin = if t.layout == LayoutVariant::Floating { f32::from(t.gap) } else { 0.0 };
        let bottom = f32::from(t.bar_h) + margin + geom::PREVIEW_GAP;
        let width = match self.mode {
            Mode::Cards => cards_width(entries.len()),
            Mode::List => geom::LIST_W,
        };
        let width = width.min(output_w - 2.0 * margin);
        let centre = target.icon.map_or(output_w / 2.0, |a| f32::from(a.origin.x + a.size.width / 2.0));
        let left = (centre - width / 2.0).clamp(margin, (output_w - width - margin).max(margin));
        let caret_x = centre.clamp(left + geom::CARET + 8.0, left + width - geom::CARET - 8.0);

        let body = match self.mode {
            Mode::Cards => self.classic_cards(&entries, cx),
            Mode::List => self.classic_list(&entries, cx),
        };
        let bounds = self.card.clone();
        let card = div()
            .id("dock-windows")
            .absolute()
            .left(px(left))
            .bottom(px(bottom))
            .w(px(width))
            .bg(t.surface)
            .border_1()
            .border_color(t.line)
            .rounded(t.radius_panel)
            .shadow(t.shadow_overlay())
            .occlude()
            .font_family(t.font_sans.clone())
            .text_color(t.fg)
            .child(body)
            .child(canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {}).absolute().top_0().left_0().size_full());

        // The caret under the card: the lower half of a 10 px diamond on the bottom border.
        let (surface, line) = (t.surface, t.line);
        let caret = canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let (x, y, h) = (b.origin.x + b.size.width / 2.0, b.origin.y + px(0.5), px(geom::CARET));
                let mut fill = PathBuilder::fill();
                fill.move_to(point(x - h, b.origin.y));
                fill.line_to(point(x + h, b.origin.y));
                fill.line_to(point(x, y + h));
                fill.close();
                if let Ok(p) = fill.build() {
                    window.paint_path(p, surface);
                }
                let mut edge = PathBuilder::stroke(px(1.));
                edge.move_to(point(x - h, y));
                edge.line_to(point(x, y + h));
                edge.line_to(point(x + h, y));
                if let Ok(p) = edge.build() {
                    window.paint_path(p, line);
                }
            },
        )
        .absolute()
        .left(px(caret_x - geom::CARET - 1.0))
        .bottom(px(bottom - geom::CARET - 1.0))
        .w(px(2.0 * geom::CARET + 2.0))
        .h(px(geom::CARET + 2.0));

        // The stand-in over the dock button (the bar is under this surface).
        let stand_in = target.icon.map(|b| {
            div()
                .id("dock-windows-button")
                .absolute()
                .left(b.origin.x)
                .top(b.origin.y)
                .w(b.size.width)
                .h(b.size.height)
                .occlude()
                .cursor_pointer()
                .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                    if ev.standard_click() {
                        this.cycle(1, cx);
                    }
                }))
                .on_aux_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                    if ev.is_middle_click() {
                        this.new_window(cx);
                    } else if ev.is_right_click()
                        && let Some(t) = this.target.clone()
                    {
                        menu::begin(menu::MenuTarget::new(&t.item, t.display), t.icon, &this.ctx.shell, cx);
                    }
                }))
                .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                    let steps = scroll_steps(ev, &mut this.scroll_acc);
                    if steps != 0 {
                        this.cycle(steps, cx);
                    }
                }))
        });

        // Every pointer move on the surface (also over the occluding card).
        let this = cx.entity().downgrade();
        let tracker = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let this = this.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        this.update(cx, |this, cx| this.pointer_moved(ev.position, cx)).ok();
                    }
                });
            },
        )
        .absolute()
        .size_0();

        // Cards take the keys on the root; the list's field has them (a click elsewhere in
        // the list gives them back to it, see `refocus`).
        root.when(self.mode == Mode::Cards, |d| d.track_focus(&self.focus))
            .key_context("DockWindows")
            .on_key_down(cx.listener(Self::on_key_down))
            .on_action(cx.listener(|this, _: &CloseRow, _, cx| {
                if let Some(id) = this.cursor_id(cx) {
                    this.close_window(id, cx);
                }
            }))
            .child(card)
            .child(caret)
            .children(stand_in)
            .child(tracker)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cards_popup_grows_with_its_cards() {
        // 4 cards: 4 × 176 + 3 × 10 + padding + border (board: "kitty · 4 windows")
        assert_eq!(cards_width(4), 4.0 * 176.0 + 30.0 + 24.0 + 2.0);
        // two cards are not narrower than the key hints
        assert!(cards_width(2) >= geom::CARDS_MIN_INNER_W + 26.0);
    }
}
