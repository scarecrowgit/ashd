//! Rendering (boards Clipboard, SystemPanels): header 48 (search, tabs), body 366 (list 332 |
//! preview), footer 56 (what one can do, keys). With nothing to list only the header and a
//! sentence are left.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Bounds, Context, Div, Hsla, InteractiveElement as _, IntoElement, MouseButton, ObjectFit,
    ParentElement as _, Render, ScrollDelta, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Window, canvas, div, fill, img, point, px, size,
};
use ashd_svc_clipboard::{Entry, ImageInfo, Kind, THUMB_MAX};
use ashd_tokens::Rgba;
use ashd_ui::{
    Icon, Theme, color, icon, kit,
    metrics::{control, popup, radius, text as ts},
    theme,
};

use crate::{
    ClearUnpinned, ClipboardPanel, PageDown, PageUp, Pick1, Pick2, Pick3, Pick4, Pick5, Pick6, Pick7, Pick8, Pick9,
    PrevFilter, RemoveEntry, SaveEntry, TogglePin,
    model::{Filter, MAX_VISIBLE, age_label, empty_text, fit, human_size, is_mono, meta_line, row_text},
};

const FOOTER_H: f32 = 56.0;
const LIST_W: f32 = 332.0;
const LIST_PAD: f32 = 8.0;
const GLYPH: f32 = 18.0;
/// The picture, as wide as the preview column, with its 1 px border.
const IMAGE_W: f32 = popup::CLIPBOARD_W - 2.0 - LIST_W - 2.0 * popup::PAD;
const IMAGE_H: f32 = 230.0;
const SWATCH_H: f32 = 120.0;
const CHECK_CELL: f32 = 8.0;

const _: () = assert!(2.0 * LIST_PAD + MAX_VISIBLE as f32 * control::ITEM_H <= popup::CLIPBOARD_BODY_H);

fn rgba(c: ashd_svc_clipboard::Colour) -> Hsla {
    color(Rgba { r: c.r, g: c.g, b: c.b, a: c.a })
}

impl Render for ClipboardPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl ClipboardPanel {
    pub(crate) fn render_lumen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        div().size_full().flex().items_center().justify_center().child(
            kit::popup(cx)
                .key_context("Clipboard")
                .on_action(cx.listener(|this, _: &TogglePin, _, cx| this.toggle_pin(cx)))
                .on_action(cx.listener(|this, _: &RemoveEntry, _, cx| this.remove_selected(cx)))
                .on_action(cx.listener(|this, _: &SaveEntry, _, cx| this.save_selected(cx)))
                .on_action(cx.listener(|this, _: &ClearUnpinned, _, cx| this.clear_unpinned(cx)))
                .on_action(cx.listener(|this, _: &PrevFilter, _, cx| this.set_filter(this.filter.prev(), cx)))
                .on_action(cx.listener(|this, _: &PageUp, _, cx| this.page(-1, cx)))
                .on_action(cx.listener(|this, _: &PageDown, _, cx| this.page(1, cx)))
                .on_action(cx.listener(|this, _: &Pick1, _, cx| this.pick(0, cx)))
                .on_action(cx.listener(|this, _: &Pick2, _, cx| this.pick(1, cx)))
                .on_action(cx.listener(|this, _: &Pick3, _, cx| this.pick(2, cx)))
                .on_action(cx.listener(|this, _: &Pick4, _, cx| this.pick(3, cx)))
                .on_action(cx.listener(|this, _: &Pick5, _, cx| this.pick(4, cx)))
                .on_action(cx.listener(|this, _: &Pick6, _, cx| this.pick(5, cx)))
                .on_action(cx.listener(|this, _: &Pick7, _, cx| this.pick(6, cx)))
                .on_action(cx.listener(|this, _: &Pick8, _, cx| this.pick(7, cx)))
                .on_action(cx.listener(|this, _: &Pick9, _, cx| this.pick(8, cx)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        use gpui::Focusable as _;
                        this.input.focus_handle(cx).focus(window, cx)
                    }),
                )
                .w(px(popup::CLIPBOARD_W))
                .child(self.render_header(&t, cx))
                .map(|d| match self.selected_entry(cx) {
                    Some(e) => d.child(self.render_body(&e, window, &t, cx)).child(self.render_footer(&e, &t, cx)),
                    None => d.child(self.render_empty(cx)),
                }),
        )
    }
}

impl ClipboardPanel {
    fn render_header(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        kit::head_lined(cx)
            .h(px(control::TABS_H))
            .min_h(px(control::TABS_H))
            .gap(px(16.))
            .child(icon(Icon::Search, GLYPH).text_color(t.fg))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .text_size(px(ts::LEAD.0))
                    .line_height(px(ts::LEAD.1))
                    .text_color(t.strong)
                    .child(self.input.clone()),
            )
            .child(
                // the hairline takes one of the 48 px
                kit::tabs("clipboard-tabs", self.filter.index())
                    .h(px(control::TABS_H - 1.))
                    .items(Filter::ALL.map(Filter::label))
                    .on_pick(cx.listener(|this, i: &usize, _, cx| this.set_filter(Filter::ALL[*i], cx))),
            )
    }

    fn render_empty(&self, cx: &App) -> Div {
        let st = self.state(cx);
        let (title, hint) = if st.entries.is_empty() && !st.available {
            (
                "Clipboard history is unavailable",
                "The compositor offers neither ext-data-control-v1 nor zwlr-data-control, so copies cannot be watched."
                    .to_string(),
            )
        } else {
            empty_text(self.filter, &self.query(cx), st.entries.is_empty())
        };
        kit::empty(title, hint, cx).pt(px(48.)).pb(px(56.))
    }

    fn render_body(&self, e: &Entry, window: &Window, t: &Theme, cx: &mut Context<Self>) -> Div {
        div()
            .h(px(popup::CLIPBOARD_BODY_H))
            .flex()
            .flex_none()
            .child(self.render_list(t, cx))
            .child(self.render_preview(e, window, t, cx))
    }

    fn render_list(&self, t: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let entries = self.state(cx).entries.clone();
        let now = now_ms();
        let rows: Vec<AnyElement> = self
            .rows
            .iter()
            .enumerate()
            .skip(self.scroll)
            .take(MAX_VISIBLE)
            .filter_map(|(ix, &e)| entries.get(e).map(|entry| self.render_row(ix, ix - self.scroll, entry, now, t, cx)))
            .collect();
        div()
            .id("clipboard-list")
            .w(px(LIST_W))
            .h_full()
            .flex_none()
            .p(px(LIST_PAD))
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(t.line)
            .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Lines(p) => p.y,
                    ScrollDelta::Pixels(p) => f32::from(p.y) / control::ITEM_H,
                };
                // wheel up (positive) scrolls towards the top
                let rows = (-dy).round() as isize;
                if rows != 0 {
                    this.scroll_by(rows, cx);
                }
            }))
            .children(rows)
    }

    fn render_row(&self, ix: usize, offset: usize, e: &Entry, now: u64, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let on = ix == self.selected;
        let glyph = if on { t.strong } else { t.fg_muted };
        let number = if offset < 9 { (offset + 1).to_string() } else { String::new() };
        kit::item(("clipboard-row", ix as u32), on)
            .lead(kit::num(number, cx).w(px(10.)).text_color(t.subtle))
            .icon(kind_icon(e.kind))
            .icon_size(GLYPH)
            .child(
                kit::clip(div())
                    .flex_1()
                    .when(is_mono(e.kind), |d| d.font_family(t.font_mono.clone()).text_size(px(ts::MONO.0)))
                    .child(SharedString::from(row_text(e))),
            )
            .when(e.pinned, |d| d.child(icon(Icon::Pin, 14.).flex_none().text_color(glyph)))
            .trailing(age_label(now, e.copied_at))
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                this.select(ix, cx);
                if ev.click_count() >= 2 {
                    this.activate_selected(cx);
                }
            }))
            .into_any_element()
    }

    // ── preview ───────────────────────────────────────────────────────────────

    fn render_preview(&self, e: &Entry, window: &Window, t: &Theme, cx: &mut Context<Self>) -> Div {
        let content = div().flex_1().min_h_0().flex().flex_col();
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .pt(px(18.))
            .px(px(popup::PAD))
            .child(match (e.kind, e.colour) {
                (Kind::Image, _) => content.child(image_preview(e, window.scale_factor(), t, cx)),
                (Kind::Colour, Some(c)) => content.child(swatch(rgba(c), t)).child(text_preview(e, cx)),
                _ => content.child(text_preview(e, cx)),
            })
            .children(self.status_line(e.id, t, cx))
            .child(kit::clip(kit::meta(meta_line(e), cx)).flex_none().py(px(12.)))
    }

    /// The newest save result or service note of this opening.
    fn status_line(&self, entry_id: u64, t: &Theme, cx: &App) -> Option<Div> {
        const NOTE_LIFETIME_MS: u64 = 5 * 60 * 1000;
        let st = self.state(cx);
        let save = st.last_save.as_ref().filter(|s| s.seq > self.seen_seq && s.id == entry_id);
        let note = st.note.as_ref().filter(|n| now_ms().saturating_sub(n.at_ms) < NOTE_LIFETIME_MS);
        // (text, is error): the newer of the save result and the service note
        let (text, error) = match (save, note) {
            (Some(s), n) if n.is_none_or(|n| s.seq >= n.seq) => match (&s.error, &s.path) {
                (Some(e), _) => (format!("Not saved: {e}"), true),
                (None, Some(p)) => (format!("Saved as {}", tilde(p)), false),
                (None, None) => return None,
            },
            (_, Some(n)) => (n.text.clone(), false),
            _ => return None,
        };
        // no red: a failure is brighter
        Some(kit::meta(text, cx).flex_none().pt(px(12.)).when(error, |d| d.text_color(t.strong)))
    }

    // ── footer ────────────────────────────────────────────────────────────────

    /// "Copy", not the board's "Paste": it makes the entry the clipboard, pasting stays with
    /// the user.
    fn render_footer(&self, e: &Entry, t: &Theme, cx: &mut Context<Self>) -> Div {
        let small = |id: &'static str, text: &'static str| kit::button(id, text).small().focusable(false);
        div()
            .h(px(FOOTER_H))
            .px(px(popup::PAD))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .border_t_1()
            .border_color(t.line)
            .child(small("clipboard-copy", "Copy").primary().on_click(cx.listener(|this, _, _, cx| this.activate_selected(cx))))
            .child(
                small("clipboard-pin", if e.pinned { "Unpin" } else { "Pin" })
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_pin(cx))),
            )
            .child(small("clipboard-remove", "Remove").on_click(cx.listener(|this, _, _, cx| this.remove_selected(cx))))
            .when(e.kind == Kind::Image, |d| {
                d.child(small("clipboard-save", "Save as").on_click(cx.listener(|this, _, _, cx| this.save_selected(cx))))
            })
            .child(
                kit::key_hints(
                    [(&["Enter"][..], "Copy"), (&["1–9"][..], "Quick copy"), (&["Alt+P"][..], "Pin"), (&["Tab"][..], "Kind")],
                    cx,
                )
                .ml_auto(),
            )
    }
}

/// The picture fitted into the frame, over a checkerboard where it is see-through.
fn image_preview(e: &Entry, scale: f32, t: &Theme, cx: &App) -> Div {
    let frame = div()
        .w(px(IMAGE_W))
        .h(px(IMAGE_H))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(t.line_2)
        .bg(t.bg);
    let Some(info) = e.image.as_ref().filter(|i| i.width > 0) else {
        return frame
            .flex_col()
            .gap(px(8.))
            .child(icon(Icon::Image, 22.).text_color(t.fg_muted))
            .child(kit::small("No preview for this format", cx));
    };
    let (w, h) = fit(info.width, info.height, IMAGE_W - 2., IMAGE_H - 2.);
    frame.child(
        div()
            .relative()
            .w(px(w))
            .h(px(h))
            .flex_none()
            .child(checker(t.bg, t.surface_2))
            .child(img(picture(info, &e.mime, w * scale, h * scale)).w(px(w)).h(px(h)).object_fit(ObjectFit::Contain)),
    )
}

/// The stored thumbnail, or the picture itself where that would be drawn larger than it is.
fn picture(info: &ImageInfo, mime: &str, w: f32, h: f32) -> std::path::PathBuf {
    let soft = w > THUMB_MAX.0 as f32 + 1. || h > THUMB_MAX.1 as f32 + 1.;
    match &info.thumb {
        Some(thumb) if !(soft && matches!(mime, "image/png" | "image/jpeg" | "image/webp")) => thumb.clone(),
        _ => info.path.clone(),
    }
}

/// The colour itself, 120 px of it.
fn swatch(c: Hsla, t: &Theme) -> Div {
    div()
        .relative()
        .h(px(SWATCH_H))
        .w_full()
        .flex_none()
        .mb(px(14.))
        .when(c.a < 1., |d| d.child(checker(t.bg, t.surface_2)))
        .child(div().absolute().top_0().left_0().size_full().rounded(px(radius::row())).bg(c))
}

/// The whole text, mono, scrolled with the wheel.
fn text_preview(e: &Entry, cx: &App) -> Stateful<Div> {
    let mut text = e.preview.clone();
    if e.truncated {
        text.push_str(&format!("\n… the first {} of {}", human_size(text.len() as u64), human_size(e.size)));
    }
    kit::mono(text, cx).id(("clipboard-preview", e.id as u32)).flex_1().min_h_0().overflow_y_scroll().overflow_x_hidden()
}

fn kind_icon(kind: Kind) -> Icon {
    match kind {
        Kind::Text => Icon::Text,
        // the colour itself is in the preview
        Kind::Colour => Icon::CIRCLE,
        Kind::Link => Icon::Link,
        Kind::Path => Icon::Folder,
        Kind::Image => Icon::Image,
        Kind::Code => Icon::Code,
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// `/home/me/Pictures/x.png` → `~/Pictures/x.png`.
fn tilde(path: &std::path::Path) -> String {
    match dirs::home_dir().and_then(|h| path.strip_prefix(h).ok().map(|p| p.to_path_buf())) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// A checkerboard filling its (relative) parent: `base` with `alt` cells.
fn checker(base: Hsla, alt: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            window.paint_quad(fill(bounds, base));
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let (cols, rows) = ((w / CHECK_CELL).ceil() as usize, (h / CHECK_CELL).ceil() as usize);
            for r in 0..rows {
                for c in 0..cols {
                    if (r + c) % 2 == 1 {
                        continue;
                    }
                    let cell = Bounds::new(
                        bounds.origin + point(px(c as f32 * CHECK_CELL), px(r as f32 * CHECK_CELL)),
                        size(px(CHECK_CELL), px(CHECK_CELL)),
                    );
                    window.paint_quad(fill(cell.intersect(&bounds), alt));
                }
            }
        },
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Board SystemPanels, "Clipboard, images".
    #[test]
    fn the_picture_is_as_wide_as_its_column() {
        assert_eq!(IMAGE_W, 486.0);
    }

    #[test]
    fn a_thumbnail_is_not_blown_up() {
        let info = ImageInfo { width: 1920, height: 1080, path: "/x.png".into(), thumb: Some("/t.png".into()) };
        assert_eq!(picture(&info, "image/png", 405., 228.), std::path::PathBuf::from("/t.png"));
        assert_eq!(picture(&info, "image/png", 608., 342.), std::path::PathBuf::from("/x.png"));
        assert_eq!(picture(&info, "image/tiff", 608., 342.), std::path::PathBuf::from("/t.png"));
        let bare = ImageInfo { thumb: None, ..info };
        assert_eq!(picture(&bare, "image/png", 405., 228.), std::path::PathBuf::from("/x.png"));
    }
}
