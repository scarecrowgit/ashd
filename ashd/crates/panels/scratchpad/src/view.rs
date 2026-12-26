//! Layout (board Scratchpad): the header, one scrolling column with the four sections, and the
//! command row fixed at the bottom. Every direct child of the column is one row (a section's
//! heading, a window, the thumbnails, a clipboard entry), so that the keyboard selection can be
//! scrolled into view by child index. The surface (shell-core) paints the fill, the hairline on
//! the left and the light.

use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use chrono::{Local, TimeZone as _};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Div, DragMoveEvent, ExternalDragPayload, ExternalPaths, FileDragPaths,
    Focusable as _, FontWeight, InteractiveElement as _, IntoElement, MouseButton, ObjectFit, ParentElement as _, Render,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, div, img, px,
};
use ashd_svc_clipboard::{Entry, Kind};
use ashd_tokens::metrics::{popup, radius};
use ashd_ui::{
    Icon, Theme, alpha, hover_ring, hovered, icon,
    kit::{self, KeyTone},
    mix, theme,
};

use crate::{
    FlashKind, ScratchpadPanel,
    images::{ImageFile, fnv_id},
    model::{self, HiddenWindow, ItemKey, Lists, age_label, clip_text, middle_cut, shelf_size},
    shelf::ShelfFile,
};

/// Rows of windows and files, and of the clipboard (`.thing`).
const ROW_H: f32 = 44.0;
const CLIP_H: f32 = 36.0;
const THUMB_H: f32 = 58.0;
const DROP_H: f32 = 52.0;
const COMMAND_H: f32 = 56.0;
/// How far the plate of the selected row stands out of the text column.
const PLATE_OUT: f32 = 12.0;
/// Characters a tooltip has room for inside the panel.
const TIP_CHARS: usize = 40;

const ROW: &str = "scratchpad-row";

// ── drag and drop ─────────────────────────────────────────────────────────────

/// A file (shelf entry, screenshot, copied image) being dragged; past the panel's edge it
/// becomes a Wayland file drag (`text/uri-list`).
#[derive(Clone)]
pub(crate) struct FileDrag {
    path: PathBuf,
    is_dir: bool,
    name: String,
}

impl FileDrag {
    fn payload(&self) -> Option<ExternalDragPayload> {
        Some(ExternalDragPayload::Files(FileDragPaths::new([(self.path.clone(), self.is_dir)])))
    }
}

/// A hidden window's row being dragged (released outside the panel = unhide).
#[derive(Clone)]
pub(crate) struct WindowDrag(pub(crate) u64);

/// What follows the pointer inside the panel while something is dragged.
pub(crate) struct DragGhost {
    pub(crate) icon: Icon,
    pub(crate) text: SharedString,
    /// What letting go does; never cut.
    pub(crate) hint: Option<&'static str>,
}

impl Render for DragGhost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl DragGhost {
    pub(crate) fn render_lumen(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx);
        div()
            .max_w(px(280.))
            .h(px(32.))
            .px(px(11.))
            .flex()
            .items_center()
            .gap(px(8.))
            .bg(t.surface)
            .border_1()
            .border_color(t.line_2)
            .rounded(px(radius::row()))
            .child(icon(self.icon, 16.).flex_none().text_color(t.fg_muted))
            .child(kit::clip(kit::small(self.text.clone(), cx).text_color(t.strong)))
            .children(self.hint.map(|h| kit::meta(h, cx).flex_none().whitespace_nowrap()))
    }
}

pub(crate) fn ghost(icon: Icon, text: impl Into<SharedString>, hint: Option<&'static str>, cx: &mut App) -> gpui::Entity<DragGhost> {
    let text = text.into();
    cx.new(|_| DragGhost { icon, text, hint })
}

/// Make `el` a file drag source: a ghost inside the panel, a real file drag outside it.
pub(crate) fn file_drag(el: Stateful<Div>, path: PathBuf, is_dir: bool, name: String) -> Stateful<Div> {
    let ic = if is_dir { Icon::Folder } else if crate::images::is_image(&path) { Icon::Image } else { Icon::File };
    el.on_drag(FileDrag { path, is_dir, name }, move |d: &FileDrag, _, _, cx| ghost(ic, d.name.clone(), None, cx))
        .external_drag_payload(|d: &FileDrag, _, _| d.payload())
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ── data ──────────────────────────────────────────────────────────────────────

/// What one render works from: the lists, the keyboard order and the selection.
pub(crate) struct Data {
    pub lists: Lists,
    pub items: Vec<ItemKey>,
    pub selected: Option<usize>,
}

impl Data {
    fn is_selected(&self, key: &ItemKey) -> bool {
        self.selected.and_then(|i| self.items.get(i)) == Some(key)
    }
}

/// The rows of the column and which of them holds the selected item.
#[derive(Default)]
struct Rows {
    rows: Vec<AnyElement>,
    selected: Option<usize>,
}

impl Rows {
    /// `el` between the panel's side paddings.
    fn push(&mut self, el: impl IntoElement, holds_selection: bool) {
        self.push_full(div().px(px(popup::PAD)).child(el), holds_selection);
    }

    fn push_full(&mut self, el: Div, holds_selection: bool) {
        if holds_selection {
            self.selected = Some(self.rows.len());
        }
        self.rows.push(el.w_full().flex_none().into_any_element());
    }
}

impl ScratchpadPanel {
    pub(crate) fn data(&self, cx: &App) -> Data {
        let niri = self.ctx.services.niri.state.read(cx);
        let apps = self.ctx.services.apps.state.read(cx);
        let clip = self.ctx.services.clipboard.state.read(cx);
        let lists = Lists {
            windows: model::hidden_windows(niri, &apps.apps, &self.hidden_since, std::time::Instant::now()),
            shelf: self.shelf_files.clone(),
            shots: self.files.iter().take(model::MAX_SHOTS).cloned().collect(),
            clips: clip.entries.iter().take(model::MAX_CLIPS).cloned().collect(),
        };
        let items = model::items(&lists);
        let selected = self.selected.as_ref().and_then(|k| items.iter().position(|i| i == k));
        Data { lists, items, selected }
    }
}

impl Render for ScratchpadPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl ScratchpadPanel {
    pub(crate) fn render_lumen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.ensure_open(window, cx);
        self.tips.begin();
        let t = theme(cx).clone();
        let d = self.data(cx);

        let mut out = Rows::default();
        self.windows_section(&d, &t, &mut out, cx);
        self.shelf_section(&d, &t, &mut out, cx);
        self.shots_section(&d, &t, &mut out, cx);
        self.clipboard_section(&d, &t, &mut out, cx);
        if std::mem::take(&mut self.scroll_pending)
            && let Some(ix) = out.selected
        {
            self.scroll.scroll_to_item(ix);
        }

        div()
            .id("scratchpad")
            .key_context("Scratchpad")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font_family(t.font_sans.clone())
            .text_color(t.fg)
            // A window's row dragged past the panel's edge and released there comes back.
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<WindowDrag>, _, cx| {
                let outside = !ev.bounds.contains(&ev.event.position);
                this.window_drag_moved(ev.drag(cx).0, outside, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.window_drag_released(false, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.window_drag_released(true, cx)))
            .relative()
            .child(kit::head("Scratchpad", cx).children(self.hints.panel.clone().map(|k| kit::keycap(k, KeyTone::Subtle, cx))))
            .child(
                div()
                    .id("scratchpad-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .children(out.rows),
            )
            .child(self.command_row(&t, cx))
            .child(self.drop_zone(&t, cx))
    }
}

// ── pieces ────────────────────────────────────────────────────────────────────

/// A section begins: a hairline over the whole width, its name and its links (28 high).
fn section(name: &str, links: Vec<AnyElement>, t: &Theme, cx: &App) -> Div {
    div().border_t_1().border_color(t.line).pt(px(14.)).px(px(popup::PAD)).child(
        div()
            .h(px(28.))
            .flex()
            .items_center()
            .gap(px(14.))
            .child(kit::label(name.to_string(), cx))
            .child(div().flex_1())
            .children(links),
    )
}

/// A section with nothing in it says so in one line.
fn nothing(text: &'static str, t: &Theme, cx: &App) -> Div {
    kit::body(text, cx).text_color(t.fg_muted).pt(px(8.)).pb(px(10.))
}

/// The frame of a row: the plate of the selected one does not move the text.
fn row(id: impl Into<gpui::ElementId>, h: f32, selected: bool, t: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .group(ROW)
        .relative()
        .w_full()
        .h(px(h))
        .flex()
        .items_center()
        .gap(px(12.))
        .cursor_pointer()
        .when(selected, |d| {
            d.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(-PLATE_OUT))
                    .right(px(-PLATE_OUT))
                    .rounded(px(radius::row()))
                    .bg(t.surface_2),
            )
        })
}

/// Buttons at the right end of a row, over what is there: under the pointer or on the selected
/// row. They keep their presses to themselves.
fn row_buttons(selected: bool, buttons: Vec<kit::Button>, t: &Theme) -> Div {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .right(px(-6.))
        .pl(px(8.))
        .flex()
        .items_center()
        .bg(if selected { t.surface_2 } else { t.bg })
        .when(!selected, |d| d.opacity(0.).group_hover(ROW, |s| s.opacity(1.)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(buttons.into_iter().map(|b| b.focusable(false)))
}

fn flash_text(kind: FlashKind, t: &Theme, cx: &App) -> Div {
    let text = match kind {
        FlashKind::Copied => "copied",
        FlashKind::Opened => "opened",
    };
    kit::small(text, cx).text_color(t.strong).flex_none()
}

/// "14:20", "yesterday", "12 Nov": when a picture was taken.
fn taken(ms: u64) -> String {
    let Some(at) = Local.timestamp_millis_opt(ms as i64).single() else { return String::new() };
    let days = Local::now().date_naive().signed_duration_since(at.date_naive()).num_days();
    match days {
        0 => at.format("%H:%M").to_string(),
        1 => "yesterday".into(),
        _ => at.format("%-d %b").to_string(),
    }
}

impl ScratchpadPanel {
    fn flashing(&self, key: &ItemKey) -> Option<FlashKind> {
        self.flash.as_ref().filter(|(k, _)| k == key).map(|(_, kind)| *kind)
    }

    /// The whole panel takes files dragged in from other applications. Invisible until files
    /// hover it; it does not block the pointer (no listeners but the drop ones).
    fn drop_zone(&self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("scratchpad-drop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .opacity(0.)
            .drag_over::<ExternalPaths>(|s, _, _, _| s.opacity(1.))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| this.drop_files(paths.paths(), cx)))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .bg(alpha(t.bg, 0.86))
            .border_1()
            .border_color(t.line_3)
            .child(icon(Icon::Download, 20.).text_color(t.strong).mb(px(8.)))
            .child(kit::lead("Drop to keep on the shelf", cx))
            .child(kit::small("The files stay where they are.", cx))
            .into_any_element()
    }

    /// `> Run in a terminal`.
    fn command_row(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        div()
            .h(px(COMMAND_H))
            .px(px(popup::PAD))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .border_t_1()
            .border_color(t.line)
            .cursor_text()
            // The whole row is the field, for the pointer and for Tab.
            .track_focus(&self.input.focus_handle(cx).tab_stop(true))
            .child(kit::mono(">", cx).text_color(t.strong).flex_none())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family(t.font_mono.clone())
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(t.strong)
                    .child(self.input.clone()),
            )
            .children(self.note.clone().map(|n| kit::small(n, cx).flex_none()))
    }

    // ── hidden windows ────────────────────────────────────────────────────────

    fn windows_section(&self, d: &Data, t: &Theme, out: &mut Rows, cx: &mut Context<Self>) {
        out.push_full(section("Hidden windows", Vec::new(), t, cx), false);
        if d.lists.windows.is_empty() {
            out.push(nothing("Nothing is hidden.", t, cx), false);
        }
        for w in &d.lists.windows {
            let selected = d.is_selected(&ItemKey::Window(w.id));
            out.push(self.window_row(w, selected, t, cx), selected);
        }
        const HIDE: &str = "Hide the window in focus";
        let link: AnyElement = if self.hide_action(cx).is_some() {
            div()
                .id("scratchpad-hide")
                .relative()
                .child(kit::link("link", HIDE).on_click(cx.listener(|this, _, _, cx| this.hide_last_window(cx))))
                .when_some(self.hints.hide.clone(), |d, keys| self.tips.on(d, "scratchpad-hide", "Hide a window", Some(&keys)))
                .into_any_element()
        } else {
            // Nothing to hide: the words stay, the action is gone.
            kit::meta(HIDE, cx).pb(px(1.)).into_any_element()
        };
        out.push(div().flex().pt(px(8.)).pb(px(18.)).child(link), false);
    }

    /// A hidden window: glyph, title, app and since when. Click = unhide and focus.
    fn window_row(&self, w: &HiddenWindow, selected: bool, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let id = w.id;
        let (glyph, muted, strong) = (w.glyph, t.fg_muted, t.strong);
        let text = div()
            .flex_1()
            .min_w_0()
            .child(kit::clip(kit::body(w.title.clone(), cx)).font_weight(FontWeight::MEDIUM).text_color(strong))
            .child(kit::clip(kit::meta(w.sub(), cx)))
            .into_any_element();
        let dragged = self.window_drag.filter(|(w, _)| *w == id).map(|(_, outside)| outside);
        let close = kit::close_button(("scratchpad-win-close", id)).on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.close_window(id, cx);
        }));
        self.tips
            .on(row(("scratchpad-win", id), ROW_H, selected, t), ("scratchpad-win", id), "Click or drag out to bring it back", None)
            .on_click(cx.listener(move |this, _, _, cx| this.activate(ItemKey::Window(id), cx)))
            .on_drag(WindowDrag(id), {
                let title = w.title.clone();
                move |_: &WindowDrag, _, _, cx| ghost(glyph, title.clone(), Some("release outside"), cx)
            })
            .when_some(dragged, |d, outside| d.opacity(if outside { 0.35 } else { 0.6 }))
            .child(hovered("face", move |p| {
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(icon(glyph, 20.).flex_none().text_color(mix(muted, strong, p)))
                    .child(text)
            }))
            .child(row_buttons(selected, vec![close], t))
            .into_any_element()
    }

    // ── shelf ─────────────────────────────────────────────────────────────────

    fn shelf_section(&self, d: &Data, t: &Theme, out: &mut Rows, cx: &mut Context<Self>) {
        out.push_full(section("Shelf", Vec::new(), t, cx), false);
        for f in &d.lists.shelf {
            let selected = d.is_selected(&ItemKey::Shelf(f.path.clone()));
            out.push(self.shelf_row(f, selected, t, cx), selected);
        }
        // The box is always there: it says what the shelf is for.
        let drop = div()
            .h(px(DROP_H))
            .px(px(13.))
            .flex()
            .items_center()
            .border_1()
            .border_color(t.line)
            .rounded(px(radius::row()))
            .child(kit::meta("Drop files here to keep them at hand.", cx));
        out.push(div().pt(px(8.)).pb(px(18.)).child(drop), false);
    }

    /// A shelf file: glyph or thumbnail, name, size; click = copy, right click = open the
    /// folder, drag = the file, the cross = forget it.
    fn shelf_row(&self, f: &ShelfFile, selected: bool, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let key = ItemKey::Shelf(f.path.clone());
        let (fg, muted, strong) = (t.fg, t.fg_muted, t.strong);
        let glyph = if f.is_dir { Icon::Folder } else { Icon::File };
        let thumb = f.thumb.clone();
        let name = f.name.clone();
        let trailing = match self.flashing(&key) {
            Some(kind) => flash_text(kind, t, cx),
            None => kit::num(shelf_size(f), cx).text_color(t.subtle),
        };
        let (open_path, rm_path) = (f.path.clone(), f.path.clone());
        let forget = kit::close_button("forget").on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.remove_from_shelf(&rm_path, cx);
        }));
        file_drag(row(("scratchpad-shelf", fnv_id(&f.path)), ROW_H, selected, t), f.path.clone(), f.is_dir, f.name.clone())
            .map(|d| {
                let path = middle_cut(&f.path.display().to_string(), TIP_CHARS);
                self.tips.on(d, ("scratchpad-shelf", fnv_id(&f.path)), path, None)
            })
            .on_click(cx.listener(move |this, _, _, cx| this.activate(key.clone(), cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| this.open_shelf_location(&open_path, cx)))
            .child(hovered("face", move |p| {
                let lead: AnyElement = match thumb {
                    Some(thumb) => div()
                        .size(px(20.))
                        .flex_none()
                        .rounded(px(radius::by([3., 2., 0.])))
                        .overflow_hidden()
                        .child(
                            img(thumb)
                                .size_full()
                                .rounded(px(radius::by([3., 2., 0.])))
                                .object_fit(ObjectFit::Cover)
                                .with_fallback(move || icon(Icon::File, 20.).text_color(muted).into_any_element()),
                        )
                        .into_any_element(),
                    None => icon(glyph, 20.).flex_none().text_color(mix(muted, strong, p)).into_any_element(),
                };
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(mix(fg, strong, p))
                    .child(lead)
                    .child(kit::clip(div()).flex_1().child(name))
            }))
            .child(trailing.relative())
            .when(self.flash.as_ref().is_none_or(|(k, _)| *k != ItemKey::Shelf(f.path.clone())), |d| {
                d.child(row_buttons(selected, vec![forget], t))
            })
            .into_any_element()
    }

    // ── screenshots ───────────────────────────────────────────────────────────

    fn shots_section(&self, d: &Data, t: &Theme, out: &mut Rows, cx: &mut Context<Self>) {
        let folder = kit::link("scratchpad-open-shots", "Open folder")
            .on_click(cx.listener(|this, _, _, cx| this.open_screenshots_folder(cx)))
            .into_any_element();
        out.push_full(section("Screenshots", vec![folder], t, cx), false);
        if d.lists.shots.is_empty() {
            out.push(div().pb(px(6.)).child(nothing("No screenshots yet.", t, cx)), false);
            return;
        }
        let mut cells = div().flex().gap(px(8.)).pt(px(6.)).pb(px(20.));
        let mut holds = false;
        for i in 0..model::MAX_SHOTS {
            cells = match d.lists.shots.get(i) {
                Some(f) => {
                    let selected = d.is_selected(&ItemKey::Shot(f.path.clone()));
                    holds |= selected;
                    cells.child(self.shot_cell(f, selected, t, cx))
                }
                None => cells.child(div().flex_1().min_w_0()),
            };
        }
        out.push(cells, holds);
    }

    /// A thumbnail. Click = copy, right click = open the folder, drag = the file.
    fn shot_cell(&self, f: &ImageFile, selected: bool, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let key = ItemKey::Shot(f.path.clone());
        let flash = self.flashing(&key);
        let muted = t.fg_muted;
        let r = px(radius::key());
        let when = taken(f.modified_ms);
        let tip = match f.dims {
            Some((w, h)) => format!("{when}, {w} × {h}"),
            None => format!("{when}, {}", middle_cut(&f.name, TIP_CHARS - 12)),
        };
        let dir = f.path.parent().map(Path::to_path_buf);
        file_drag(div().id(("scratchpad-shot", fnv_id(&f.path))), f.path.clone(), false, f.name.clone())
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(THUMB_H))
            .border_1()
            .border_color(if selected { t.line_3 } else { t.line })
            .rounded(r)
            .overflow_hidden()
            .bg(t.surface)
            .cursor_pointer()
            .map(|d| self.tips.on(d, ("scratchpad-shot", fnv_id(&f.path)), tip, None))
            .on_click(cx.listener(move |this, _, _, cx| this.activate(key.clone(), cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    if let Some(dir) = &dir {
                        this.open_path(dir, cx);
                    }
                }),
            )
            .child(
                img(f.thumb.clone().unwrap_or_else(|| f.path.clone()))
                    .size_full()
                    .rounded(px((radius::key() - 1.).max(0.)))
                    .object_fit(ObjectFit::Cover)
                    .with_fallback(move || {
                        div().size_full().flex().items_center().justify_center().child(icon(Icon::Image, 16.).text_color(muted)).into_any_element()
                    }),
            )
            .when(!selected, |d| d.child(hover_ring(t.line_3, px(1.), r)))
            .when_some(flash, |d, kind| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(t.scrim_capture())
                        .child(flash_text(kind, t, cx)),
                )
            })
            .into_any_element()
    }

    // ── clipboard ─────────────────────────────────────────────────────────────

    fn clipboard_section(&self, d: &Data, t: &Theme, out: &mut Rows, cx: &mut Context<Self>) {
        let mut links = Vec::new();
        if !d.lists.clips.is_empty() {
            let text = if self.clear_armed { "Click again to clear" } else { "Clear" };
            links.push(
                kit::link("scratchpad-clip-clear", text)
                    .on_click(cx.listener(|this, _, _, cx| this.clear_history(cx)))
                    .into_any_element(),
            );
        }
        links.push(
            div()
                .id("scratchpad-clip-all")
                .relative()
                .child(kit::link("link", "Show all").on_click(cx.listener(|this, _, _, cx| this.open_clipboard_manager(cx))))
                .when_some(self.hints.clipboard.clone(), |d, keys| self.tips.on(d, "scratchpad-clip-all", "Clipboard", Some(&keys)))
                .into_any_element(),
        );
        out.push_full(section("Clipboard", links, t, cx), false);
        if d.lists.clips.is_empty() {
            let available = self.ctx.services.clipboard.state.read(cx).available;
            let text = if available { "Nothing is copied yet." } else { "The clipboard history is unavailable." };
            out.push(nothing(text, t, cx), false);
        }
        let now = now_ms();
        for e in &d.lists.clips {
            let selected = d.is_selected(&ItemKey::Clip(e.id));
            out.push(self.clip_row(e, selected, now, t, cx), selected);
        }
        out.push_full(div().h(px(6.)), false);
    }

    /// A history row. Click = copy it; a copied image can be dragged out, right click opens it.
    fn clip_row(&self, e: &Entry, selected: bool, now: u64, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (id, pinned) = (e.id, e.pinned);
        let (fg, strong, text) = (t.fg, t.strong, clip_text(e));
        let flash = self.flashing(&ItemKey::Clip(id));
        let trailing = match flash {
            Some(kind) => flash_text(kind, t, cx),
            None => kit::meta(age_label(now, e.copied_at), cx).flex_none(),
        };
        let pin = kit::icon_button("pin", Icon::Pin).ghost().tiny().on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.toggle_pin(id, pinned, cx);
        }));
        let delete = kit::close_button("delete").on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.delete_clip(id, cx);
        }));
        let el = row(("scratchpad-clip", id), CLIP_H, selected, t);
        let el = match e.image.as_ref().filter(|_| e.kind == Kind::Image) {
            Some(i) => file_drag(el, i.path.clone(), false, text.clone())
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| this.open_clip_image(id, cx))),
            None => el,
        };
        let mono = t.font_mono.clone();
        el.on_click(cx.listener(move |this, _, _, cx| this.activate(ItemKey::Clip(id), cx)))
            .child(hovered("face", move |p| {
                kit::clip(div())
                    .relative()
                    .flex_1()
                    .font_family(mono)
                    .text_size(px(13.))
                    .line_height(px(CLIP_H))
                    .text_color(mix(fg, strong, p))
                    .child(text)
            }))
            .when(pinned, |d| d.child(icon(Icon::Pin, 12.).relative().flex_none().text_color(t.fg_muted)))
            .child(trailing.relative())
            .when(flash.is_none(), |d| d.child(row_buttons(selected, vec![pin, delete], t)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn when_a_picture_was_taken() {
        let ms = |ago_days: i64| (Local::now() - chrono::Duration::days(ago_days)).timestamp_millis() as u64;
        assert_eq!(taken(ms(1)), "yesterday");
        assert_eq!(taken(ms(0)).len(), 5, "the time");
        assert!(taken(ms(40)).contains(' '), "the day");
    }
}
