//! Keybinding cheatsheet (board Cheatsheet): a centred modal over a scrim. The header is the
//! question "Which key?"; below, the binds of `/etc/ashd/keybinds.json` (override:
//! `$ASHD_KEYBINDS`) as groups in four columns. There is one sheet for both workspace modes: a
//! bind whose action differs between strip and canvas has a row with one line per mode.
//!
//! Typing fades what does not match, nothing moves; Up / Down scroll when the content is
//! taller than the output, Escape closes. `ashd cheatsheet [--open|--close]` toggles it.
//!
//! Owner: cheatsheet. Data (loading, keycaps, filter, columns): `keys.rs`; layout: `view.rs`.

mod classic;
pub mod keys;
mod view;

use std::path::PathBuf;

use gpui::{AppContext as _, Context, Entity, Focusable as _, ScrollHandle, Window, point, px};
use ashd_ipc::{PanelOp, Request, Response};
use ashd_shell_core::{ModalStyle, Panel, PanelContext, PanelId, Placement};
use ashd_ui::{Design, TextInput, TextInputEvent, theme};

use keys::{LoadError, Section};

/// What the file read gave.
pub(crate) enum Load {
    /// Reading in the background (a few ms).
    Loading,
    Ready(Vec<Section>),
    Missing,
    Invalid(String),
}

pub struct CheatsheetPanel {
    pub(crate) ctx: PanelContext,
    pub(crate) input: Entity<TextInput>,
    pub(crate) load: Load,
    pub(crate) path: PathBuf,
    pub(crate) scroll: ScrollHandle,
    /// Bumped per open: a late read of a previous open must not overwrite a newer one.
    seq: u64,
    pub(crate) classic: classic::ClassicState,
}

fn placeholder(design: Design) -> &'static str {
    match design {
        Design::Classic => "filter",
        Design::Lumen => "Which key?",
    }
}

impl Panel for CheatsheetPanel {
    const ID: PanelId = PanelId("cheatsheet");
    const PLACEMENT: Placement = Placement::Modal(ModalStyle::SCRIM);

    fn new(ctx: PanelContext, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new(placeholder(theme(cx).design), cx));
        cx.subscribe(&input, |this: &mut Self, _, ev: &TextInputEvent, cx| this.on_input_event(ev, cx)).detach();
        Self {
            ctx,
            input,
            load: Load::Loading,
            path: keys::keybinds_path(),
            scroll: ScrollHandle::new(),
            seq: 0,
            classic: Default::default(),
        }
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        let Request::Cheatsheet { op } = request else { return None };
        let open = self.ctx.shell.modal(cx).is_some_and(|m| m.panel == Self::ID);
        match (op, open) {
            (PanelOp::Open, _) | (PanelOp::Toggle, false) => self.ctx.shell.open_modal(Self::ID, None, cx),
            (PanelOp::Close, _) | (PanelOp::Toggle, true) => self.ctx.shell.close_modal(cx),
        }
        Some(Response::Ok)
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.focus_handle(cx).focus(window, cx);
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.seq += 1;
        let seq = self.seq;
        // Re-read on every open: the NixOS switch may have replaced the file.
        self.path = keys::keybinds_path();
        let path = self.path.clone();
        self.load = Load::Loading;
        let task = cx.background_spawn(async move { keys::load(&path) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.seq != seq {
                    return;
                }
                this.load = match result {
                    Ok(binds) => {
                        this.classic.sections = classic::keys::sections(&binds);
                        Load::Ready(keys::sections(&binds))
                    }
                    Err(LoadError::Missing) => Load::Missing,
                    Err(LoadError::Invalid(why)) => {
                        tracing::warn!("cheatsheet: {}: {why}", this.path.display());
                        Load::Invalid(why)
                    }
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn on_design(&mut self, design: Design, _: Option<&mut Window>, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| i.set_placeholder(placeholder(design), cx));
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    fn on_close(&mut self, cx: &mut Context<Self>) {
        self.seq += 1;
        self.input.update(cx, |i, cx| i.set_text("", cx));
    }
}

fn row_h(design: Design) -> f32 {
    match design {
        Design::Classic => classic::keys::ROW_H,
        Design::Lumen => keys::ROW_H,
    }
}

impl CheatsheetPanel {
    fn on_input_event(&mut self, ev: &TextInputEvent, cx: &mut Context<Self>) {
        match ev {
            // Filtering is instant: the next render reads the text.
            TextInputEvent::Changed => {
                // the old sheet leaves the misses out: what is left starts at the top
                if theme(cx).design == Design::Classic {
                    self.scroll.set_offset(point(px(0.), px(0.)));
                }
                cx.notify();
            }
            TextInputEvent::Cancel => self.ctx.shell.close_modal(cx),
            TextInputEvent::Up => self.scroll_by(-2.0 * row_h(theme(cx).design), cx),
            TextInputEvent::Down => self.scroll_by(2.0 * row_h(theme(cx).design), cx),
            TextInputEvent::Tab | TextInputEvent::Submit | TextInputEvent::Blur => {}
        }
    }

    /// Positive = further down. GPUI clamps the offset to the content on the next paint.
    fn scroll_by(&mut self, dy: f32, cx: &mut Context<Self>) {
        let off = self.scroll.offset();
        let max = self.scroll.max_offset().y;
        let y = (off.y - px(dy)).clamp(-max, px(0.));
        if y != off.y {
            self.scroll.set_offset(point(off.x, y));
            cx.notify();
        }
    }

    pub(crate) fn query(&self, cx: &gpui::App) -> String {
        self.input.read(cx).text().to_string()
    }
}
