//! niri sequences the overview, the canvas map and the edge hints run (each awaited in order,
//! off the main thread's critical path: `cx.spawn` + the ashd-niri thread).
//!
//! niri's canvas actions act on the *focused* workspace, so flying on a canvas that is not
//! focused focuses it first. A fly with a zoom is `CanvasSetZoom` (niri keeps the centre and
//! clamps to its zoom steps), then a read of the view, then the `CanvasPanTo` computed for the
//! zoom niri actually took.

use gpui::App;
use ashd_niri::{
    NiriHandle,
    canvas::pan_to_center,
    niri_ipc::{Action, CanvasViewState, Request, Response, WorkspaceReferenceArg},
};

/// Where to fly: a plane point to centre, and optionally a zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub ws: u64,
    pub center: (f64, f64),
    pub zoom: Option<f64>,
}

async fn view_of(handle: &NiriHandle, ws: u64) -> Option<CanvasViewState> {
    match handle.request(Request::CanvasViews).await {
        Ok(Response::CanvasViews(v)) => v.into_iter().find(|v| v.workspace_id == ws),
        Ok(other) => {
            tracing::warn!("niri CanvasViews: unexpected reply {other:?}");
            None
        }
        Err(e) => {
            tracing::warn!("niri CanvasViews: {e}");
            None
        }
    }
}

/// Fly canvas `f.ws` (focusing it first when `focus_first`).
pub fn fly(handle: &NiriHandle, focus_first: bool, f: Flight, cx: &mut App) {
    let handle = handle.clone();
    cx.spawn(async move |_| {
        if focus_first
            && let Err(e) = handle.action(Action::FocusWorkspace { reference: WorkspaceReferenceArg::Id(f.ws) }).await
        {
            tracing::warn!("overview: focus workspace {}: {e}", f.ws);
            return;
        }
        let Some(mut view) = view_of(&handle, f.ws).await else { return };
        if let Some(z) = f.zoom.filter(|z| z.is_finite() && *z > 0.0)
            && (view.target_zoom - z).abs() > 1e-3
        {
            if let Err(e) = handle.action(Action::CanvasSetZoom { zoom: z }).await {
                tracing::warn!("overview: canvas zoom: {e}");
                return;
            }
            let Some(v) = view_of(&handle, f.ws).await else { return };
            view = v;
        }
        if let Err(e) = handle.action(pan_to_center(&view, f.center)).await {
            tracing::warn!("overview: canvas pan: {e}");
        }
    })
    .detach();
}

/// Run `actions` in order, focusing workspace `focus_ws` first when given.
pub fn run(handle: &NiriHandle, focus_ws: Option<u64>, actions: Vec<Action>, cx: &mut App) {
    let handle = handle.clone();
    cx.spawn(async move |_| {
        if let Some(ws) = focus_ws
            && let Err(e) = handle.action(Action::FocusWorkspace { reference: WorkspaceReferenceArg::Id(ws) }).await
        {
            tracing::warn!("overview: focus workspace {ws}: {e}");
            return;
        }
        for a in actions {
            let name = format!("{a:?}");
            if let Err(e) = handle.action(a).await {
                tracing::warn!("overview: niri {name}: {e}");
                return;
            }
        }
    })
    .detach();
}
