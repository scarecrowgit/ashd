//! The right-hand scratchpad: hidden windows, the shelf, the newest screenshots, the clipboard and
//! a command line (boards Scratchpad, DeskScratch).
//!
//! # Semantics
//!
//! Two different things share the name, and the commands keep them apart:
//!
//! * the **panel** is the 340 px surface on the right (`Slot::Scratchpad`, keyboard
//!   `OnDemand`). `ashd scratch toggle|open|close` shows and hides it. It is shell-only.
//! * **hiding a window** sends it to the compositor's hidden scratch workspace (ashd niri
//!   fork: `workspace "scratch" { hidden }`). `ashd scratch hide [--id N]` hides the
//!   focused window, `ashd scratch show [--id N]` brings back the most recently hidden one.
//!   Both work with the shell running (this panel answers the request after checking the
//!   compositor state) and without it (`ashd-cli` talks to niri directly). On stock niri,
//!   or when the config has no hidden workspace, they fail with a clear error and change
//!   nothing.
//!
//! The panel lists every window of a hidden workspace (click = unhide + focus, the cross = close
//! it, dragged out of the panel and released = unhide), the shelf (files dropped on the panel
//! from any application, see `shelf.rs`), the three newest screenshots (scanned off the main
//! thread whenever the panel opens and after each new one; click = copy, right click = open the
//! folder) and the four newest clipboard entries (click = copy). What is typed into the row at
//! the bottom runs in a terminal.
//!
//! # Drag and drop
//!
//! * **in**: files dragged from another application (`text/uri-list`) and dropped anywhere
//!   on the panel go on the shelf.
//! * **out**: a shelf file, a screenshot or a copied image dragged past the panel's
//!   edge becomes a real Wayland drag of that file: drop it into a chat, a browser, a file
//!   manager. A hidden window's row dragged out and released outside the panel brings the
//!   window back.
//! * a window dragged *onto* the panel (Mod+drag, title strip) is hidden by the compositor
//!   (ashd niri fork, `layer-rule { match namespace="^ashd-scratchpad$"; hide-dropped-windows true; }`).
//!
//! The panel stays open when something else is clicked: files are dragged into and out of it.
//!
//! # Keyboard
//!
//! Opening gives the keyboard to the panel itself (not to the command row). Up / Down walk the
//! items, Left / Right the row of screenshots, Enter activates; Tab walks the links and the
//! command row; a character starts a command. Escape takes back one thing at a time: the armed
//! "Clear", the typed command, the command row's focus, and then the panel.
//!
//! State lives in the services (niri, apps, clipboard); the panel keeps the selection, the
//! command being typed, the image scan, the shelf and a few timers. Layout: `view.rs`; pure
//! logic: `model.rs`; screenshots and thumbnails: `images.rs`; the shelf file: `shelf.rs`;
//! key hints: `binds.rs`.

mod classic;
mod binds;
mod images;
mod model;
mod shelf;
mod view;

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

use gpui::{
    AppContext as _, Context, Entity, FocusHandle, Focusable as _, KeyDownEvent, ScrollHandle, SharedString, Window, point, px,
};
use ashd_ipc::{PanelOp, Request, Response, ScratchOp};
use ashd_niri::niri_ipc::Action;
use ashd_shell_core::{Panel, PanelContext, PanelId, Placement, Slot, config};
use ashd_ui::{Design, TextInput, TextInputEvent};

use binds::Hints;
use images::ImageFile;
use shelf::{ShelfFile, Stored};
use model::{ItemKey, hidden_window_ids, image_mime, plan_scratch_window, window_in_focus};

/// How long "copied" stays on a row.
const FLASH: Duration = Duration::from_millis(1200);
/// How long an armed "Clear" waits for its second click.
const ARM: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FlashKind {
    Copied,
    Opened,
}

/// Where the next render puts the keyboard focus (only it has the `Window`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refocus {
    Panel,
    /// The tab stop after the focused one.
    Next,
}

pub struct ScratchpadPanel {
    pub(crate) ctx: PanelContext,
    /// The panel's own keyboard focus: what it has when it opens.
    pub(crate) focus: FocusHandle,
    /// The command row (Lumen).
    pub(crate) input: Entity<TextInput>,
    /// What only the Classic face has.
    pub(crate) classic: classic::ClassicState,
    /// Characters are put into the command row by hand until the next frame: the field takes
    /// them itself only after it was painted with the focus.
    routing: bool,
    /// What is wrong with the command (no terminal), next to it.
    pub(crate) note: Option<SharedString>,
    /// The item the user chose (click, arrows).
    pub(crate) selected: Option<ItemKey>,
    pub(crate) scroll: ScrollHandle,
    /// The next render scrolls the selection into view.
    pub(crate) scroll_pending: bool,
    /// The render has seen the panel open (reset when the surface goes away).
    shown: bool,
    refocus: Option<Refocus>,
    /// Since when each hidden window has been hidden (as far as this panel saw).
    pub(crate) hidden_since: HashMap<u64, Instant>,
    niri_seen: bool,
    /// The last window that had the keyboard and is not hidden.
    last_window: Option<u64>,
    last_screenshot: Option<String>,
    /// The newest copied image: the capture panel copies what it has just saved.
    last_image: Option<u64>,
    /// The newest screenshots, from the last scan.
    pub(crate) files: Vec<ImageFile>,
    scan_seq: u64,
    /// The shelf as stored, and as drawn (existing files, thumbnails).
    shelf: Vec<Stored>,
    pub(crate) shelf_files: Vec<ShelfFile>,
    shelf_seq: u64,
    pub(crate) tips: ashd_ui::tips::Tips,
    /// A hidden window's row being dragged, and whether the pointer is outside the panel.
    pub(crate) window_drag: Option<(u64, bool)>,
    pub(crate) hints: Hints,
    /// Terminal prefix for commands when `shell.json` names none.
    terminal: Vec<String>,
    wl_copy: bool,
    pub(crate) flash: Option<(ItemKey, FlashKind)>,
    flash_seq: u64,
    /// "Clear" waits for a second click.
    pub(crate) clear_armed: bool,
    arm_seq: u64,
}

impl Panel for ScratchpadPanel {
    const ID: PanelId = PanelId("scratchpad");
    const PLACEMENT: Placement = Placement::Frame(Slot::Scratchpad);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("Run in a terminal", cx));
        cx.subscribe(&input, |this: &mut Self, _, ev: &TextInputEvent, cx| this.on_input_event(ev, cx)).detach();
        cx.observe(&ctx.services.niri.state, |this, _, cx| this.on_niri(cx)).detach();
        cx.observe(&ctx.services.apps.state, |_, _, cx| cx.notify()).detach();
        cx.observe(&ctx.services.clipboard.state, |this, _, cx| this.on_clipboard(cx)).detach();
        if let Some(shell) = ctx.shell.entity() {
            // The surface (and with it the render) comes and goes with `scratch_visible`.
            cx.observe(&shell, |this, shell, cx| {
                if !shell.read(cx).scratch_visible {
                    this.shown = false;
                }
            })
            .detach();
        }
        Self {
            ctx,
            focus: cx.focus_handle(),
            input,
            classic: classic::ClassicState::new(cx),
            routing: false,
            note: None,
            selected: None,
            scroll: ScrollHandle::new(),
            scroll_pending: false,
            shown: false,
            refocus: None,
            hidden_since: HashMap::new(),
            niri_seen: false,
            last_window: None,
            last_screenshot: None,
            last_image: None,
            files: Vec::new(),
            scan_seq: 0,
            shelf: Vec::new(),
            shelf_files: Vec::new(),
            shelf_seq: 0,
            tips: ashd_ui::tips::Tips::default(),
            window_drag: None,
            hints: Hints::default(),
            terminal: Vec::new(),
            wl_copy: true,
            flash: None,
            flash_seq: 0,
            clear_armed: false,
            arm_seq: 0,
        }
    }

    /// Another face: from the top, nothing chosen, and the keyboard where that face has it. What was
    /// typed stays in the field it was typed into.
    fn on_design(&mut self, _: Design, window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.selected = None;
        self.clear_armed = false;
        self.routing = false;
        self.scroll.set_offset(point(px(0.), px(0.)));
        if self.shown && let Some(window) = window {
            self.take_keyboard(window, cx);
        }
        cx.notify();
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        let Request::Scratch(op) = request else { return None };
        match op {
            ScratchOp::Toggle | ScratchOp::Open | ScratchOp::Close => {
                let visible = self.ctx.shell.entity().is_some_and(|s| s.read(cx).scratch_visible);
                let want = match op {
                    ScratchOp::Open => true,
                    ScratchOp::Close => false,
                    _ => !visible,
                };
                self.ctx.shell.set_scratch_visible(want, cx);
                Some(Response::Ok)
            }
            ScratchOp::Hide | ScratchOp::Show | ScratchOp::HideWindow(_) | ScratchOp::ShowWindow(_) => {
                let niri = self.ctx.services.niri.state.read(cx);
                Some(match plan_scratch_window(*op, niri, self.last_window) {
                    Ok(action) => {
                        self.ctx.niri_handle.send_action(action);
                        Response::Ok
                    }
                    Err(why) => Response::error(why),
                })
            }
        }
    }
}

impl ScratchpadPanel {
    // ── opening ───────────────────────────────────────────────────────────────

    /// Called from `render` (it has the `Window`): the first frame after the surface appeared
    /// clears the selection and the command, takes the keyboard and refreshes the data.
    pub(crate) fn ensure_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The surface stays up while the panel slides out: that is not an opening (it would
        // clear the command under the leaving panel).
        let visible = self.ctx.shell.entity().is_none_or(|s| s.read(cx).scratch_visible);
        if !self.shown && visible {
            self.shown = true;
            self.selected = None;
            self.clear_armed = false;
            self.note = None;
            self.scroll.set_offset(point(px(0.), px(0.)));
            if !self.input.read(cx).text().is_empty() {
                self.input.update(cx, |i, cx| i.clear(cx));
            }
            self.classic.open(cx);
            self.refocus = Some(Refocus::Panel);
            self.refresh(cx);
        }
        match self.refocus.take() {
            Some(Refocus::Panel) => self.take_keyboard(window, cx),
            Some(Refocus::Next) => window.focus_next(cx),
            None => {}
        }
    }

    /// The panel's own place for the keyboard: the search field in Classic.
    fn take_keyboard(&self, window: &mut Window, cx: &mut Context<Self>) {
        match ashd_ui::theme(cx).design {
            Design::Classic => self.classic.search.focus_handle(cx).focus(window, cx),
            Design::Lumen => self.focus.focus(window, cx),
        }
    }

    /// Re-scan the screenshots folder, the shelf, the key hints and the terminal, off the
    /// main thread.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.scan_seq += 1;
        let seq = self.scan_seq;
        let task = cx.background_spawn(async move {
            let files = images::scan(&images::screenshots_dir(), classic::MAX_IMAGES, &images::cache_dir());
            let hints = binds::load(&binds::keybinds_path());
            let terminal = ashd_svc_apps::terminal_command();
            let wl_copy = which::which("wl-copy").is_ok();
            (files, hints, terminal, wl_copy)
        });
        cx.spawn(async move |this, cx| {
            let (files, hints, terminal, wl_copy) = task.await;
            this.update(cx, |this, cx| {
                if this.scan_seq != seq {
                    return;
                }
                this.files = files;
                this.hints = hints;
                this.terminal = terminal;
                this.wl_copy = wl_copy;
                cx.notify();
            })
            .ok();
        })
        .detach();
        self.sync_shelf(None, cx);
    }

    /// Off the main thread: with `Some(list)` write it, else read the file; then drop the
    /// files that are gone (rewriting the file if that changed it) and thumbnail the rest.
    fn sync_shelf(&mut self, write: Option<Vec<Stored>>, cx: &mut Context<Self>) {
        self.shelf_seq += 1;
        let seq = self.shelf_seq;
        let task = cx.background_spawn(async move {
            let path = shelf::path();
            let stored = write.clone().unwrap_or_else(|| shelf::load(&path));
            let (files, kept) = shelf::resolve(&stored, &images::cache_dir());
            if (write.is_some() || kept != stored)
                && let Err(e) = shelf::save(&path, &kept)
            {
                tracing::warn!("scratchpad: cannot write {}: {e}", path.display());
            }
            (files, kept)
        });
        cx.spawn(async move |this, cx| {
            let (files, kept) = task.await;
            this.update(cx, |this, cx| {
                if this.shelf_seq != seq {
                    return;
                }
                this.shelf = kept;
                this.shelf_files = files;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The niri state changed: remember who has been hidden since when, who had the
    /// keyboard last, and re-scan after a new screenshot.
    fn on_niri(&mut self, cx: &mut Context<Self>) {
        let niri = self.ctx.services.niri.state.read(cx);
        let hidden = hidden_window_ids(niri);
        let first = !self.niri_seen && niri.connected;
        if niri.connected {
            self.niri_seen = true;
        }
        model::track_hidden(&mut self.hidden_since, &hidden, first || !niri.connected, Instant::now());
        if let Some(w) = niri.focused_window().filter(|w| !hidden.contains(&w.id)) {
            self.last_window = Some(w.id);
        }
        if self.last_window.is_some_and(|id| !niri.windows.contains_key(&id)) {
            self.last_window = None;
        }
        let shot = niri.last_screenshot.clone();
        let new_shot = shot != self.last_screenshot;
        self.last_screenshot = shot;
        if new_shot && self.shown {
            self.refresh(cx);
        }
        cx.notify();
    }

    /// A new image in the clipboard may be the screenshot that was just saved (niri's own event
    /// comes when the still is taken, before there is a file).
    fn on_clipboard(&mut self, cx: &mut Context<Self>) {
        let entries = &self.ctx.services.clipboard.state.read(cx).entries;
        let image = entries.iter().filter(|e| e.kind == ashd_svc_clipboard::Kind::Image).map(|e| e.id).max();
        if image != self.last_image {
            self.last_image = image;
            if self.shown && image.is_some() {
                self.refresh(cx);
            }
        }
        cx.notify();
    }

    // ── input ─────────────────────────────────────────────────────────────────

    /// The command row's own keys (it swallows them while it has the focus).
    fn on_input_event(&mut self, ev: &TextInputEvent, cx: &mut Context<Self>) {
        match ev {
            TextInputEvent::Changed => {
                self.note = None;
                cx.notify();
            }
            TextInputEvent::Submit => self.run_command(cx),
            TextInputEvent::Up => self.arrow("up", cx),
            TextInputEvent::Down => self.arrow("down", cx),
            TextInputEvent::Tab => {
                self.refocus = Some(Refocus::Next);
                cx.notify();
            }
            TextInputEvent::Cancel => self.escape(true, cx),
            TextInputEvent::Blur => {}
        }
    }

    /// Every key the panel gets that no field or link took.
    pub(crate) fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if k.modifiers.control || k.modifiers.alt || k.modifiers.platform || k.modifiers.function {
            return;
        }
        let typing = self.input.read(cx).is_focused(window);
        let own = self.focus.is_focused(window);
        match k.key.as_str() {
            "tab" if k.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "escape" => self.escape(typing, cx),
            key @ ("up" | "down" | "left" | "right") if !typing => self.arrow(key, cx),
            "enter" if own => self.activate_selected(cx),
            _ if own || (typing && self.routing) => {
                let Some(text) = k.key_char.as_deref().filter(|c| starts_command(c, typing)) else { return };
                self.type_command(text, window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Put `text` into the command row and move the focus there.
    fn type_command(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| {
            let text = format!("{}{text}", i.text());
            i.set_text(text, cx);
        });
        self.note = None;
        self.input.focus_handle(cx).focus(window, cx);
        self.routing = true;
        // These run right before the frame that gives the field its input handler.
        cx.on_next_frame(window, |this, _, _| this.routing = false);
        cx.notify();
    }

    /// Take back one thing: the armed "Clear", the command, the command row's focus, the panel.
    fn escape(&mut self, typing: bool, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.clear_armed) {
        } else if typing && !self.input.read(cx).text().is_empty() {
            self.input.update(cx, |i, cx| i.clear(cx));
            self.note = None;
        } else if typing {
            self.refocus = Some(Refocus::Panel);
        } else {
            self.ctx.shell.set_scratch_visible(false, cx);
        }
        cx.notify();
    }

    // ── selection ─────────────────────────────────────────────────────────────

    pub(crate) fn select(&mut self, key: ItemKey, cx: &mut Context<Self>) {
        self.selected = Some(key);
        cx.notify();
    }

    fn arrow(&mut self, key: &str, cx: &mut Context<Self>) {
        let d = self.data(cx);
        if let Some(next) = model::arrow(&d.items, d.selected, key) {
            self.select(d.items[next].clone(), cx);
            self.scroll_pending = true;
            self.refocus = Some(Refocus::Panel);
        }
    }

    fn activate_selected(&mut self, cx: &mut Context<Self>) {
        let d = self.data(cx);
        if let Some(key) = d.selected.and_then(|i| d.items.get(i)).cloned() {
            self.activate(key, cx);
        }
    }

    // ── actions ───────────────────────────────────────────────────────────────

    /// The item's primary action: unhide a window, copy a shelf file, a screenshot or a
    /// clipboard entry.
    pub(crate) fn activate(&mut self, key: ItemKey, cx: &mut Context<Self>) {
        match &key {
            ItemKey::Window(id) => self.unhide(*id, cx),
            ItemKey::Shelf(path) => {
                let kind = if images::is_image(path) && path.is_file() {
                    self.copy_file(path.clone(), cx)
                } else {
                    self.copy_uri(path.clone(), cx)
                };
                self.flash(key.clone(), kind, cx);
            }
            ItemKey::Shot(path) => {
                let kind = self.copy_file(path.clone(), cx);
                self.flash(key.clone(), kind, cx);
            }
            ItemKey::Clip(id) | ItemKey::ClipImage(id) => {
                self.ctx.services.clipboard.handle.activate(*id);
                self.flash(key.clone(), FlashKind::Copied, cx);
            }
        }
        self.select(key, cx);
    }

    /// Back to its workspace and focused (niri does both).
    pub(crate) fn unhide(&mut self, id: u64, _cx: &mut Context<Self>) {
        self.ctx.niri_handle.send_action(Action::UnhideWindow { id: Some(id) });
    }

    pub(crate) fn close_window(&mut self, id: u64, _cx: &mut Context<Self>) {
        self.ctx.niri_handle.send_action(Action::CloseWindow { id: Some(id) });
    }

    /// What "Hide the window in focus" would do now; `None`: there is nothing to hide, or no
    /// place to hide it in.
    pub(crate) fn hide_action(&self, cx: &gpui::App) -> Option<Action> {
        let niri = self.ctx.services.niri.state.read(cx);
        plan_scratch_window(ScratchOp::Hide, niri, window_in_focus(niri, self.last_window)).ok()
    }

    pub(crate) fn hide_last_window(&mut self, cx: &mut Context<Self>) {
        if let Some(action) = self.hide_action(cx) {
            self.ctx.niri_handle.send_action(action);
        }
    }

    /// Put an image file on the clipboard with `wl-copy`; without it, open the file.
    /// (`Action::Spawn` has no stdin, so the shell does the redirect.)
    fn copy_file(&mut self, path: PathBuf, cx: &mut Context<Self>) -> FlashKind {
        if self.wl_copy {
            let mime = image_mime(&path).to_string();
            let argv = ["sh".to_string(), "-c".into(), "exec wl-copy --type \"$1\" < \"$2\"".into(), "sh".into(), mime, path.display().to_string()];
            self.ctx.shell.spawn(argv, cx);
            FlashKind::Copied
        } else {
            tracing::warn!("scratchpad: wl-copy not found, opening {} instead", path.display());
            self.open_path(&path, cx);
            FlashKind::Opened
        }
    }

    /// Put a file on the clipboard as a `text/uri-list` (file managers, chats paste it as
    /// the file); without wl-copy, open its folder.
    fn copy_uri(&mut self, path: PathBuf, cx: &mut Context<Self>) -> FlashKind {
        if self.wl_copy {
            let uri = shelf::file_uri(&path);
            let argv = [
                "sh".to_string(),
                "-c".into(),
                "printf '%s\\r\\n' \"$1\" | exec wl-copy --type text/uri-list".into(),
                "sh".into(),
                uri,
            ];
            self.ctx.shell.spawn(argv, cx);
            FlashKind::Copied
        } else {
            self.open_shelf_location(&path, cx);
            FlashKind::Opened
        }
    }

    // ── shelf and drag and drop ───────────────────────────────────────────────

    /// Files dropped on the panel: on top of the shelf.
    pub(crate) fn drop_files(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let mut list = self.shelf.clone();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        if shelf::add(&mut list, paths, now) == 0 {
            return;
        }
        tracing::info!("scratchpad: {} file(s) dropped on the shelf", paths.len());
        if let Some(first) = list.first() {
            self.selected = Some(ItemKey::Shelf(first.path.clone()));
            self.scroll_pending = true;
        }
        self.shelf = list.clone();
        self.sync_shelf(Some(list), cx);
        cx.notify();
    }

    pub(crate) fn remove_from_shelf(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        if self.selected.as_ref().is_some_and(|k| *k == ItemKey::Shelf(path.to_path_buf())) {
            self.selected = None;
        }
        let mut list = self.shelf.clone();
        if shelf::remove(&mut list, path) {
            self.shelf = list.clone();
            self.shelf_files.retain(|f| f.path != path);
            self.sync_shelf(Some(list), cx);
        }
        cx.notify();
    }

    /// A folder opens itself, a file its folder.
    pub(crate) fn open_shelf_location(&self, path: &std::path::Path, cx: &gpui::App) {
        if path.is_dir() {
            self.open_path(path, cx);
        } else if let Some(dir) = path.parent() {
            self.open_path(dir, cx);
        }
    }

    /// A window row is being dragged; `outside`: the pointer is past the panel's edge.
    pub(crate) fn window_drag_moved(&mut self, id: u64, outside: bool, cx: &mut Context<Self>) {
        if self.window_drag != Some((id, outside)) {
            self.window_drag = Some((id, outside));
            cx.notify();
        }
    }

    /// The button came up: a window row released outside the panel comes back.
    pub(crate) fn window_drag_released(&mut self, outside: bool, cx: &mut Context<Self>) {
        if let Some((id, was_outside)) = self.window_drag.take() {
            if outside && was_outside {
                self.unhide(id, cx);
            }
            cx.notify();
        }
    }

    pub(crate) fn open_path(&self, path: &std::path::Path, cx: &gpui::App) {
        self.ctx.shell.spawn(["xdg-open".to_string(), path.display().to_string()], cx);
    }

    /// Secondary action on a copied image: open it.
    pub(crate) fn open_clip_image(&self, id: u64, cx: &gpui::App) {
        let path = self.ctx.services.clipboard.state.read(cx).entry(id).and_then(|e| e.image.as_ref().map(|i| i.path.clone()));
        if let Some(path) = path {
            self.open_path(&path, cx);
        }
    }

    pub(crate) fn open_screenshots_folder(&mut self, cx: &mut Context<Self>) {
        let dir = cx.background_spawn(async { images::screenshots_dir() });
        cx.spawn(async move |this, cx| {
            let dir = dir.await;
            this.update(cx, |this, cx| this.open_path(&dir, cx)).ok();
        })
        .detach();
    }

    pub(crate) fn open_clipboard_manager(&mut self, cx: &mut Context<Self>) {
        self.ctx.shell.request(Request::Clipboard { op: PanelOp::Open }, None, cx);
    }

    pub(crate) fn toggle_pin(&mut self, id: u64, pinned: bool, _cx: &mut Context<Self>) {
        self.ctx.services.clipboard.handle.set_pinned(id, !pinned);
    }

    pub(crate) fn delete_clip(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.selected == Some(ItemKey::Clip(id)) {
            self.selected = None;
        }
        self.ctx.services.clipboard.handle.remove(id);
        cx.notify();
    }

    /// Clear everything unpinned — after a second click.
    pub(crate) fn clear_history(&mut self, cx: &mut Context<Self>) {
        if self.clear_armed {
            self.clear_armed = false;
            self.selected = None;
            self.ctx.services.clipboard.handle.clear_unpinned();
        } else {
            self.clear_armed = true;
            self.disarm_later(cx);
        }
        cx.notify();
    }

    /// Run the typed command in a terminal that stays open until Enter; the panel stays too.
    fn run_command(&mut self, cx: &mut Context<Self>) {
        let command = self.input.read(cx).text().trim().to_string();
        if command.is_empty() {
            return;
        }
        let argv = command_argv(self.terminal_argv(cx), &command);
        let program = argv[0].clone();
        let found = cx.background_spawn(async move { which::which(program).is_ok() });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            this.update(cx, |this, cx| {
                if found {
                    this.ctx.shell.spawn(argv, cx);
                    // Not what was typed since.
                    if this.input.read(cx).text().trim() == command {
                        this.input.update(cx, |i, cx| i.clear(cx));
                    }
                } else {
                    this.note = Some("No terminal found".into());
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// `shell.json`'s `apps.terminal`, else the first terminal found at start.
    pub(crate) fn terminal_argv(&self, cx: &gpui::App) -> Vec<String> {
        config(cx)
            .apps
            .terminal
            .as_deref()
            .and_then(ashd_svc_apps::terminal_for)
            .unwrap_or_else(|| self.terminal.clone())
    }

    // ── timers ────────────────────────────────────────────────────────────────

    fn flash(&mut self, key: ItemKey, kind: FlashKind, cx: &mut Context<Self>) {
        self.flash = Some((key, kind));
        self.flash_seq += 1;
        let seq = self.flash_seq;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FLASH).await;
            this.update(cx, |this, cx| {
                if this.flash_seq == seq {
                    this.flash = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn disarm_later(&mut self, cx: &mut Context<Self>) {
        self.arm_seq += 1;
        let seq = self.arm_seq;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ARM).await;
            this.update(cx, |this, cx| {
                if this.arm_seq == seq && this.clear_armed {
                    this.clear_armed = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

/// Whether a key that typed `text` goes into the command row: anything printable, but a command
/// does not start with a space.
fn starts_command(text: &str, typing: bool) -> bool {
    !text.is_empty() && !text.chars().any(char::is_control) && (typing || text != " ")
}

/// `terminal` running `command` in a shell, then waiting for Enter.
fn command_argv(terminal: Vec<String>, command: &str) -> Vec<String> {
    let mut argv = terminal;
    argv.extend(
        ["sh", "-c", "eval \"$1\"; printf '\\n[done] press enter to close '; read -r _", "sh", command].map(String::from),
    );
    argv
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_goes_to_the_shell_as_one_argument() {
        let argv = command_argv(vec!["kitty".into()], "echo \"a b\" | wc; ls");
        assert_eq!(argv[..3], ["kitty", "sh", "-c"]);
        assert_eq!(argv.last().map(String::as_str), Some("echo \"a b\" | wc; ls"), "not spliced into the script");
    }

    #[test]
    fn what_starts_a_command() {
        assert!(starts_command("l", false) && starts_command("ж", false) && starts_command("~", false));
        assert!(!starts_command(" ", false) && starts_command(" ", true));
        assert!(!starts_command("\u{8}", true) && !starts_command("", true));
    }
}
