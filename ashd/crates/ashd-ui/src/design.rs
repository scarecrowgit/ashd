//! Which of the two designs a view is drawn in.
//!
//! [`design`] is what every view and every piece of the kit asks. It is the design of the theme,
//! except inside a surface that stays in the design it was opened in while the theme changes (the
//! theme picker): the overlay host wraps that panel in [`faced`], and everything drawn inside,
//! icons and text fields too, keeps its design.

use std::cell::Cell;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, Interactivity, IntoElement, LayoutId, Pixels,
    Styled as _, Window, div,
};

use crate::theme::{Design, theme};

thread_local! {
    static HELD: Cell<Option<Design>> = const { Cell::new(None) };
}

/// The design to draw in now: call it in `render`. In a listener of a panel with
/// `KEEPS_DESIGN` ask `ShellHandle::face` instead (a listener runs outside of the drawing).
pub fn design(cx: &App) -> Design {
    HELD.get().unwrap_or_else(|| theme(cx).design)
}

/// Sets the held design until it is dropped.
struct Hold(Option<Design>);

impl Hold {
    fn new(design: Option<Design>) -> Self {
        Self(HELD.replace(design.or(HELD.get())))
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        HELD.set(self.0);
    }
}

/// `child` drawn in `design` (`None`: the theme's) at `opacity`. It takes the child's own place in
/// the layout: with it or without it, everything stands where it stood.
pub fn faced(design: Option<Design>, opacity: f32, child: impl IntoElement) -> Faced {
    Faced { design, opacity: opacity.clamp(0.0, 1.0), child: child.into_any_element() }
}

pub struct Faced {
    design: Option<Design>,
    opacity: f32,
    child: AnyElement,
}

impl Element for Faced {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let _held = Hold::new(self.design);
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let _held = Hold::new(self.design);
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let _held = Hold::new(self.design);
        if self.opacity >= 1.0 {
            self.child.paint(window, cx);
            return;
        }
        // GPUI's way to an opacity for a subtree goes through a style.
        let mut style = Interactivity::new();
        style.base_style = Box::new(div().opacity(self.opacity).style().clone());
        let child = &mut self.child;
        style.paint(id, inspector, bounds, None, window, cx, |_, window, cx| child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_design_ends_with_its_scope() {
        assert_eq!(HELD.get(), None);
        {
            let _outer = Hold::new(Some(Design::Lumen));
            {
                let _same = Hold::new(None);
                assert_eq!(HELD.get(), Some(Design::Lumen), "a surface without a design of its own changes nothing");
                let _inner = Hold::new(Some(Design::Classic));
                assert_eq!(HELD.get(), Some(Design::Classic));
            }
            assert_eq!(HELD.get(), Some(Design::Lumen));
        }
        assert_eq!(HELD.get(), None);
    }
}
