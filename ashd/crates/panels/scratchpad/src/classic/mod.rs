//! The face of the Classic design (`ashd_ui::Design::Classic`): the panel's view as it was before
//! Lumen (`08ac11d`), over today's state and services. Not built yet: each `render_classic`
//! shows the Lumen face.

use gpui::{Context, IntoElement, Window};

use crate::ScratchpadPanel;
use crate::view::DragGhost;

impl DragGhost {
    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.render_lumen(window, cx)
    }
}

impl ScratchpadPanel {
    pub(crate) fn render_classic(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.render_lumen(window, cx)
    }
}
