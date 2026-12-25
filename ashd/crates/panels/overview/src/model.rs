//! The open windows by workspace, as plain data (no GPUI): what the search surface searches and
//! the canvas map draws (the plane's windows, groups and view). Built from a [`NiriState`]
//! snapshot and the live views ([`build`]); a panel rebuilds it when either changes and redraws
//! only when it differs.
//!
//! Canvas windows and groups are in plane coordinates. Views are the *settled* ones
//! (`target_*`), so a pan animating underneath does not redraw the map every frame.

use std::collections::HashMap;

use ashd_niri::{
    NiriState, PlaneRect,
    canvas::target_plane_rect,
    niri_ipc::{CanvasRegion, CanvasViewState, Window, Workspace},
    LiveViews,
};

/// Margin (plane px) within which two loose canvas windows count as one group.
pub const CLUSTER_GAP: f64 = 600.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub title: String,
    pub app_id: String,
    /// The app's display name (desktop entry), else the app id.
    pub app: String,
    pub ws: u64,
    pub focused: bool,
}

impl Win {
    pub fn label(&self) -> &str {
        if self.title.trim().is_empty() { &self.app } else { &self.title }
    }
}

/// A fly target on a canvas: a named region (`canvas-add-region`, config), or a cluster of
/// windows that are in no region (named after its most common app).
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub rect: PlaneRect,
    pub windows: Vec<u64>,
    /// A named region of the compositor (else an automatic cluster).
    pub region: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct CanvasRow {
    /// `(id, plane rect)` by id.
    pub windows: Vec<(u64, PlaneRect)>,
    /// Those that stay on the screen when the view moves.
    pub pinned: Vec<u64>,
    pub view: Option<CanvasViewState>,
    pub groups: Vec<Group>,
}

impl CanvasRow {
    /// The plane rect the output shows once the view settles.
    pub fn visible(&self) -> Option<PlaneRect> {
        self.view.as_ref().map(target_plane_rect)
    }

    /// Windows ∪ regions ∪ the visible view; `None` for an empty plane without a view.
    pub fn bounds(&self) -> Option<PlaneRect> {
        let regions = self.view.as_ref().map(|v| v.regions.as_slice()).unwrap_or_default();
        let mut b = self
            .windows
            .iter()
            .map(|(_, r)| *r)
            .chain(regions.iter().map(|r| PlaneRect::new(r.x, r.y, r.w, r.h)))
            .reduce(|a, b| a.union(&b));
        if let Some(v) = self.visible() {
            b = Some(b.map_or(v, |b| b.union(&v)));
        }
        b
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub ws: u64,
    pub output: String,
    /// What the user sees (`visible_number`, a fullscreen workspace: its desk's).
    pub number: Option<usize>,
    /// The workspace's name; for the unnamed workspace of a fullscreen window its app.
    pub name: Option<String>,
    /// Shown on its output now.
    pub active: bool,
    /// The focused workspace.
    pub focused: bool,
    /// The plane of a canvas workspace with windows.
    pub canvas: Option<CanvasRow>,
    /// Its windows (strip: column by column, then the floating ones; canvas: by x, then y).
    pub order: Vec<u64>,
}

impl Row {
    /// `2 code`, `5` (no name): the plain numbers of the rail.
    pub fn label(&self) -> String {
        let num = self.number.map(|n| n.to_string()).unwrap_or_else(|| "·".into());
        match self.name.as_deref().filter(|n| !n.is_empty()) {
            Some(n) => format!("{num} {n}"),
            None => num,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    /// By output from left to right (logical x), on-screen order within one.
    pub rows: Vec<Row>,
    pub wins: HashMap<u64, Win>,
    /// The window that has (or gets back) the keyboard focus.
    pub focus: Option<u64>,
}

/// The window that has (or gets back) the focus: niri's focused window, else the active window of
/// the focused workspace (while the overview holds the keyboard niri reports none focused).
pub fn current_window(niri: &NiriState) -> Option<u64> {
    niri.focused_window().map(|w| w.id).or_else(|| niri.focused_workspace().and_then(|ws| ws.active_window_id))
}

/// Build the model. `app_name` maps an app id to its display name.
pub fn build(niri: &NiriState, views: &LiveViews, app_name: &dyn Fn(&str) -> Option<String>) -> Model {
    let focus = current_window(niri);
    let mut outputs: Vec<&str> = niri.workspaces.values().filter_map(|w| w.output.as_deref()).collect();
    outputs.sort_unstable();
    outputs.dedup();
    outputs.sort_by_key(|name| {
        let logical = niri.outputs.get(*name).and_then(|o| o.logical.as_ref());
        logical.map_or((i32::MAX, 0), |l| (l.x, l.y))
    });
    let mut wins = HashMap::new();
    let mut rows = Vec::new();
    for output in outputs {
        for ws in niri.workspaces_on(output) {
            rows.push(build_row(niri, views, ws, output, focus, app_name, &mut wins));
        }
    }
    Model { rows, wins, focus }
}

fn build_row(
    niri: &NiriState,
    views: &LiveViews,
    ws: &Workspace,
    output: &str,
    focus: Option<u64>,
    app_name: &dyn Fn(&str) -> Option<String>,
    wins: &mut HashMap<u64, Win>,
) -> Row {
    let windows: Vec<&Window> = niri.windows.values().filter(|w| w.workspace_id == Some(ws.id)).collect();
    for w in &windows {
        let app_id = w.app_id.clone().unwrap_or_default();
        let app = app_name(&app_id).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| app_id.clone());
        let title = w.title.clone().unwrap_or_default();
        wins.insert(w.id, Win { title, app_id, app, ws: ws.id, focused: Some(w.id) == focus });
    }
    let fullscreen = ashd_niri::is_fullscreen_workspace(ws);
    let number = if fullscreen { niri.desk_number(ws.id) } else { niri.visible_number(ws.id) };
    // Two fullscreen windows from one desk share its number: name the row after its window.
    let fs_name = fullscreen
        .then(|| ws.fullscreen_window_id.or(ws.active_window_id).and_then(|id| wins.get(&id)))
        .flatten()
        .map(|w| w.app.clone());
    let (canvas, order) = if niri.is_canvas(ws.id) && !windows.is_empty() {
        let (canvas, order) = canvas_row(niri, views, ws.id, &windows, wins);
        (Some(canvas), order)
    } else {
        let strip = niri.strip(ws.id);
        (None, strip.columns.iter().flat_map(|c| c.windows.iter().copied()).chain(strip.floating.iter().copied()).collect())
    };
    Row {
        ws: ws.id,
        output: output.to_string(),
        number,
        name: ws.name.clone().or(fs_name),
        active: ws.is_active,
        focused: ws.is_focused,
        canvas,
        order,
    }
}

/// The plane of canvas `ws`, and the walk order of its windows.
fn canvas_row(niri: &NiriState, views: &LiveViews, ws: u64, all: &[&Window], wins: &HashMap<u64, Win>) -> (CanvasRow, Vec<u64>) {
    let view = views.canvas(ws).or_else(|| niri.canvas_view(ws)).cloned();
    let placed = niri.canvas_windows(ws);
    let pinned = placed.iter().filter(|w| w.pinned).map(|w| w.id).collect();
    let windows: Vec<(u64, PlaneRect)> = placed.iter().map(|w| (w.id, w.rect)).collect();
    let regions = view.as_ref().map(|v| v.regions.clone()).unwrap_or_default();
    let groups = groups(&windows, &regions, &|id| wins.get(&id).map(|w| w.app.clone()).unwrap_or_default());
    let mut placed = windows.clone();
    placed.sort_by(|a, b| a.1.x.total_cmp(&b.1.x).then(a.1.y.total_cmp(&b.1.y)).then(a.0.cmp(&b.0)));
    let mut order: Vec<u64> = placed.iter().map(|(id, _)| *id).collect();
    // windows that left the plane (fullscreen / maximized in a canvas) still belong here
    let mut rest: Vec<u64> = all.iter().map(|w| w.id).filter(|id| !order.contains(id)).collect();
    rest.sort_unstable();
    order.extend(rest);
    (CanvasRow { windows, pinned, view, groups }, order)
}

/// The fly targets of a canvas: every named region (with the windows whose centre lies in it),
/// then clusters of the windows in no region: two windows whose rects come within
/// [`CLUSTER_GAP`] of each other are in one cluster. A cluster is named after its most common app
/// (`kitty ×3`).
pub fn groups(windows: &[(u64, PlaneRect)], regions: &[CanvasRegion], app: &dyn Fn(u64) -> String) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    let mut taken: Vec<u64> = Vec::new();
    for r in regions {
        let rect = PlaneRect::new(r.x, r.y, r.w, r.h);
        let ids: Vec<u64> = windows
            .iter()
            .filter(|(id, w)| !taken.contains(id) && rect.contains(w.center()))
            .map(|(id, _)| *id)
            .collect();
        taken.extend(&ids);
        out.push(Group { name: r.name.clone(), rect, windows: ids, region: true });
    }
    let loose: Vec<(u64, PlaneRect)> = windows.iter().filter(|(id, _)| !taken.contains(id)).copied().collect();
    // union-find over "close enough"
    let mut parent: Vec<usize> = (0..loose.len()).collect();
    fn find(p: &mut [usize], i: usize) -> usize {
        let mut r = i;
        while p[r] != r {
            r = p[r];
        }
        let mut c = i;
        while p[c] != r {
            let n = p[c];
            p[c] = r;
            c = n;
        }
        r
    }
    for i in 0..loose.len() {
        for j in i + 1..loose.len() {
            if loose[i].1.padded(CLUSTER_GAP / 2.0).intersects(&loose[j].1.padded(CLUSTER_GAP / 2.0)) {
                let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                if a != b {
                    parent[b] = a;
                }
            }
        }
    }
    let mut clusters: Vec<(usize, Vec<usize>)> = Vec::new();
    for i in 0..loose.len() {
        let r = find(&mut parent, i);
        match clusters.iter_mut().find(|(root, _)| *root == r) {
            Some((_, v)) => v.push(i),
            None => clusters.push((r, vec![i])),
        }
    }
    let mut auto: Vec<Group> = clusters
        .into_iter()
        .map(|(_, members)| {
            let rect = members.iter().map(|&i| loose[i].1).reduce(|a, b| a.union(&b)).unwrap_or_default();
            let mut ids: Vec<u64> = members.iter().map(|&i| loose[i].0).collect();
            ids.sort_unstable();
            let mut counts: Vec<(String, usize)> = Vec::new();
            for id in &ids {
                let a = app(*id);
                match counts.iter_mut().find(|(n, _)| *n == a) {
                    Some((_, c)) => *c += 1,
                    None => counts.push((a, 1)),
                }
            }
            // most common app; ties: the first one met (lowest window id)
            let (top, n) = counts.iter().fold((String::new(), 0), |best, (a, c)| if *c > best.1 { (a.clone(), *c) } else { best });
            let top = if top.trim().is_empty() { "windows".to_string() } else { top };
            let name = if ids.len() > 1 && n == ids.len() { format!("{top} ×{n}") } else { top };
            Group { name, rect, windows: ids, region: false }
        })
        .collect();
    auto.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x).then(a.rect.y.total_cmp(&b.rect.y)));
    out.extend(auto);
    out
}

// ── directions and distances ─────────────────────────────────────────────────

/// Arrow from the view centre towards `(dx, dy)`; `None` when the point is in view (within half
/// the visible size on both axes).
pub fn direction(dx: f64, dy: f64, visible: &PlaneRect) -> Option<&'static str> {
    if dx.abs() < visible.w / 2.0 && dy.abs() < visible.h / 2.0 {
        return None;
    }
    const ARROWS: [&str; 8] = ["→", "↘", "↓", "↙", "←", "↖", "↑", "↗"];
    let a = dy.atan2(dx).to_degrees();
    let i = ((a / 45.0).round() as i64).rem_euclid(8) as usize;
    Some(ARROWS[i])
}

/// `840`, `5.1k`.
pub fn fmt_distance(d: f64) -> String {
    if d >= 1000.0 { format!("{:.1}k", d / 1000.0) } else { format!("{}", d.round() as i64) }
}

/// Arrow (`None`: in view) and distance from the centre of the visible rect to plane point `p`.
pub fn bearing(p: (f64, f64), visible: &PlaneRect) -> (Option<&'static str>, f64) {
    let c = visible.center();
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    (direction(dx, dy, visible), dx.hypot(dy))
}

// ── queries ───────────────────────────────────────────────────────────────────

impl Model {
    pub fn row(&self, ws: u64) -> Option<&Row> {
        self.rows.iter().find(|r| r.ws == ws)
    }

    pub fn row_of(&self, id: u64) -> Option<&Row> {
        self.row(self.wins.get(&id)?.ws)
    }

    /// The selection to start with: the focused window, else the first one.
    pub fn initial(&self) -> Option<u64> {
        self.focus.filter(|f| self.wins.contains_key(f)).or_else(|| self.rows.iter().find_map(|r| r.order.first().copied()))
    }

    /// The window the map starts on: `initial` when it is on the map's canvas, else the one
    /// nearest to what that canvas shows.
    pub fn initial_on_map(&self) -> Option<u64> {
        let first = self.initial();
        let canvas = self.map_canvas(first)?.canvas.as_ref()?;
        first.filter(|id| canvas.windows.iter().any(|w| w.0 == *id)).or_else(|| nearest(canvas).first().map(|n| n.0))
    }

    /// The canvas the map shows: the selection's when it is on a canvas, else the focused
    /// workspace's, else the first canvas.
    pub fn map_canvas(&self, sel: Option<u64>) -> Option<&Row> {
        let is_canvas = |r: &&Row| r.canvas.is_some();
        sel.and_then(|id| self.row_of(id))
            .filter(is_canvas)
            .or_else(|| self.rows.iter().filter(is_canvas).find(|r| r.focused))
            .or_else(|| self.rows.iter().filter(is_canvas).find(|r| r.active))
            .or_else(|| self.rows.iter().find(is_canvas))
    }
}

/// The canvas windows sorted by distance from the view centre: `(id, distance, arrow)`.
pub fn nearest(c: &CanvasRow) -> Vec<(u64, f64, Option<&'static str>)> {
    let Some(v) = c.visible() else {
        return c.windows.iter().map(|(id, _)| (*id, 0.0, None)).collect();
    };
    let mut out: Vec<(u64, f64, Option<&'static str>)> = c
        .windows
        .iter()
        .map(|(id, r)| {
            let (a, d) = bearing(r.center(), &v);
            (*id, d, a)
        })
        .collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use ashd_niri::niri_ipc::{Event, LogicalOutput, Output, Transform, WindowLayout, WorkspaceMode};
    use pretty_assertions::assert_eq;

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
            mode: Default::default(),
            is_hidden: false,
            fullscreen_window_id: None,
            fullscreen_origin_id: None,
        }
    }

    pub fn win(id: u64, ws: u64, app: &str, title: &str) -> Window {
        Window {
            id,
            title: Some(title.into()),
            app_id: Some(app.into()),
            pid: Some(1000 + id as i32),
            workspace_id: Some(ws),
            is_focused: false,
            is_floating: false,
            is_urgent: false,
            layout: WindowLayout {
                pos_in_scrolling_layout: None,
                tile_size: (1280.0, 1440.0),
                window_size: (1280, 1440),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0.0, 0.0),
                pos_in_canvas: None,
                is_pinned: false,
            },
            focus_timestamp: None,
            hidden_from_workspace_id: None,
        }
    }

    fn output(name: &str, x: i32, w: u32, h: u32) -> Output {
        Output {
            name: name.into(),
            make: String::new(),
            model: String::new(),
            serial: None,
            physical_size: None,
            modes: vec![],
            current_mode: None,
            is_custom_mode: false,
            vrr_supported: false,
            vrr_enabled: false,
            logical: Some(LogicalOutput { x, y: 0, width: w, height: h, scale: 1.0, transform: Transform::Normal }),
            max_bpc: None,
        }
    }

    /// Two outputs: DP-1 (2560) with a strip "code" (3 columns, the 2nd has 2 tiles), a canvas
    /// "board" and an empty tail; HDMI-A-1 (1920, left of DP-1) with one strip and its tail.
    pub fn state() -> NiriState {
        let mut s = NiriState::default();
        let mut w1 = ws(1, 1, "DP-1", true, true);
        w1.name = Some("code".into());
        w1.active_window_id = Some(12);
        let mut w2 = ws(2, 2, "DP-1", false, false);
        w2.name = Some("board".into());
        w2.mode = WorkspaceMode::Canvas;
        let w3 = ws(3, 3, "DP-1", false, false);
        let w4 = ws(4, 1, "HDMI-A-1", true, false);
        let w5 = ws(5, 2, "HDMI-A-1", false, false);
        s.apply(Event::WorkspacesChanged { workspaces: vec![w1, w2, w3, w4, w5] });
        let mut wins = Vec::new();
        for (id, col, tile, w) in [(10u64, 1usize, 1usize, 853.0), (11, 2, 1, 853.0), (12, 2, 2, 853.0), (13, 3, 1, 1690.0)] {
            let mut x = win(id, 1, if id == 13 { "kitty" } else { "zen" }, &format!("t{id}"));
            x.layout.pos_in_scrolling_layout = Some((col, tile));
            x.layout.tile_size = (w, 700.0);
            wins.push(x);
        }
        for (id, x, y) in [(20u64, 0.0, 0.0), (21, 1400.0, 100.0), (22, 9000.0, 0.0), (23, 600.0, 5000.0)] {
            let mut c = win(id, 2, if id == 22 { "kitty" } else { "imv" }, &format!("c{id}"));
            c.layout.pos_in_canvas = Some((x, y));
            c.layout.tile_size = (1200.0, 800.0);
            wins.push(c);
        }
        let mut h = win(30, 4, "vesktop", "voice · general");
        h.layout.pos_in_scrolling_layout = Some((1, 1));
        wins.push(h);
        s.apply(Event::WindowsChanged { windows: wins });
        s.outputs.insert("DP-1".into(), output("DP-1", 1920, 2560, 1440));
        s.outputs.insert("HDMI-A-1".into(), output("HDMI-A-1", 0, 1920, 1080));
        s
    }

    pub fn views() -> LiveViews {
        let mut v = LiveViews::default();
        v.canvas.insert(
            2,
            CanvasViewState {
                workspace_id: 2,
                offset: (0.0, 0.0),
                zoom: 0.5,
                target_offset: (0.0, 0.0),
                target_zoom: 0.5,
                view_size: (2560.0, 1440.0),
                animating: false,
                regions: vec![CanvasRegion { name: "refs".into(), x: -100.0, y: -100.0, w: 3000.0, h: 1200.0 }],
            },
        );
        v
    }

    pub fn model() -> Model {
        build(&state(), &views(), &|id| (id == "zen").then(|| "Zen".to_string()))
    }

    #[test]
    fn rows_are_by_output_left_to_right_in_screen_order() {
        let m = model();
        assert_eq!(m.rows.iter().map(|r| r.ws).collect::<Vec<_>>(), [4, 5, 1, 2, 3]);
        assert!(m.rows.iter().all(|r| r.canvas.is_some() == (r.ws == 2)));
        assert_eq!(m.rows[2].order, [10, 11, 12, 13], "column by column");
        assert_eq!(m.rows[2].label(), "1 code");
        assert_eq!(m.rows[4].label(), "3");
        assert_eq!(m.focus, Some(12), "the active window of the focused workspace stands in");
        assert_eq!(m.initial(), Some(12));
        assert_eq!(m.wins[&10].app, "Zen");
        assert_eq!(m.wins[&13].app, "kitty", "no desktop name: the app id");
    }

    #[test]
    fn canvas_groups_regions_then_clusters() {
        let m = model();
        let c = m.rows[3].canvas.as_ref().unwrap();
        let names: Vec<(&str, Vec<u64>, bool)> = c.groups.iter().map(|g| (g.name.as_str(), g.windows.clone(), g.region)).collect();
        assert_eq!(names, [("refs", vec![20, 21], true), ("imv", vec![23], false), ("kitty", vec![22], false)]);
        assert_eq!(m.rows[3].order, [20, 23, 21, 22], "by x, then y");
        assert_eq!(m.map_canvas(Some(10)).map(|r| r.ws), Some(2));
        assert_eq!(m.initial_on_map(), Some(21), "the focus is on a strip: the window nearest to the view");
    }

    #[test]
    fn clusters_join_close_windows_and_name_them() {
        let w = |id, x: f64| (id, PlaneRect::new(x, 0.0, 1000.0, 800.0));
        let g = groups(&[w(1, 0.0), w(2, 1300.0), w(3, 5000.0)], &[], &|id| if id == 3 { "mpv".into() } else { "kitty".into() });
        assert_eq!(g.iter().map(|g| (g.name.as_str(), g.windows.clone())).collect::<Vec<_>>(), [("kitty ×2", vec![1, 2]), ("mpv", vec![3])]);
        assert_eq!(g[0].rect, PlaneRect::new(0.0, 0.0, 2300.0, 800.0));
        assert!(groups(&[], &[], &|_| String::new()).is_empty());
    }

    #[test]
    fn directions() {
        let v = PlaneRect::new(0.0, 0.0, 1000.0, 1000.0);
        assert_eq!(bearing((600.0, 400.0), &v).0, None, "in view");
        assert_eq!(bearing((3000.0, 500.0), &v), (Some("→"), 2500.0));
        assert_eq!(bearing((500.0, -400.0), &v), (Some("↑"), 900.0));
        assert_eq!(bearing((-1500.0, 2500.0), &v).0, Some("↙"));
        assert_eq!(fmt_distance(999.4), "999");
        assert_eq!(fmt_distance(5149.0), "5.1k");
    }

    #[test]
    fn nearest_first() {
        let m = model();
        let c = m.rows[3].canvas.as_ref().unwrap();
        let n = nearest(c);
        assert_eq!(n.iter().map(|x| x.0).collect::<Vec<_>>(), [21, 20, 23, 22]);
        assert_eq!(n[0].2, None, "in view");
        assert_eq!(n[3].2, Some("→"));
    }
}
