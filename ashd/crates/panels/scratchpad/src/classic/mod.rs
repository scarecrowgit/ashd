//! The face of the Classic design (`ashd_ui::Design::Classic`): the panel as it was before Lumen
//! (`08ac11d`), over today's state and services: the search field with its keys, the hidden windows
//! as cards, twelve images, forty clipboard rows.

mod model;
mod view;

use gpui::{AppContext as _, Context, Entity, point, px};
use ashd_niri::niri_ipc::Action;
use ashd_ui::{TextInput, TextInputEvent};

use crate::{ScratchpadPanel, model::{ItemKey, step}};

/// Images a scan has to find for this face.
pub(crate) const MAX_IMAGES: usize = model::MAX_IMAGES;

/// What only this face has.
pub(crate) struct ClassicState {
    /// The search field: while this face is up it has the panel's keyboard.
    pub search: Entity<TextInput>,
    /// Restarts the fade-in of the first rows on every opening.
    pub open_seq: u64,
}

impl ClassicState {
    pub fn new(cx: &mut Context<ScratchpadPanel>) -> Self {
        let search = cx.new(|cx| TextInput::new("search clipboard, windows, images", cx));
        cx.subscribe(&search, |this: &mut ScratchpadPanel, _, ev: &TextInputEvent, cx| this.on_search_event(ev, cx)).detach();
        Self { search, open_seq: 0 }
    }

    /// The panel opens.
    pub fn open(&mut self, cx: &mut Context<ScratchpadPanel>) {
        self.open_seq += 1;
        if !self.search.read(cx).text().is_empty() {
            self.search.update(cx, |i, cx| i.clear(cx));
        }
    }
}

impl ScratchpadPanel {
    /// Up / Down walk the items, Enter activates, Escape takes back one thing at a time.
    fn on_search_event(&mut self, ev: &TextInputEvent, cx: &mut Context<Self>) {
        match ev {
            TextInputEvent::Changed => {
                self.selected = None;
                self.scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            }
            TextInputEvent::Up => self.classic_move(-1, cx),
            TextInputEvent::Down => self.classic_move(1, cx),
            TextInputEvent::Submit => {
                let d = self.classic_data(cx);
                if let Some(key) = d.selected.and_then(|i| d.items.get(i)).cloned() {
                    self.activate(key, cx);
                }
            }
            TextInputEvent::Cancel => self.classic_escape(cx),
            TextInputEvent::Tab | TextInputEvent::Blur => {}
        }
    }

    fn classic_move(&mut self, delta: isize, cx: &mut Context<Self>) {
        let d = self.classic_data(cx);
        if let Some(next) = step(d.items.len(), d.selected, delta) {
            self.select(d.items[next].clone(), cx);
            self.scroll_pending = true;
        }
    }

    /// Escape: disarm a pending Clear, else clear the search, else give the keyboard back to the
    /// window that had it.
    fn classic_escape(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.clear_armed) {
            cx.notify();
        } else if !self.classic.search.read(cx).text().is_empty() {
            self.classic.search.update(cx, |i, cx| i.clear(cx));
            self.selected = None;
            cx.notify();
        } else if let Some(id) = self.last_window {
            self.ctx.niri_handle.send_action(Action::FocusWindow { id });
        }
    }

    /// Secondary action on an image: a screenshot's folder, a copied image itself.
    fn open_image_location(&mut self, key: &ItemKey, cx: &mut Context<Self>) {
        match key {
            ItemKey::Shot(path) => {
                if let Some(dir) = path.parent() {
                    self.open_path(dir, cx);
                }
            }
            ItemKey::ClipImage(id) => self.open_clip_image(*id, cx),
            _ => {}
        }
    }
}
