//! The face of the Classic design (`ashd_ui::Design::Classic`), from `08ac11d`: the card with its
//! header and footer, and the chip it collapses to.

use std::path::PathBuf;

use gpui::{App, AppContext as _, Context, Entity, Global};
use ashd_panel_canvas_hud::classic::common::Hover;

use crate::MinimapPanel;

mod view;

/// The map's content box (desk-05 `236×143`, plus a 1px border outside).
pub(crate) const MAP: (f64, f64) = (236.0, 143.0);

/// What only the card has.
pub(crate) struct State {
    pub(crate) collapsed: Entity<bool>,
    pub(crate) hover: Hover,
}

impl State {
    pub(crate) fn new(cx: &mut Context<MinimapPanel>) -> Self {
        let collapsed = collapsed_entity(cx);
        cx.observe(&collapsed, |_, _, cx| cx.notify()).detach();
        Self { collapsed, hover: Hover::default() }
    }
}

// ── collapsed state (shared by every display, persisted) ──────────────────────

struct CollapsedGlobal(Entity<bool>);

impl Global for CollapsedGlobal {}

fn collapsed_path() -> PathBuf {
    ashd_tokens::state::state_dir().join("minimap-collapsed")
}

fn collapsed_entity(cx: &mut App) -> Entity<bool> {
    if let Some(g) = cx.try_global::<CollapsedGlobal>() {
        return g.0.clone();
    }
    let entity = cx.new(|_| false);
    cx.set_global(CollapsedGlobal(entity.clone()));
    let task = cx.background_spawn(async move { std::fs::read_to_string(collapsed_path()).ok() });
    let weak = entity.downgrade();
    cx.spawn(async move |cx| {
        if let Some(text) = task.await {
            let on = text.trim() == "1";
            let _ = weak.update(cx, |c, cx| {
                if *c != on {
                    *c = on;
                    cx.notify();
                }
            });
        }
    })
    .detach();
    entity
}

fn set_collapsed(entity: &Entity<bool>, on: bool, cx: &mut App) {
    entity.update(cx, |c, cx| {
        *c = on;
        cx.notify();
    });
    cx.background_spawn(async move {
        let path = collapsed_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = ashd_tokens::state::write_atomic(&path, if on { b"1\n" } else { b"0\n" }) {
            tracing::warn!("minimap: cannot persist the collapsed state: {e}");
        }
    })
    .detach();
}
