//! The capture overlay's layout (boards CapRegion, CapWindow): the frozen still as the backdrop,
//! a 72 % dim everywhere except the selection (four strips around it: GPUI has no clipped
//! shadow), a 1 px outline inside its edge, eight round handles, the tag with the name and the
//! size, and the toolbar, 64 px from the bottom.

use gpui::{
    AnyElement, Context, CursorStyle, Div, InteractiveElement as _, IntoElement, MouseButton, ObjectFit, ParentElement as _,
    Render, Styled as _, StyledImage as _, Window, div, img, prelude::FluentBuilder as _, px,
};
use ashd_ipc::CaptureMode;
use ashd_tokens::metrics::{radius, text};
use ashd_ui::{
    Icon,
    kit::{self},
    theme,
};

use crate::{
    ScreenshotPanel, Session,
    capture::{CORNER_RIGHT, Delay, Handle, Kind, Rect, ScaleMap, Subject, mode_from_index, mode_index, size_label, tag_pos, tag_width, toolbar_fits_below},
};

/// Diameter of a handle.
const HANDLE: f32 = 8.0;
/// Toolbar distance from the bottom edge.
const TOOLBAR_BOTTOM: f32 = 64.0;
const TOOLBAR_H: f32 = 60.0;
/// About how wide the toolbar is, and with the sentence about the missing recorder.
const TOOLBAR_W: f32 = 850.0;
const TOOLBAR_LONG_W: f32 = 1080.0;
/// A window's name in the tag has at least this much room, however narrow the window is.
const TAG_NAME_MIN: f32 = 120.0;

fn place(r: Rect) -> Div {
    div().absolute().left(px(r.x)).top(px(r.y)).w(px(r.w.max(0.0))).h(px(r.h.max(0.0)))
}

fn handle_cursor(h: Handle) -> CursorStyle {
    match h {
        Handle::N | Handle::S => CursorStyle::ResizeUpDown,
        Handle::E | Handle::W => CursorStyle::ResizeLeftRight,
        Handle::NW | Handle::SE => CursorStyle::ResizeUpLeftDownRight,
        Handle::NE | Handle::SW => CursorStyle::ResizeUpRightDownLeft,
    }
}

impl Render for ScreenshotPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl ScreenshotPanel {
    pub(crate) fn render_lumen(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.overlay(cx)
    }
}

impl ScreenshotPanel {
    fn overlay(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let Some(s) = self.session.as_ref() else { return div().into_any_element() };
        let (bounds, mode) = (s.bounds, self.prefs.mode);

        // What stays bright: the region being dragged, the picked window, or the whole output.
        let target: Option<Rect> = match mode {
            CaptureMode::Region => s.selection.filter(|r| r.w > 0.0 || r.h > 0.0),
            CaptureMode::Window => s.picked_window().map(|w| w.rect),
            CaptureMode::Output => Some(Rect::full(bounds)),
        };
        let (w, h) = (bounds.w, bounds.h);

        let mut root = div()
            .size_full()
            .relative()
            .overflow_hidden()
            .occlude()
            .track_focus(&self.focus)
            .key_context("Screenshot")
            .font_family(t.font_sans.clone())
            .text_color(t.fg)
            .cursor(if mode == CaptureMode::Region { CursorStyle::Crosshair } else { CursorStyle::PointingHand })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_key_down(cx.listener(Self::on_key_down))
            // the frozen still, drawn at the output's logical size
            .child(
                img(s.still.image.clone())
                    .absolute()
                    .left_0()
                    .top_0()
                    .w(px(w))
                    .h(px(h))
                    .object_fit(ObjectFit::Fill),
            );

        // dim: everywhere but the target
        let hole = target.unwrap_or_default();
        let strips = [
            Rect::new(0.0, 0.0, w, hole.y),
            Rect::new(0.0, hole.bottom(), w, h - hole.bottom()),
            Rect::new(0.0, hole.y, hole.x, hole.h),
            Rect::new(hole.right(), hole.y, w - hole.right(), hole.h),
        ];
        for strip in strips.into_iter().filter(|r| r.w > 0.0 && r.h > 0.0) {
            root = root.child(place(strip).bg(t.scrim_capture()));
        }

        if let Some(r) = target {
            root = root.child(place(r).border_1().border_color(t.light()));
            if mode == CaptureMode::Region {
                // the inside moves the selection; the whole length of an edge resizes it
                if r.is_usable() {
                    root = root.child(place(r).cursor(CursorStyle::OpenHand));
                    for hd in [Handle::N, Handle::E, Handle::S, Handle::W] {
                        let c = hd.point(&r);
                        let band = if matches!(hd, Handle::N | Handle::S) {
                            Rect::new(r.x, c.y - 4.0, r.w, 8.0)
                        } else {
                            Rect::new(c.x - 4.0, r.y, 8.0, r.h)
                        };
                        root = root.child(place(band).cursor(handle_cursor(hd)));
                    }
                }
                for hd in Handle::ALL {
                    let c = hd.point(&r);
                    root = root.child(
                        place(Rect::new(c.x - HANDLE / 2.0, c.y - HANDLE / 2.0, HANDLE, HANDLE))
                            .rounded(px(radius::node(HANDLE)))
                            .bg(t.light())
                            .cursor(handle_cursor(hd)),
                    );
                }
            }
        }
        root.children(self.tag(s, target, cx)).child(self.toolbar(cx)).into_any_element()
    }

    /// "ray.rs, 914 × 1004": what is captured and how many pixels it has.
    fn tag(&self, s: &Session, target: Option<Rect>, cx: &Context<Self>) -> Option<Div> {
        let t = theme(cx);
        let subject = self.subject(s);
        let (r, name, size) = match target {
            Some(r) => {
                let map = ScaleMap { logical: s.bounds, image: s.still.size };
                // A window's picture is the whole window; a recording films what is seen of it.
                let p = match s.picked_window().filter(|_| self.prefs.mode == CaptureMode::Window && self.prefs.kind == Kind::Shot) {
                    Some(w) => map.size_pixels(w.size),
                    None => {
                        let p = map.to_pixels(r);
                        (p.w, p.h)
                    }
                };
                let size = size_label(p.0, p.1);
                match subject.name().filter(|n| !n.is_empty()) {
                    Some(name) => (r, Some(name.to_string()), format!(", {size}")),
                    None => (r, None, size),
                }
            }
            // niri does not say where the windows are: it will take the one in focus itself.
            None if self.prefs.mode == CaptureMode::Window && s.windows_unavailable => {
                (Rect::full(s.bounds), None, "Focused window".to_string())
            }
            None => return None,
        };
        let chars = |s: &str| s.chars().count();
        // The name gives way to the size when the window is narrower than both.
        let max = (r.w - 26.0).max(tag_width(chars(&size)) + TAG_NAME_MIN);
        let width = tag_width(name.as_deref().map_or(0, chars) + chars(&size)).min(max);
        let p = tag_pos(r, width, s.bounds);
        Some(
            div()
                .absolute()
                .left(px(p.x))
                .top(px(p.y))
                .max_w(px(max))
                .px(px(8.))
                .flex()
                .bg(t.bg)
                .border_1()
                .border_color(t.line_2)
                .rounded(px(radius::key()))
                .font_family(t.font_mono.clone())
                .text_size(px(text::NUM.0))
                .line_height(px(22.))
                .text_color(t.strong)
                .whitespace_nowrap()
                .children(name.map(|n| kit::clip(div()).child(n)))
                .child(div().flex_none().child(size)),
        )
    }

    /// What the overlay would capture now.
    pub(crate) fn subject(&self, s: &Session) -> Subject {
        match self.prefs.mode {
            CaptureMode::Region if s.selection.is_some_and(|r| r.is_usable()) => Subject::Region,
            // Nothing chosen: Capture takes the whole output.
            CaptureMode::Region | CaptureMode::Output => Subject::Screen(s.out.name.clone()),
            CaptureMode::Window => Subject::Window(s.picked_window().map(|w| w.name().to_string()).unwrap_or_default()),
        }
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        let t = theme(cx).clone();
        let prefs = self.prefs;
        let record = prefs.kind == Kind::Record;
        let blocked = record && self.recorder_missing();
        let bar = || div().w(px(1.)).h(px(24.)).flex_none().bg(t.line_2);

        // Tab switches Shot / Record here, so nothing in the toolbar is a tab stop.
        let modes = kit::pick("shot-mode", mode_index(prefs.mode))
            .bare()
            .focusable(false)
            .icon_item(Icon::Crop, "Region")
            .icon_item(Icon::Window, "Window")
            .icon_item(Icon::Monitor, "Screen")
            .on_pick(cx.listener(|this, ix: &usize, _, cx| this.set_mode(mode_from_index(*ix), cx)));
        let kinds = kit::pick("shot-kind", usize::from(record))
            .bare()
            .focusable(false)
            .items(["Shot", "Record"])
            .on_pick(cx.listener(|this, ix: &usize, _, cx| this.set_kind(if *ix == 0 { Kind::Shot } else { Kind::Record }, cx)));
        let delays = kit::pick("shot-delay", prefs.delay.index())
            .bare()
            .focusable(false)
            .items(Delay::LABELS)
            .on_pick(cx.listener(|this, ix: &usize, _, cx| this.set_delay(Delay::from_index(*ix), cx)));
        let cancel = kit::button("shot-cancel", "Cancel")
            .small()
            .focusable(false)
            .on_click(cx.listener(|this, _, _, cx| this.end(cx)));
        let go = kit::button("shot-go", if record { "Start recording" } else { "Capture" })
            .small()
            .primary()
            .focusable(false)
            .disabled(blocked)
            .on_click(cx.listener(|this, _, _, cx| this.confirm(cx)));

        let toolbar = kit::popup(cx)
            .lit(false)
            .h(px(TOOLBAR_H))
            .px(px(12.))
            .flex_row()
            .items_center()
            .gap(px(12.))
            .cursor(CursorStyle::Arrow)
            .child(modes)
            .child(bar())
            .child(kinds)
            .child(bar())
            .child(delays)
            .child(bar())
            .when(blocked, |d| d.child(kit::small("No screen recorder installed", cx).whitespace_nowrap()))
            .child(cancel)
            .child(go);
        // In the middle, or right of the toasts' corner when the middle reaches into it: the left
        // spacer does not get narrower than that corner.
        let output = self.session.as_ref().map_or(0.0, |s| s.bounds.w);
        let below = toolbar_fits_below(if blocked { TOOLBAR_LONG_W } else { TOOLBAR_W }, output);
        let row = div().absolute().left_0().right_0().flex();
        if below {
            row.bottom(px(TOOLBAR_BOTTOM))
                .child(div().flex_1().min_w(px(CORNER_RIGHT)))
                .child(toolbar)
                .child(div().flex_1().min_w_0())
        } else {
            row.top(px(TOOLBAR_BOTTOM)).justify_center().child(toolbar)
        }
    }
}
