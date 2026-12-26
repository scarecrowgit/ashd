//! Tooltips that belong to what is under the pointer now. GPUI (rev 69239eb) tests a tip against
//! the bounds its element had when the pointer came, and wheel scrolling does not cancel one that
//! still waits its delay: in a scrolling list the tip of a row then stood over another one until
//! the pointer moved. Here every element with a tip says in each frame where it is, and a tip
//! draws nothing from the moment its element moved, went, or lost the pointer.
//!
//! (Inside a surface. The bar is too low for a tip: a passive panel with [`kit::tip`], as the dock's.)

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use gpui::{
    AnyView, AppContext as _, Bounds, Context, ElementId, IntoElement, ParentElement, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement, Styled as _, Window, canvas, div, prelude::FluentBuilder as _,
};

use crate::{Design, kit, overlays};

/// Where the elements with a tip are in the frame being drawn. One per panel; `Tips::begin` at
/// the start of its render.
#[derive(Clone, Default)]
pub struct Tips(Rc<RefCell<HashMap<ElementId, Bounds<Pixels>>>>);

impl Tips {
    /// A new frame: whoever is not drawn in it has no place.
    pub fn begin(&self) {
        self.0.borrow_mut().clear();
    }

    /// Give the positioned element `el` a tip. `id` is unique in the panel.
    pub fn on<E>(&self, el: E, id: impl Into<ElementId>, text: impl Into<SharedString>, key: Option<&str>) -> E
    where
        E: StatefulInteractiveElement + ParentElement,
    {
        let (id, text): (ElementId, SharedString) = (id.into(), text.into());
        let key = key.map(|k| SharedString::from(k.to_string()));
        let (tips, own) = (self.clone(), id.clone());
        el.child(
            canvas(
                // Only the part that is not scrolled out of the list.
                move |b, window, _| {
                    tips.0.borrow_mut().insert(own, b.intersect(&window.content_mask().bounds));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .tooltip({
            let tips = self.clone();
            move |_, cx| -> AnyView {
                let at = tips.place(&id);
                let (tips, id, text, key) = (tips.clone(), id.clone(), text.clone(), key.clone());
                cx.new(|_| Tip { tips, id, at, gone: Cell::new(false), text, key }).into()
            }
        })
    }

    fn place(&self, id: &ElementId) -> Option<Bounds<Pixels>> {
        self.0.borrow().get(id).copied()
    }

    /// Whether the element `id` is where it was when its tip came, and under the pointer.
    fn holds(&self, id: &ElementId, at: Option<Bounds<Pixels>>, pointer: Point<Pixels>) -> bool {
        at.is_some_and(|at| at.contains(&pointer) && self.place(id) == Some(at))
    }
}

struct Tip {
    tips: Tips,
    id: ElementId,
    /// The place of its element when it came.
    at: Option<Bounds<Pixels>>,
    /// Once gone it does not come back by itself, also when the list is scrolled back.
    gone: Cell<bool>,
    text: SharedString,
    key: Option<SharedString>,
}

impl Render for Tip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A tip is laid out after the panel, so the places are this frame's.
        if !self.tips.holds(&self.id, self.at, window.mouse_position()) {
            self.gone.set(true);
        }
        let (text, key) = (self.text.clone(), self.key.clone());
        div().when(!self.gone.get(), |d| match crate::design(cx) {
            Design::Classic => d.child(overlays::tooltip_view(text, key, cx)),
            Design::Lumen => d.child(kit::tip(text, key, cx)),
        })
    }
}

#[cfg(test)]
mod tests {
    use gpui::{point, px, size};

    use super::*;

    fn row(y: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(20.), px(y)), size(px(299.), px(44.)))
    }

    #[test]
    fn a_tip_goes_when_its_row_does() {
        let (tips, id) = (Tips::default(), ElementId::from("win"));
        let pointer = point(px(100.), px(120.));
        let draw = |places: &[(&'static str, f32)]| {
            tips.begin();
            for (id, y) in places {
                tips.0.borrow_mut().insert(ElementId::from(*id), row(*y));
            }
        };
        draw(&[("win", 100.), ("file", 144.)]);
        let at = tips.place(&id);
        assert!(tips.holds(&id, at, pointer));
        assert!(!tips.holds(&id, at, point(px(-100_000.), px(-100_000.))), "the pointer left the panel");
        draw(&[("win", 56.), ("file", 100.)]);
        assert!(!tips.holds(&id, at, pointer), "scrolled: a file is under the pointer");
        draw(&[("win", 90.), ("file", 134.)]);
        assert!(!tips.holds(&id, at, pointer), "scrolled a little: still not");
        draw(&[("file", 100.)]);
        assert!(!tips.holds(&id, at, pointer), "the window came back to its workspace");
        // The delay ran out after the row had moved: it never shows.
        draw(&[("win", 300.)]);
        assert!(!tips.holds(&id, tips.place(&id), pointer));
        assert!(!tips.holds(&id, None, pointer));
    }
}
