//! The old scratchpad (docs/design/pages/desk-05 "stack"): a fixed top block (title, search field)
//! above one scrolling column of rows. Every direct child of the column is one row (a section
//! header, a divider, a card row, a thumbnail row, a clipboard row), so the keyboard selection can
//! be scrolled into view by child index and the first five rows can fade in with a 60 ms stagger.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Context, Div, DragMoveEvent, ExternalPaths, InteractiveElement as _,
    IntoElement, MouseButton, ObjectFit, ParentElement as _, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Window, div, img, px,
};
use ashd_svc_clipboard::{Entry, Kind};
use ashd_tokens::{metrics, motion};
use ashd_ui::{
    Icon, Theme, alpha, anim, app_icon, color, hline, hover_ring, hover_wash, icon, label, rich_row, rich_row_text, theme, title,
};

use super::model::{self, Card, ImageItem, Lists, age_label, age_secs, clip_text, image_meta, shelf_meta};
use crate::{
    FlashKind, ScratchpadPanel,
    model::ItemKey,
    shelf::ShelfFile,
    view::{DragGhost, WindowDrag, file_drag, ghost},
};

const PAD: f32 = 16.0;
const SECTION_GAP: f32 = 14.0;
const ROW_GAP: f32 = 8.0;
/// Between clipboard rows (desk-05: `gap: 2px`).
const LIST_GAP: f32 = 2.0;
const FIELD_H: f32 = metrics::INPUT_H;
const THUMB_H: f32 = 60.0;
/// The first rows fade in one after the other (docs/design TOKENS.md §9: scratchpad stagger 60).
const STAGGER_MS: u64 = 60;
const STAGGER_ROWS: usize = 5;

// ── drag and drop ─────────────────────────────────────────────────────────────

impl DragGhost {
    pub(crate) fn render_classic(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx);
        let text = match self.hint {
            Some(hint) => SharedString::from(format!("{} — {hint}", self.text)),
            None => self.text.clone(),
        };
        div()
            .max_w(px(220.))
            .h(px(26.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .bg(t.surface_2)
            .border_1()
            .border_color(t.accent)
            .rounded(t.radius_control)
            .shadow_md()
            .font_family(t.font_sans.clone())
            .text_size(px(metrics::type_scale::LABEL.0))
            .text_color(t.fg)
            .child(icon(self.icon, 12.).text_color(t.fg_muted))
            .child(div().min_w_0().truncate().child(text))
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// What one render works from: the lists after the search, the keyboard order and the selection.
pub(crate) struct Data {
    pub lists: Lists,
    pub items: Vec<ItemKey>,
    pub selected: Option<usize>,
    pub query: String,
}

impl Data {
    fn selected_key(&self) -> Option<&ItemKey> {
        self.selected.and_then(|i| self.items.get(i))
    }

    fn is_selected(&self, key: &ItemKey) -> bool {
        self.selected_key() == Some(key)
    }
}

/// One scroll row and whether it holds the selected item.
struct Rows {
    /// Each row with the space below it.
    rows: Vec<(AnyElement, f32)>,
    selected: Option<usize>,
}

impl Rows {
    fn new() -> Self {
        Self { rows: Vec::new(), selected: None }
    }

    fn push(&mut self, el: impl IntoElement, holds_selection: bool) {
        if holds_selection {
            self.selected = Some(self.rows.len());
        }
        self.rows.push((el.into_any_element(), ROW_GAP));
    }

    /// A row that sits close to the next one (the 2 px list gap of the clipboard rows).
    fn push_tight(&mut self, el: impl IntoElement, holds_selection: bool) {
        self.push(el, holds_selection);
        if let Some(last) = self.rows.last_mut() {
            last.1 = LIST_GAP;
        }
    }
}

impl ScratchpadPanel {
    /// The lists, order and selection for the current search.
    pub(crate) fn classic_data(&self, cx: &App) -> Data {
        let niri = self.ctx.services.niri.state.read(cx);
        let apps = self.ctx.services.apps.state.read(cx);
        let clip = self.ctx.services.clipboard.state.read(cx);
        let query = self.classic.search.read(cx).text().to_string();
        let windows = model::cards(niri, &apps.apps, &self.hidden_since, std::time::Instant::now());
        let images = model::merge_images(&clip.entries, &self.files, model::MAX_IMAGES);
        let lists = model::filter(&query, windows, self.shelf_files.clone(), images, &clip.entries);
        let items = model::items(&lists);
        let selected = model::selection(&items, self.selected.as_ref(), !query.trim().is_empty());
        Data { lists, items, selected, query }
    }

    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.ensure_open(window, cx);
        self.tips.begin();
        let t = theme(cx).clone();
        let d = self.classic_data(cx);
        let focused = self.classic.search.read(cx).is_focused(window);

        let Rows { rows, selected } = self.stack_rows(&d, &t, cx);
        if std::mem::take(&mut self.scroll_pending)
            && let Some(ix) = selected
        {
            self.scroll.scroll_to_item(ix);
        }
        let seq = self.classic.open_seq;
        let rows = rows.into_iter().enumerate().map(|(ix, (row, gap))| stagger(row, gap, ix, seq));

        let top = div()
            .flex_none()
            .px(px(PAD))
            .pt(px(PAD))
            .flex()
            .flex_col()
            .gap(px(SECTION_GAP))
            .child(self.render_title(cx))
            .child(self.render_search(&t, focused, cx))
            .child(divider(cx));

        div()
            .id("scratchpad")
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font_family(t.font_sans.clone())
            .text_color(t.fg)
            // Typing goes to the search field wherever in the panel the click was.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    use gpui::Focusable as _;
                    this.classic.search.focus_handle(cx).focus(window, cx);
                }),
            )
            // A window card dragged past the panel's edge and released there comes back.
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<WindowDrag>, _, cx| {
                let outside = !ev.bounds.contains(&ev.event.position);
                this.window_drag_moved(ev.drag(cx).0, outside, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.window_drag_released(false, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.window_drag_released(true, cx)))
            .relative()
            .child(top)
            .child(
                div()
                    .id("scratchpad-scroll")
                    .flex_1()
                    .min_h_0()
                    .px(px(PAD))
                    .pb(px(PAD))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            .child(self.classic_drop_zone(&t, cx))
    }
}

/// Fade the first rows in with a staggered start (an 80 ms fade under reduced motion).
fn stagger(row: AnyElement, gap: f32, ix: usize, seq: u64) -> AnyElement {
    if ix >= STAGGER_ROWS {
        return div().w_full().flex_none().mb(px(gap)).child(row).into_any_element();
    }
    let delay = if anim::reduced_motion() { 0 } else { ix as u64 * STAGGER_MS };
    let dur = anim::duration_ms(motion::DUR_BASE);
    let total = delay + dur;
    div()
        .w_full()
        .flex_none()
        .mb(px(gap))
        .child(row)
        .with_animation(("scratchpad-in", seq * 8 + ix as u64), Animation::new(Duration::from_millis(total)), move |el, t| {
            let p = ((t * total as f32 - delay as f32) / dur as f32).clamp(0., 1.);
            el.opacity(anim::ease_standard(p))
        })
        .into_any_element()
}

fn divider(cx: &App) -> Div {
    hline(cx).w_auto().mx(px(-PAD))
}

/// A section divider inside the scroll column (full bleed, `line` colour).
fn section_divider(cx: &App) -> Div {
    divider(cx).my(px(SECTION_GAP - ROW_GAP))
}

/// 24 px ghost icon button (header actions).
fn ghost_icon(id: impl Into<gpui::ElementId>, ic: Icon, tint: gpui::Hsla, cx: &App) -> Stateful<Div> {
    let t = theme(cx);
    let hover = t.surface_2;
    div()
        .id(id)
        .size(px(24.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(t.radius_control)
        .cursor_pointer()
        .child(hover_wash(hover, Some(t.line), t.radius_control))
        .child(icon(ic, 13.).text_color(tint))
}

/// `Windows  4 hidden ········ [actions]` (24 high).
fn section_header(name: &str, sub: String, actions: Vec<AnyElement>, cx: &App) -> Div {
    let t = theme(cx);
    div()
        .h(px(24.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .mb(px(SECTION_GAP - ROW_GAP))
        .child(label(name.to_string(), cx).text_color(t.fg))
        .child(label(sub, cx))
        .child(div().flex_1())
        .children(actions)
}

/// A muted line for a section with nothing to show.
fn empty_row(text: impl Into<SharedString>, hint: Option<String>, cx: &App) -> Div {
    let t = theme(cx);
    div()
        .px(px(10.))
        .py(px(8.))
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(div().text_size(px(metrics::type_scale::UI.0)).text_color(t.fg_muted).child(text.into()))
        .children(hint.map(|h| label(h, cx).text_color(alpha(t.fg_muted, 0.75))))
}

impl ScratchpadPanel {
    // ── drop zone ─────────────────────────────────────────────────────────────

    /// The whole panel takes files dragged in from other applications. Invisible until
    /// files hover it; it does not block the pointer (no listeners but the drop ones).
    fn classic_drop_zone(&self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (accent, bg) = (t.accent, alpha(t.bg, 0.86));
        div()
            .id("scratchpad-drop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .p(px(8.))
            .opacity(0.)
            .drag_over::<ExternalPaths>(|s, _, _, _| s.opacity(1.))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| this.drop_files(paths.paths(), cx)))
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .bg(bg)
                    .border_2()
                    .border_color(accent)
                    .rounded(t.radius_control)
                    .child(icon(Icon::Download, 22.).text_color(accent))
                    .child(div().text_size(px(metrics::type_scale::UI.0)).text_color(t.fg).child("Drop to keep on the shelf"))
                    .child(label("files stay where they are; drag them out again", cx)),
            )
            .into_any_element()
    }

    // ── top block ─────────────────────────────────────────────────────────────

    fn render_title(&self, cx: &App) -> Div {
        div()
            .h(px(20.))
            .flex()
            .items_center()
            .justify_between()
            .child(title("Scratchpad", cx))
            .children(self.hints.panel.clone().map(|k| label(k, cx)))
    }

    fn render_search(&self, t: &Theme, focused: bool, cx: &App) -> Div {
        div()
            .h(px(FIELD_H))
            .px(px(10.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .border_1()
            .border_color(if focused { t.accent } else { t.line })
            .rounded(t.radius_control)
            .child(icon(Icon::Search, 13.).text_color(t.fg_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .font_family(t.font_mono.clone())
                    .text_size(px(11.5))
                    .line_height(px(16.))
                    .text_color(t.fg)
                    .child(self.classic.search.clone()),
            )
            .children(self.hints.clipboard.clone().map(|k| label(k, cx)))
    }

    // ── the four sections ─────────────────────────────────────────────────

    fn stack_rows(&self, d: &Data, t: &Theme, cx: &mut Context<Self>) -> Rows {
        let mut out = Rows::new();
        self.classic_windows(d, t, &mut out, cx);
        out.push(section_divider(cx), false);
        self.classic_shelf(d, t, &mut out, cx);
        out.push(section_divider(cx), false);
        self.classic_images(d, t, &mut out, cx);
        out.push(section_divider(cx), false);
        self.classic_clipboard(d, t, &mut out, cx);
        out
    }

    // ── Windows ───────────────────────────────────────────────────────────────

    fn classic_windows(&self, d: &Data, t: &Theme, out: &mut Rows, cx: &mut Context<Self>) {
        let n = d.lists.windows.len();
        let plus = self
            .tip(ghost_icon("scratchpad-hide-focused", Icon::Plus, t.fg_muted, cx), "hide-focused", "Hide the focused window here", self.hints.hide.as_deref())
            .on_click(cx.listener(|this, _, _, cx| this.hide_last_window(cx)))
            .into_any_element();
        let count = if d.lists.total_windows == n { n.to_string() } else { format!("{n} of {}", d.lists.total_windows) };
        out.push(section_header("Windows", format!("{count} hidden"), vec![plus], cx), false);
        if d.lists.windows.is_empty() {
            out.push(self.windows_empty(d, cx), false);
            return;
        }
        let cols = 2;
        for chunk in d.lists.windows.chunks(cols) {
            let holds = chunk.iter().any(|w| d.is_selected(&ItemKey::Window(w.window.id)));
            let mut row = div().flex().gap(px(ROW_GAP));
            for w in chunk {
                row = row.child(self.window_card(w, d.is_selected(&ItemKey::Window(w.window.id)), t, cx));
            }
            for _ in chunk.len()..cols {
                row = row.child(div().flex_1().min_w_0());
            }
            out.push(row, holds);
        }
    }

    fn windows_empty(&self, d: &Data, cx: &App) -> Div {
        if d.lists.total_windows > 0 {
            return empty_row("No matches", Some(format!("nothing hidden matches “{}”", d.query.trim())), cx);
        }
        let how = match &self.hints.hide {
            Some(keys) => format!("hide the focused window with {}", keys.to_lowercase()),
            None => "hide the focused window with the + button".to_string(),
        };
        empty_row("No hidden windows", Some(how), cx)
    }

    /// A hidden window: app icon, title, app id, where it came from and for how long, and
    /// the faint three-line stand-in for a live thumbnail. Click = unhide and focus.
    fn window_card(&self, card: &Card, selected: bool, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let w = &card.window;
        let id = w.id;
        let (accent, line) = (t.accent, t.line);
        let glyph = match &card.icon_path {
            Some(p) => app_icon(Some(p), 14., cx),
            None => icon(card.glyph, 14.).text_color(t.fg_muted).into_any_element(),
        };
        let origin = match (&card.origin, w.age) {
            (Some(o), Some(a)) => Some(format!("from {o} · {}", age_secs(a.as_secs()))),
            (Some(o), None) => Some(format!("from {o}")),
            (None, Some(a)) => Some(format!("hidden {}", age_secs(a.as_secs()))),
            (None, None) => None,
        };
        let bar = |pct: f32| div().h(px(3.)).w(gpui::relative(pct)).bg(t.line);
        let dragged = self.window_drag.filter(|(w, _)| *w == id).map(|(_, outside)| outside);
        let close = self
            .tip(ghost_icon(("scratchpad-win-close", id), Icon::Close, t.fg_muted, cx).size(px(18.)), ("win-close", id), "Close this window", None)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.close_window(id, cx);
            }));
        div()
            .id(("scratchpad-win", id))
            .flex_1()
            .min_w_0()
            .p(px(10.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .bg(t.surface_2)
            .border_1()
            .border_color(if selected { t.accent } else { t.line })
            .rounded(t.radius_control)
            .cursor_pointer()
            .when(!selected, |d| d.child(hover_ring(alpha(accent, 0.55), px(1.), t.radius_control)))
            .active(move |s| s.border_color(line))
            .map(|d| self.tip(d, ("win", id), format!("{} — click or drag out of the panel to bring it back", w.title), None))
            .on_click(cx.listener(move |this, _, _, cx| this.activate(ItemKey::Window(id), cx)))
            .on_drag(WindowDrag(id), {
                let title = w.title.clone();
                move |_: &WindowDrag, _, _, cx| ghost(Icon::Window, title.clone(), Some("release outside"), cx)
            })
            .when_some(dragged, |d, outside| d.opacity(if outside { 0.35 } else { 0.6 }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(glyph)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(metrics::type_scale::UI.0))
                            .child(SharedString::from(w.title.clone())),
                    )
                    .child(close),
            )
            .child(
                div()
                    .truncate()
                    .font_family(t.font_mono.clone())
                    .text_size(px(10.))
                    .text_color(t.fg_muted)
                    .child(SharedString::from(w.app_id.clone())),
            )
            .child(div().flex().flex_col().gap(px(3.)).child(bar(0.9)).child(bar(0.64)).child(bar(0.78)))
            .children(origin.map(|o| label(o, cx).truncate()))
            .into_any_element()
    }

    // ── Shelf ─────────────────────────────────────────────────────────────────

    fn classic_shelf(&self, d: &Data, t: &Theme, out: &mut Rows, cx: &mut Context<Self>) {
        let n = d.lists.shelf.len();
        let count = if d.lists.total_shelf == n { n.to_string() } else { format!("{n} of {}", d.lists.total_shelf) };
        out.push(section_header("Shelf", count, Vec::new(), cx), false);
        if d.lists.shelf.is_empty() {
            let (text, hint) = if d.lists.total_shelf > 0 {
                ("No matches", format!("no shelf file matches “{}”", d.query.trim()))
            } else {
                ("Drop files here", "drag files in from any app, and out again".to_string())
            };
            out.push(empty_row(text, Some(hint), cx), false);
            return;
        }
        let now = now_ms();
        for f in &d.lists.shelf {
            let selected = d.is_selected(&ItemKey::Shelf(f.path.clone()));
            out.push_tight(self.classic_shelf_row(f, selected, now, t, cx), selected);
        }
    }

    /// A shelf file: thumbnail or glyph, name, size, age; click = copy, right click = open
    /// the folder, drag = the file, the cross = forget it.
    fn classic_shelf_row(&self, f: &ShelfFile, selected: bool, now: u64, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let key = ItemKey::Shelf(f.path.clone());
        let flash = self.flash.as_ref().filter(|(k, _)| *k == key).map(|(_, kind)| *kind);
        let muted = t.fg_muted;
        let glyph: AnyElement = match &f.thumb {
            Some(thumb) => div()
                .w(px(28.))
                .h(px(20.))
                .flex_none()
                .border_1()
                .border_color(t.line)
                .rounded(px(3.))
                .overflow_hidden()
                .bg(t.bg)
                .child(
                    img(thumb.clone())
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .with_fallback(move || icon(Icon::Image, 12.).text_color(muted).into_any_element()),
                )
                .into_any_element(),
            None => icon(if f.is_dir { Icon::Folder } else { Icon::File }, 14.).text_color(t.fg_muted).into_any_element(),
        };
        let trailing: AnyElement = match flash {
            Some(kind) => label(flash_text(kind), cx).text_color(t.accent).into_any_element(),
            None if selected => label(shelf_meta(f), cx).into_any_element(),
            None => label(age_label(now, f.added_ms), cx).into_any_element(),
        };
        let (click_key, open_path, rm_path) = (key.clone(), f.path.clone(), f.path.clone());
        let id = ("scratchpad-shelf", crate::images::fnv_id(&f.path));
        file_drag(rich_row(id, selected, cx), f.path.clone(), f.is_dir, f.name.clone())
            .when(selected, |d| d.border_color(t.line))
            .map(|d| {
                let text = format!("{} — click to copy, drag out to use it, right click opens the folder", f.path.display());
                self.tip(d, ("shelf", crate::images::fnv_id(&f.path)), text, None)
            })
            .on_click(cx.listener(move |this, _, _, cx| this.activate(click_key.clone(), cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| this.open_shelf_location(&open_path, cx)))
            .child(div().flex().flex_none().child(glyph))
            .child(rich_row_text(f.name.clone(), cx))
            .child(trailing)
            .child(
                ghost_icon(("scratchpad-shelf-rm", crate::images::fnv_id(&f.path)), Icon::Close, t.fg_muted, cx)
                    .size(px(20.))
                    .map(|d| self.tip(d, ("shelf-rm", crate::images::fnv_id(&f.path)), "Take it off the shelf (the file stays)", None))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.remove_from_shelf(&rm_path, cx);
                    })),
            )
            .into_any_element()
    }

    // ── Images ────────────────────────────────────────────────────────────────

    fn classic_images(&self, d: &Data, t: &Theme, out: &mut Rows, cx: &mut Context<Self>) {
        let folder = self
            .tip(ghost_icon("scratchpad-open-shots", Icon::Folder, t.fg_muted, cx), "open-shots", "Open the screenshots folder", None)
            .on_click(cx.listener(|this, _, _, cx| this.open_screenshots_folder(cx)))
            .into_any_element();
        out.push(section_header("Images", d.lists.images.len().to_string(), vec![folder], cx), false);
        if d.lists.images.is_empty() {
            let (text, hint) = if d.lists.total_images > 0 {
                ("No matches", format!("no image matches “{}”", d.query.trim()))
            } else {
                ("No recent images", "screenshots and copied images show up here".to_string())
            };
            out.push(empty_row(text, Some(hint), cx), false);
            return;
        }
        for (row_ix, chunk) in d.lists.images.chunks(3).enumerate() {
            let holds = chunk.iter().any(|i| d.is_selected(&i.key));
            let mut row = div().flex().gap(px(ROW_GAP));
            for (col, item) in chunk.iter().enumerate() {
                let selected = d.is_selected(&item.key);
                row = row.child(self.image_cell(row_ix * 3 + col, item, selected, t, cx));
            }
            for _ in chunk.len()..3 {
                row = row.child(div().flex_1().min_w_0());
            }
            out.push(row, holds);
        }
    }

    /// A 96×60 thumbnail with its name. Click = copy, right click = open the folder, drag =
    /// the file.
    fn image_cell(&self, ix: usize, item: &ImageItem, selected: bool, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (open_key, copy_key) = (item.key.clone(), item.key.clone());
        let flash = self.flash.as_ref().filter(|(k, _)| *k == item.key).map(|(_, kind)| *kind);
        let (accent, line) = (t.accent, t.line);
        let muted = t.fg_muted;
        let tip = {
            let meta = image_meta(item);
            if meta.is_empty() { item.name.clone() } else { format!("{} — {meta}", item.name) }
        };
        file_drag(div().id(("scratchpad-img", ix as u32)), item.path.clone(), false, item.name.clone())
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(5.))
            .cursor_pointer()
            .map(|d| self.tip(d, ("img", ix as u32), tip, None))
            .on_click(cx.listener(move |this, _, _, cx| this.activate(copy_key.clone(), cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| this.open_image_location(&open_key, cx)),
            )
            .child(
                div()
                    .relative()
                    .h(px(THUMB_H))
                    .w_full()
                    .border_1()
                    .border_color(if selected { accent } else { line })
                    .rounded(t.radius_control)
                    .overflow_hidden()
                    .bg(t.bg)
                    .when(!selected, |d| d.child(hover_ring(alpha(accent, 0.55), px(1.), t.radius_control)))
                    .child(
                        img(item.thumb.clone())
                            .size_full()
                            .object_fit(ObjectFit::Cover)
                            .with_fallback(move || icon(Icon::Image, 16.).text_color(muted).into_any_element()),
                    )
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
                                .bg(alpha(t.bg, 0.72))
                                .child(label(flash_text(kind), cx).text_color(accent)),
                        )
                    }),
            )
            .child(
                div()
                    .truncate()
                    .font_family(t.font_mono.clone())
                    .text_size(px(9.5))
                    .text_color(t.fg_muted)
                    .child(SharedString::from(item.name.clone())),
            )
            .into_any_element()
    }

    // ── Clipboard ─────────────────────────────────────────────────────────────

    fn classic_clipboard(&self, d: &Data, t: &Theme, out: &mut Rows, cx: &mut Context<Self>) {
        let armed = self.clear_armed;
        let more = self
            .tip(ghost_icon("scratchpad-clip-more", Icon::External, t.fg_muted, cx), "clip-more", "Open the clipboard manager", self.hints.clipboard.as_deref())
            .on_click(cx.listener(|this, _, _, cx| this.open_clipboard_manager(cx)))
            .into_any_element();
        let clear = self
            .tip(
                ghost_icon("scratchpad-clip-clear", Icon::Trash, if armed { t.err } else { t.fg_muted }, cx),
                "clip-clear",
                if armed { "Click again to clear the unpinned history" } else { "Clear clipboard history" },
                None,
            )
            .on_click(cx.listener(|this, _, _, cx| this.clear_history(cx)))
            .into_any_element();
        let sub = if armed { "click again to clear".to_string() } else { d.lists.total_clips.to_string() };
        out.push(section_header("Clipboard", sub, vec![more, clear], cx), false);
        if d.lists.clips.is_empty() {
            out.push(self.clipboard_empty(d, cx), false);
            return;
        }
        let now = now_ms();
        for e in &d.lists.clips {
            let selected = d.is_selected(&ItemKey::Clip(e.id));
            out.push_tight(self.classic_clip_row(e, selected, now, t, cx), selected);
        }
    }

    fn clipboard_empty(&self, d: &Data, cx: &App) -> Div {
        let st = self.ctx.services.clipboard.state.read(cx);
        if d.lists.total_clips > 0 {
            empty_row("No matches", Some(format!("nothing copied matches “{}”", d.query.trim())), cx)
        } else if !st.available {
            empty_row("Clipboard history is unavailable", Some("the compositor offers no data-control protocol".into()), cx)
        } else {
            empty_row("Clipboard is empty", Some("text, links and images you copy show up here".into()), cx)
        }
    }

    /// A 40 px history row. Click = copy it (the row says "copied" for a moment).
    fn classic_clip_row(&self, e: &Entry, selected: bool, now: u64, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let id = e.id;
        let flash = self.flash.as_ref().filter(|(k, _)| *k == ItemKey::Clip(id)).map(|(_, kind)| *kind);
        let glyph: AnyElement = match (e.kind, e.colour) {
            (Kind::Colour, Some(c)) => div()
                .size(px(14.))
                .flex_none()
                .border_1()
                .border_color(t.line)
                .bg(color(ashd_tokens::Rgba { r: c.r, g: c.g, b: c.b, a: c.a }))
                .into_any_element(),
            (kind, _) => icon(kind_icon(kind), 14.).text_color(t.fg_muted).into_any_element(),
        };
        let pinned = e.pinned;
        let trailing: AnyElement = match flash {
            Some(kind) => label(flash_text(kind), cx).text_color(t.accent).into_any_element(),
            None => label(age_label(now, e.copied_at), cx).into_any_element(),
        };
        // The selected row offers pin and delete in place.
        let actions = selected.then(|| {
            div()
                .flex()
                .flex_none()
                .child(
                    ghost_icon(("scratchpad-clip-pin", id), Icon::Pin, if pinned { t.accent } else { t.fg_muted }, cx)
                        .size(px(22.))
                        .map(|d| self.tip(d, ("clip-pin", id), if pinned { "Unpin" } else { "Pin" }, None))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_pin(id, pinned, cx);
                        })),
                )
                .child(
                    ghost_icon(("scratchpad-clip-del", id), Icon::Trash, t.fg_muted, cx)
                        .size(px(22.))
                        .map(|d| self.tip(d, ("clip-del", id), "Remove from history", None))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.delete_clip(id, cx);
                        })),
                )
        });
        rich_row(("scratchpad-clip", id), selected, cx)
            .when(selected, |d| d.border_color(t.line))
            .on_click(cx.listener(move |this, _, _, cx| this.activate(ItemKey::Clip(id), cx)))
            .child(div().flex().flex_none().child(glyph))
            .child(rich_row_text(clip_text(e), cx))
            .children(actions)
            .when(pinned && !selected, |d| d.child(icon(Icon::Pin, 12.).text_color(t.fg)))
            .child(trailing)
            .into_any_element()
    }

    /// A tooltip in the old look; it goes when its element moves away.
    fn tip(&self, el: Stateful<Div>, id: impl Into<gpui::ElementId>, text: impl Into<SharedString>, key: Option<&str>) -> Stateful<Div> {
        self.tips.on(el.relative(), id, text, key.map(str::to_lowercase).as_deref())
    }
}

fn flash_text(kind: FlashKind) -> &'static str {
    match kind {
        FlashKind::Copied => "copied",
        FlashKind::Opened => "opened",
    }
}

fn kind_icon(kind: Kind) -> Icon {
    match kind {
        Kind::Text | Kind::Colour => Icon::Text,
        Kind::Link => Icon::Link,
        Kind::Path => Icon::Folder,
        Kind::Image => Icon::Image,
        Kind::Code => Icon::Code,
    }
}
