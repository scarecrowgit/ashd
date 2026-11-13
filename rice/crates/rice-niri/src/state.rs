use std::collections::HashMap;

use niri_ipc::{
    Cast, Event, KeyboardLayouts, Output, Window, Workspace,
    state::{
        CastsState, ConfigState, EventStreamStatePart, KeyboardLayoutsState, OverviewState,
        TouchpadState, WindowsState, WorkspacesState,
    },
};

use crate::strip::{self, Strip};

/// Snapshot of the compositor as seen through the event stream. Cheap enough to clone
/// on every event (a few dozen windows).
#[derive(Clone, Debug, Default)]
pub struct NiriState {
    /// The event stream is connected. When false everything else is the last known state.
    pub connected: bool,
    /// By workspace id.
    pub workspaces: HashMap<u64, Workspace>,
    /// By window id.
    pub windows: HashMap<u64, Window>,
    pub keyboard_layouts: Option<KeyboardLayouts>,
    pub overview_open: bool,
    /// The last config (re)load failed.
    pub config_failed: bool,
    pub casts: HashMap<u64, Cast>,
    pub touchpad_on: bool,
    /// By output (connector) name, e.g. `DP-1`. Refreshed on connect and whenever
    /// workspaces change (outputs have no event of their own).
    pub outputs: HashMap<String, Output>,
    /// Path of the last screenshot niri saved (`Event::ScreenshotCaptured`).
    pub last_screenshot: Option<String>,
}

impl NiriState {
    /// Apply one event using niri-ipc's reducers. Returns `true` if the event changed
    /// workspaces (callers refresh [`Self::outputs`] then).
    pub fn apply(&mut self, event: Event) -> bool {
        let workspaces_changed = matches!(event, Event::WorkspacesChanged { .. });

        let mut ws = WorkspacesState { workspaces: std::mem::take(&mut self.workspaces) };
        let rest = ws.apply(event);
        self.workspaces = ws.workspaces;
        let Some(event) = rest else { return workspaces_changed };

        let mut win = WindowsState { windows: std::mem::take(&mut self.windows) };
        let rest = win.apply(event);
        self.windows = win.windows;
        let Some(event) = rest else { return false };

        let mut kb = KeyboardLayoutsState { keyboard_layouts: self.keyboard_layouts.take() };
        let rest = kb.apply(event);
        self.keyboard_layouts = kb.keyboard_layouts;
        let Some(event) = rest else { return false };

        let mut ov = OverviewState { is_open: self.overview_open };
        let rest = ov.apply(event);
        self.overview_open = ov.is_open;
        let Some(event) = rest else { return false };

        let mut cfg = ConfigState { failed: self.config_failed };
        let rest = cfg.apply(event);
        self.config_failed = cfg.failed;
        let Some(event) = rest else { return false };

        let mut casts = CastsState { casts: std::mem::take(&mut self.casts) };
        let rest = casts.apply(event);
        self.casts = casts.casts;
        let Some(event) = rest else { return false };

        let mut tp = TouchpadState { on: self.touchpad_on };
        let rest = tp.apply(event);
        self.touchpad_on = tp.on;
        let Some(event) = rest else { return false };

        if let Event::ScreenshotCaptured { path } = event {
            self.last_screenshot = path;
        }
        false
    }

    /// Workspaces of `output`, in on-screen order (`idx`).
    pub fn workspaces_on(&self, output: &str) -> Vec<&Workspace> {
        let mut v: Vec<_> =
            self.workspaces.values().filter(|w| w.output.as_deref() == Some(output)).collect();
        v.sort_by_key(|w| w.idx);
        v
    }

    /// All workspaces sorted by (output, idx).
    pub fn workspaces_sorted(&self) -> Vec<&Workspace> {
        let mut v: Vec<_> = self.workspaces.values().collect();
        v.sort_by(|a, b| a.output.cmp(&b.output).then(a.idx.cmp(&b.idx)));
        v
    }

    /// The globally focused workspace.
    pub fn focused_workspace(&self) -> Option<&Workspace> {
        self.workspaces.values().find(|w| w.is_focused)
    }

    /// The visible workspace of `output`.
    pub fn active_workspace(&self, output: &str) -> Option<&Workspace> {
        self.workspaces.values().find(|w| w.is_active && w.output.as_deref() == Some(output))
    }

    /// Name of the focused output (output of the focused workspace).
    pub fn focused_output(&self) -> Option<&str> {
        self.focused_workspace().and_then(|w| w.output.as_deref())
    }

    pub fn focused_window(&self) -> Option<&Window> {
        self.windows.values().find(|w| w.is_focused)
    }

    /// Windows on workspace `id`, tiled first in strip order, then floating by id.
    pub fn windows_on(&self, workspace_id: u64) -> Vec<&Window> {
        let mut v: Vec<_> =
            self.windows.values().filter(|w| w.workspace_id == Some(workspace_id)).collect();
        v.sort_by_key(|w| (w.layout.pos_in_scrolling_layout.unwrap_or((usize::MAX, usize::MAX)), w.id));
        v
    }

    /// Windows whose app id is `app_id` (any workspace), sorted by id.
    pub fn windows_of_app(&self, app_id: &str) -> Vec<&Window> {
        let mut v: Vec<_> = self.windows.values().filter(|w| w.app_id.as_deref() == Some(app_id)).collect();
        v.sort_by_key(|w| w.id);
        v
    }

    /// Scrolling-strip columns of workspace `id`.
    pub fn strip(&self, workspace_id: u64) -> Strip {
        strip::strip(self.windows.values().filter(|w| w.workspace_id == Some(workspace_id)))
    }

    /// Current keyboard layout name (`English (US)`), if known.
    pub fn current_layout(&self) -> Option<&str> {
        let kb = self.keyboard_layouts.as_ref()?;
        kb.names.get(kb.current_idx as usize).map(String::as_str)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use niri_ipc::{Window, WindowLayout, Workspace};

    use super::*;

    pub fn ws(id: u64, idx: u8, output: &str, active: bool, focused: bool) -> Workspace {
        Workspace {
            id,
            idx,
            name: None,
            output: Some(output.into()),
            is_urgent: false,
            is_active: active,
            is_focused: focused,
            active_window_id: None,
        }
    }

    pub fn win(id: u64, ws: u64, pos: Option<(usize, usize)>, w: f64, focused: bool) -> Window {
        Window {
            id,
            title: Some(format!("w{id}")),
            app_id: Some(if id.is_multiple_of(2) { "kitty".into() } else { "zen".into() }),
            pid: None,
            workspace_id: Some(ws),
            is_focused: focused,
            is_floating: pos.is_none(),
            is_urgent: false,
            layout: WindowLayout {
                pos_in_scrolling_layout: pos,
                tile_size: (w, 1000.0),
                window_size: (w as i32, 1000),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0.0, 0.0),
            },
            focus_timestamp: None,
        }
    }

    #[test]
    fn reducer() {
        let mut s = NiriState::default();
        assert!(s.apply(Event::WorkspacesChanged {
            workspaces: vec![ws(1, 1, "DP-1", true, true), ws(2, 2, "DP-1", false, false), ws(3, 1, "HDMI-A-1", true, false)],
        }));
        s.apply(Event::WindowsChanged { windows: vec![win(10, 1, Some((1, 1)), 600.0, true), win(11, 2, Some((1, 1)), 400.0, false)] });
        assert_eq!(s.focused_window().map(|w| w.id), Some(10));
        assert_eq!(s.workspaces_on("DP-1").iter().map(|w| w.id).collect::<Vec<_>>(), vec![1, 2]);

        s.apply(Event::WorkspaceActivated { id: 2, focused: true });
        assert_eq!(s.focused_workspace().map(|w| w.id), Some(2));
        assert_eq!(s.active_workspace("DP-1").map(|w| w.id), Some(2));
        assert_eq!(s.active_workspace("HDMI-A-1").map(|w| w.id), Some(3));

        s.apply(Event::WindowFocusChanged { id: Some(11) });
        assert_eq!(s.focused_window().map(|w| w.id), Some(11));
        s.apply(Event::WindowClosed { id: 11 });
        assert!(s.focused_window().is_none());

        s.apply(Event::KeyboardLayoutsChanged {
            keyboard_layouts: KeyboardLayouts { names: vec!["English (US)".into(), "Russian".into()], current_idx: 0 },
        });
        s.apply(Event::KeyboardLayoutSwitched { idx: 1 });
        assert_eq!(s.current_layout(), Some("Russian"));
        s.apply(Event::OverviewOpenedOrClosed { is_open: true });
        assert!(s.overview_open);
        s.apply(Event::ScreenshotCaptured { path: Some("/tmp/a.png".into()) });
        assert_eq!(s.last_screenshot.as_deref(), Some("/tmp/a.png"));
    }
}
