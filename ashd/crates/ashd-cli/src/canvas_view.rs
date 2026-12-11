//! `ashd canvas-view <N> [--save]` without a running shell: the saved views file
//! (`ashd_tokens::canvas_views`) plus niri actions on the focused canvas workspace. The
//! overview panel does the same when the shell runs (`Request::CanvasView`).
//!
//! Owner: overview.

use anyhow::{Context as _, bail};
use ashd_ipc::CanvasViewOp;
use ashd_niri::{
    NiriState,
    blocking::Connection,
    canvas,
    niri_ipc::{Action, CanvasViewState, Event, Request, Response},
};
use ashd_tokens::canvas_views::{self, CanvasViews, SavedView};

/// Run `op`; `Some(message)` to print.
pub fn run(op: CanvasViewOp) -> anyhow::Result<Option<String>> {
    let slot = match op {
        CanvasViewOp::Go(n) | CanvasViewOp::Save(n) => n,
    };
    if !canvas_views::valid_slot(slot) {
        bail!("view {slot}: views are 1 to {}", canvas_views::SLOTS);
    }
    let mut conn = Connection::connect().context("ashd-shell is not running and niri is not reachable")?;
    let Response::Workspaces(workspaces) = conn.request(&Request::Workspaces)? else {
        bail!("unexpected niri reply to Workspaces");
    };
    let mut state = NiriState::default();
    state.apply(Event::WorkspacesChanged { workspaces });
    let ws = state.focused_workspace().context("niri reports no focused workspace")?.clone();
    if !state.is_canvas(ws.id) {
        bail!("the focused workspace is not a canvas (Super+G switches it)");
    }
    let key = canvas_views::canvas_key(ws.name.as_deref(), ws.output.as_deref(), state.visible_number(ws.id));
    let view = canvas_view(&mut conn, ws.id)?;
    let path = canvas_views::path();
    match op {
        CanvasViewOp::Save(n) => {
            let mut all = CanvasViews::load(&path);
            let (cx, cy) = canvas::target_center(&view);
            all.set(&key, n, SavedView { cx, cy, zoom: view.target_zoom });
            all.save(&path).with_context(|| format!("writing {}", path.display()))?;
            Ok(Some(format!("saved view {n} of {key}")))
        }
        CanvasViewOp::Go(n) => {
            let saved = CanvasViews::load(&path).get(&key, n).with_context(|| format!("no view {n} saved for {key}"))?;
            let mut view = view;
            if (view.target_zoom - saved.zoom).abs() > 1e-3 {
                conn.action(Action::CanvasSetZoom { zoom: saved.zoom })?;
                // the pan offset depends on the zoom niri actually took (it clamps)
                view = canvas_view(&mut conn, ws.id)?;
            }
            conn.action(canvas::pan_to_center(&view, (saved.cx, saved.cy)))?;
            Ok(None)
        }
    }
}

fn canvas_view(conn: &mut Connection, ws: u64) -> anyhow::Result<CanvasViewState> {
    let Response::CanvasViews(views) = conn.request(&Request::CanvasViews)? else {
        bail!("unexpected niri reply to CanvasViews (not the ashd niri fork?)");
    };
    views.into_iter().find(|v| v.workspace_id == ws).context("niri reports no view for the focused canvas")
}
