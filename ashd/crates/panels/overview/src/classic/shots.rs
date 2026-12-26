//! Live pictures of the windows on the canvas map (the app's glyph until one arrives). niri takes
//! them, so they are asked for only while the Classic map is open.

use std::{cell::Cell, rc::Rc, time::Instant};

use gpui::{AppContext as _, Bounds, Context, Pixels, Window};
use ashd_shell_core::window_shots;
use ashd_ui::{Design, theme};

use super::geom;
use crate::CanvasMapPanel;

/// What only the old page has.
#[derive(Default)]
pub(crate) struct MapState {
    pub(crate) shots: window_shots::Thumbs,
    /// Screen bounds of the map (for clicks), recorded while painting.
    pub(crate) map_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Counts openings, so a refresh loop of an earlier one stops.
    open_seq: u64,
    /// Device scale of the modal's display (picture resolution).
    scale: f32,
}

impl CanvasMapPanel {
    /// The map opened.
    pub(crate) fn classic_opened(&mut self, window: &Window, cx: &mut Context<Self>) {
        // counted in both designs: a loop of the last opening ends
        self.classic.open_seq += 1;
        if theme(cx).design != Design::Classic {
            return;
        }
        self.classic.scale = window.scale_factor();
        cx.background_spawn(async { window_shots::prepare() }).detach();
        self.want_shots(cx);
        self.shots_loop(cx);
    }

    /// The windows changed while it is open.
    pub(crate) fn classic_refreshed(&mut self, cx: &mut Context<Self>) {
        if theme(cx).design != Design::Classic {
            return;
        }
        let wins = &self.model.wins;
        for old in self.classic.shots.retain(|id| wins.contains_key(&id)) {
            cx.drop_image(old, None);
        }
        self.want_shots(cx);
    }

    /// The map closed.
    pub(crate) fn classic_closed(&mut self) {
        self.classic.shots.cancel();
    }

    /// Queue pictures of the windows on the map, the selected one first.
    fn want_shots(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let Some(canvas) = self.row().and_then(|r| r.canvas.as_ref()) else { return };
        let mut ids: Vec<u64> = canvas.windows.iter().map(|(id, _)| *id).collect();
        ids.sort_by_key(|id| Some(*id) != self.sel);
        self.classic.shots.want(ids, Instant::now());
        self.pump_shots(cx);
    }

    /// Take the next queued picture (one at a time: niri renders it on its main thread).
    fn pump_shots(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.classic.shots.start_next() else { return };
        let (path, action) = window_shots::request(id);
        let handle = self.ctx.niri_handle.clone();
        let s = self.classic.scale.max(1.0);
        let max = ((geom::SHOT_MAX_W * s).round() as u32, (geom::SHOT_MAX_H * s).round() as u32);
        cx.spawn(async move |this, cx| {
            let ok = handle.action(action).await.is_ok();
            let image = if ok { cx.background_executor().spawn(async move { window_shots::load(&path, max) }).await } else { None };
            this.update(cx, |this, cx| {
                if let Some(old) = this.classic.shots.finish(id, image, Instant::now()) {
                    cx.drop_image(old, None);
                }
                cx.notify();
                if this.open {
                    this.pump_shots(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Retake the pictures every `window_shots::REFRESH` while this opening lasts.
    fn shots_loop(&mut self, cx: &mut Context<Self>) {
        let seq = self.classic.open_seq;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(window_shots::REFRESH).await;
                let live = this
                    .update(cx, |this, cx| {
                        let live = this.open && this.classic.open_seq == seq;
                        if live {
                            this.want_shots(cx);
                        }
                        live
                    })
                    .unwrap_or(false);
                if !live {
                    break;
                }
            }
        })
        .detach();
    }
}
