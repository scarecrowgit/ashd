//! What the overview shows, as plain data (no GPUI): every output, its workspaces in on-screen
//! order and their windows, with the strip / canvas geometry, the canvas groups, search and the
//! texts of the detail panel. Built from a [`NiriState`] snapshot and the live views
//! ([`build`]); the panel rebuilds it when either changes and redraws only when it differs.
//!
//! Coordinates: strip columns are in niri's *strip coordinates* (x = 0 is the left edge of the
//! first column, gaps included, `StripViewState::column_xs`); canvas windows and groups are in
//! plane coordinates. Views are the *settled* ones (`target_*`), so a pan animating underneath
//! does not redraw the overview every frame.

use std::collections::HashMap;

use ashd_niri::{
    NiriState, PlaneRect,
    canvas::target_plane_rect,
    niri_ipc::{CanvasRegion, CanvasViewState, Window, Workspace},
    LiveViews,
};

use crate::thumb::Kind;

/// Margin (plane px) within which two loose canvas windows count as one group.
pub const CLUSTER_GAP: f64 = 600.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Scroll,
    Canvas,
    /// No windows (niri keeps one empty workspace at the end of every output).
    Empty,
}

impl Mode {
    pub fn word(self) -> &'static str {
        match self {
            Mode::Scroll => "scroll",
            Mode::Canvas => "canvas",
            Mode::Empty => "",
        }
    }
}

/// The "all / scroll / canvas" filter of the header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModeFilter {
    #[default]
    All,
    Scroll,
    Canvas,
}

impl ModeFilter {
    pub const ALL: [ModeFilter; 3] = [ModeFilter::All, ModeFilter::Scroll, ModeFilter::Canvas];

    pub fn label(self) -> &'static str {
        match self {
            ModeFilter::All => "all",
            ModeFilter::Scroll => "scroll",
            ModeFilter::Canvas => "canvas",
        }
    }

    /// Empty workspaces pass every filter (they are drop targets).
    pub fn passes(self, mode: Mode) -> bool {
        match self {
            ModeFilter::All => true,
            ModeFilter::Scroll => mode != Mode::Canvas,
            ModeFilter::Canvas => mode != Mode::Scroll,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OutputInfo {
    pub name: String,
    /// Logical size (`0×0` when niri did not report it).
    pub width: f64,
    pub height: f64,
    pub focused: bool,
}

impl OutputInfo {
    /// `DP-1 · 2560×1440`.
    pub fn title(&self) -> String {
        if self.width > 0.0 {
            format!("{} · {}×{}", self.name, self.width.round(), self.height.round())
        } else {
            self.name.clone()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub id: u64,
    pub title: String,
    pub app_id: String,
    /// The app's display name (desktop entry), else the app id.
    pub app: String,
    pub pid: Option<i32>,
    pub ws: u64,
    /// Tile size (logical px).
    pub size: (f64, f64),
    pub floating: bool,
    pub focused: bool,
    pub urgent: bool,
    pub pinned: bool,
    pub kind: Kind,
}

impl Win {
    pub fn label(&self) -> &str {
        if self.title.trim().is_empty() { &self.app } else { &self.title }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Column {
    /// 1-based, as niri numbers columns.
    pub index: usize,
    /// Left edge in strip coordinates.
    pub x: f64,
    pub width: f64,
    /// Top to bottom.
    pub windows: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct StripRow {
    pub columns: Vec<Column>,
    pub floating: Vec<u64>,
    /// Right edge of the last column.
    pub total: f64,
    /// What the output shows: strip x of the left edge and the working area width.
    pub view: Option<(f64, f64)>,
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
    pub view: Option<CanvasViewState>,
    pub groups: Vec<Group>,
}

impl CanvasRow {
    /// The plane rect the output shows once the view settles.
    pub fn visible(&self) -> Option<PlaneRect> {
        self.view.as_ref().map(target_plane_rect)
    }

    pub fn rect_of(&self, id: u64) -> Option<PlaneRect> {
        self.windows.iter().find(|(w, _)| *w == id).map(|(_, r)| *r)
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

    /// Group whose rect holds window `id`'s centre.
    pub fn group_of(&self, id: u64) -> Option<&Group> {
        self.groups.iter().find(|g| g.windows.contains(&id))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub ws: u64,
    pub output: String,
    /// What the user sees (`visible_number`, a fullscreen workspace: its desk's).
    pub number: Option<usize>,
    pub name: Option<String>,
    pub mode: Mode,
    /// Shown on its output now.
    pub active: bool,
    /// The focused workspace.
    pub focused: bool,
    pub fullscreen: bool,
    /// The last workspace of its output.
    pub last: bool,
    pub strip: Option<StripRow>,
    pub canvas: Option<CanvasRow>,
    /// Windows in keyboard-walk order (strip: column by column; canvas: by x, then y).
    pub order: Vec<u64>,
}

impl Row {
    /// `02`.
    pub fn num(&self) -> String {
        self.number.map(|n| format!("{n:02}")).unwrap_or_else(|| "··".into())
    }

    /// `02 code`, `05` (no name), `07 new` for an empty workspace.
    pub fn label(&self) -> String {
        match self.name.as_deref().filter(|n| !n.is_empty()) {
            Some(n) => format!("{} {n}", self.num()),
            None if self.mode == Mode::Empty => format!("{} new", self.num()),
            None => self.num(),
        }
    }

    pub fn display_name(&self) -> String {
        match self.name.as_deref().filter(|n| !n.is_empty()) {
            Some(n) => n.to_string(),
            None if self.fullscreen => "fullscreen".into(),
            None if self.mode == Mode::Empty => "empty".into(),
            None => String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    /// Left to right (by logical x).
    pub outputs: Vec<OutputInfo>,
    /// Grouped by output in [`Self::outputs`] order, on-screen order within one.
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
pub fn build(niri: &NiriState, views: &LiveViews, app_name: &dyn Fn(&str) -> Option<String>, kind_of: &dyn Fn(&Window) -> Kind) -> Model {
    let focus = current_window(niri);
    let focused_output = niri.focused_output().map(str::to_string);
    let mut outputs: Vec<(i32, i32, OutputInfo)> = Vec::new();
    let mut names: Vec<String> = niri.workspaces.values().filter_map(|w| w.output.clone()).collect();
    names.extend(niri.outputs.keys().cloned());
    names.sort();
    names.dedup();
    for name in names {
        let logical = niri.outputs.get(&name).and_then(|o| o.logical.as_ref());
        let (x, y, w, h) = logical.map_or((i32::MAX, 0, 0.0, 0.0), |l| (l.x, l.y, l.width as f64, l.height as f64));
        let focused = focused_output.as_deref() == Some(name.as_str());
        outputs.push((x, y, OutputInfo { name, width: w, height: h, focused }));
    }
    outputs.sort_by(|a, b| (a.0, a.1, &a.2.name).cmp(&(b.0, b.1, &b.2.name)));
    let outputs: Vec<OutputInfo> = outputs.into_iter().map(|(_, _, o)| o).collect();

    let mut wins = HashMap::new();
    let mut rows = Vec::new();
    for out in &outputs {
        let list = niri.workspaces_on(&out.name);
        let n = list.len();
        for (i, ws) in list.into_iter().enumerate() {
            let row = build_row(niri, views, ws, &out.name, i + 1 == n, focus, app_name, kind_of, &mut wins);
            rows.push(row);
        }
    }
    Model { outputs, rows, wins, focus }
}

fn build_row(
    niri: &NiriState,
    views: &LiveViews,
    ws: &Workspace,
    output: &str,
    last: bool,
    focus: Option<u64>,
    app_name: &dyn Fn(&str) -> Option<String>,
    kind_of: &dyn Fn(&Window) -> Kind,
    wins: &mut HashMap<u64, Win>,
) -> Row {
    let windows: Vec<&Window> = niri.windows.values().filter(|w| w.workspace_id == Some(ws.id)).collect();
    for w in &windows {
        let app_id = w.app_id.clone().unwrap_or_default();
        let app = app_name(&app_id).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| app_id.clone());
        wins.insert(
            w.id,
            Win {
                id: w.id,
                title: w.title.clone().unwrap_or_default(),
                app_id,
                app,
                pid: w.pid,
                ws: ws.id,
                size: w.layout.tile_size,
                floating: w.is_floating,
                focused: Some(w.id) == focus,
                urgent: w.is_urgent,
                pinned: w.layout.is_pinned,
                kind: kind_of(w),
            },
        );
    }
    let fullscreen = ashd_niri::is_fullscreen_workspace(ws);
    let number = if fullscreen { niri.desk_number(ws.id) } else { niri.visible_number(ws.id) };
    // Two fullscreen windows from one desk share its number: name the row after its window.
    let fs_name = fullscreen
        .then(|| ws.fullscreen_window_id.or(ws.active_window_id).and_then(|id| wins.get(&id)))
        .flatten()
        .map(|w| w.app.clone());
    let canvas_mode = niri.is_canvas(ws.id);
    let mode = if windows.is_empty() {
        Mode::Empty
    } else if canvas_mode {
        Mode::Canvas
    } else {
        Mode::Scroll
    };
    let mut row = Row {
        ws: ws.id,
        output: output.to_string(),
        number,
        name: ws.name.clone().or(fs_name),
        mode,
        active: ws.is_active,
        focused: ws.is_focused,
        fullscreen,
        last,
        strip: None,
        canvas: None,
        order: Vec::new(),
    };
    match mode {
        Mode::Empty => {}
        Mode::Scroll => {
            let s = niri.strip(ws.id);
            let sv = views.strip(ws.id).or_else(|| niri.strip_view(ws.id));
            let mut columns = Vec::new();
            let mut fallback_x = 0.0;
            let mut fallback_view = None;
            for c in &s.columns {
                let x = sv.and_then(|v| v.column_xs.get(c.index.saturating_sub(1)).copied()).unwrap_or(fallback_x);
                if fallback_view.is_none()
                    && let Some(vx) = c.view_x
                {
                    fallback_view = Some(x - vx);
                }
                columns.push(Column { index: c.index, x, width: c.width, windows: c.windows.clone() });
                fallback_x = x + c.width;
            }
            let total = columns.last().map_or(0.0, |c| c.x + c.width);
            let out_w = niri.outputs.get(output).and_then(|o| o.logical.as_ref()).map(|l| l.width as f64);
            let view = match sv {
                Some(v) => Some((v.target_view_offset, v.working_area_width)),
                None => out_w.map(|w| (fallback_view.unwrap_or(0.0), w)),
            };
            // A fullscreen workspace covers the whole output: niri's working area leaves out the
            // rail / bar struts, which would put the window past the bracket.
            let (columns, total, view) = match (fullscreen, out_w) {
                (true, Some(w)) => {
                    let columns: Vec<Column> = columns.into_iter().map(|c| Column { x: 0.0, width: w, ..c }).collect();
                    (columns, w, Some((0.0, w)))
                }
                _ => (columns, total, view),
            };
            row.order = columns.iter().flat_map(|c| c.windows.iter().copied()).chain(s.floating.iter().copied()).collect();
            row.strip = Some(StripRow { columns, floating: s.floating.clone(), total, view });
        }
        Mode::Canvas => {
            let view = views.canvas(ws.id).or_else(|| niri.canvas_view(ws.id)).cloned();
            let cw = niri.canvas_windows(ws.id);
            let windows: Vec<(u64, PlaneRect)> = cw.iter().map(|w| (w.id, w.rect)).collect();
            let regions = view.as_ref().map(|v| v.regions.clone()).unwrap_or_default();
            let names: HashMap<u64, String> = windows
                .iter()
                .map(|(id, _)| (*id, wins.get(id).map(|w| w.app.clone()).unwrap_or_default()))
                .collect();
            let groups = groups(&windows, &regions, &|id| names.get(&id).cloned().unwrap_or_default());
            let mut order: Vec<(u64, PlaneRect)> = windows.clone();
            order.sort_by(|a, b| a.1.x.total_cmp(&b.1.x).then(a.1.y.total_cmp(&b.1.y)).then(a.0.cmp(&b.0)));
            row.order = order.iter().map(|(id, _)| *id).collect();
            // windows that left the plane (fullscreen / maximized in a canvas) still belong here
            let mut rest: Vec<u64> =
                windows_ids(niri, ws.id).into_iter().filter(|id| !row.order.contains(id)).collect();
            rest.sort_unstable();
            row.order.extend(rest);
            row.canvas = Some(CanvasRow { windows, view, groups });
        }
    }
    row
}

fn windows_ids(niri: &NiriState, ws: u64) -> Vec<u64> {
    niri.windows.values().filter(|w| w.workspace_id == Some(ws)).map(|w| w.id).collect()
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

/// `in view` or `↗ 5.1k` for plane point `p` against the visible rect.
pub fn bearing(p: (f64, f64), visible: &PlaneRect) -> (Option<&'static str>, f64) {
    let c = visible.center();
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    (direction(dx, dy, visible), dx.hypot(dy))
}

pub fn bearing_text(p: (f64, f64), visible: &PlaneRect) -> String {
    match bearing(p, visible) {
        (None, _) => "in view".into(),
        (Some(a), d) => format!("{a} {}", fmt_distance(d)),
    }
}

// ── queries ───────────────────────────────────────────────────────────────────

impl Model {
    pub fn row(&self, ws: u64) -> Option<&Row> {
        self.rows.iter().find(|r| r.ws == ws)
    }

    pub fn row_index(&self, ws: u64) -> Option<usize> {
        self.rows.iter().position(|r| r.ws == ws)
    }

    pub fn row_of(&self, id: u64) -> Option<&Row> {
        self.row(self.wins.get(&id)?.ws)
    }

    pub fn output(&self, name: &str) -> Option<&OutputInfo> {
        self.outputs.iter().find(|o| o.name == name)
    }

    /// Every window in walk order.
    pub fn order(&self) -> Vec<u64> {
        self.rows.iter().flat_map(|r| r.order.iter().copied()).collect()
    }

    /// The selection to start with: the focused window, else the first one.
    pub fn initial(&self) -> Option<u64> {
        self.focus.filter(|f| self.wins.contains_key(f)).or_else(|| self.order().first().copied())
    }

    /// `w` matches the (lower-case, trimmed) query `q`: title, app name, app id, or its
    /// workspace's number / name.
    pub fn hit(&self, id: u64, q: &str) -> bool {
        if q.is_empty() {
            return true;
        }
        let Some(w) = self.wins.get(&id) else { return false };
        let hay = format!("{} {} {}", w.title, w.app, w.app_id).to_lowercase();
        if hay.contains(q) {
            return true;
        }
        self.row(w.ws).is_some_and(|r| r.label().to_lowercase().contains(q))
    }

    /// Matches of `q` in walk order.
    pub fn results(&self, q: &str) -> Vec<u64> {
        if q.is_empty() {
            return Vec::new();
        }
        self.order().into_iter().filter(|id| self.hit(*id, q)).collect()
    }

    /// The row has a match for `q` (an empty query matches everything).
    pub fn row_hit(&self, row: &Row, q: &str) -> bool {
        q.is_empty() || row.order.iter().any(|id| self.hit(*id, q))
    }

    /// `N matches on M workspaces`.
    pub fn results_info(&self, q: &str) -> String {
        let r = self.results(q);
        let mut ws: Vec<u64> = r.iter().filter_map(|id| self.wins.get(id).map(|w| w.ws)).collect();
        ws.sort_unstable();
        ws.dedup();
        format!(
            "{} match{} on {} workspace{}",
            r.len(),
            if r.len() == 1 { "" } else { "es" },
            ws.len(),
            if ws.len() == 1 { "" } else { "s" }
        )
    }

    /// Left / right within the workspace (`None` at the ends).
    pub fn step(&self, id: u64, d: i32) -> Option<u64> {
        let row = self.row_of(id)?;
        let i = row.order.iter().position(|x| *x == id)? as i32 + d;
        (i >= 0).then(|| row.order.get(i as usize).copied()).flatten()
    }

    /// Up / down: the window at the same position in the next workspace with windows (the last
    /// one when that workspace has fewer).
    pub fn vertical(&self, id: u64, d: i32) -> Option<u64> {
        let row = self.row_of(id)?;
        let i = row.order.iter().position(|x| *x == id).unwrap_or(0);
        let mut j = self.row_index(row.ws)? as i32 + d;
        while j >= 0 && (j as usize) < self.rows.len() {
            let r = &self.rows[j as usize];
            if !r.order.is_empty() {
                return r.order.get(i.min(r.order.len() - 1)).copied();
            }
            j += d;
        }
        None
    }

    /// The workspace above / below `id`'s in the list (empty ones included: they are where a new
    /// workspace is made). Fullscreen workspaces are skipped: nothing can be moved onto them.
    pub fn neighbour_ws(&self, id: u64, d: i32) -> Option<u64> {
        let row = self.row_of(id)?;
        let mut j = self.row_index(row.ws)? as i32 + d;
        while j >= 0 {
            let r = self.rows.get(j as usize)?;
            if !r.fullscreen {
                return Some(r.ws);
            }
            j += d;
        }
        None
    }

    /// Workspace number `n` on `output` (what Super+n would focus there).
    pub fn numbered(&self, output: &str, n: usize) -> Option<&Row> {
        self.rows.iter().find(|r| r.output == output && r.number == Some(n) && !r.fullscreen)
    }

    /// The output after `output` (wrapping); `None` with a single output.
    pub fn other_output(&self, output: &str) -> Option<&OutputInfo> {
        if self.outputs.len() < 2 {
            return None;
        }
        let i = self.outputs.iter().position(|o| o.name == output).unwrap_or(0);
        self.outputs.get((i + 1) % self.outputs.len())
    }

    /// Detail panel: "where".
    pub fn where_text(&self, id: u64) -> String {
        let Some(row) = self.row_of(id) else { return String::new() };
        if let Some(s) = &row.strip {
            if let Some(c) = s.columns.iter().find(|c| c.windows.contains(&id)) {
                let mut t = format!("column {} of {}", c.index, s.columns.len());
                if c.windows.len() > 1 {
                    let r = c.windows.iter().position(|w| *w == id).unwrap_or(0) + 1;
                    t.push_str(&format!(" · row {r} of {}", c.windows.len()));
                }
                return t;
            }
            return "floating".into();
        }
        if let Some(c) = &row.canvas {
            let Some(r) = c.rect_of(id) else { return "off the plane (fullscreen)".into() };
            let g = c.group_of(id).map(|g| format!("group {} · ", g.name)).unwrap_or_default();
            return format!("{g}x {}, y {}", r.x.round() as i64, r.y.round() as i64);
        }
        String::new()
    }

    /// Search result line: `column 2 of 5 · DP-1` / `group build · ↗ 5.1k · DP-1`.
    pub fn result_where(&self, id: u64) -> String {
        let Some(row) = self.row_of(id) else { return String::new() };
        let place = match &row.canvas {
            Some(c) => {
                let g = c.group_of(id).map(|g| format!("group {}", g.name)).unwrap_or_else(|| "canvas".into());
                match (c.rect_of(id), c.visible()) {
                    (Some(r), Some(v)) => format!("{g} · {}", bearing_text(r.center(), &v)),
                    _ => g,
                }
            }
            None => self.where_text(id).split(" · row").next().unwrap_or_default().to_string(),
        };
        format!("{place} · {}", row.output)
    }

    /// Detail panel: "size". `gap` is niri's layout gap (the width share is in niri's terms,
    /// see [`ashd_niri::strip::width_percent`]).
    pub fn size_text(&self, id: u64, gap: f64) -> String {
        let Some(w) = self.wins.get(&id) else { return String::new() };
        let mut t = format!("{} × {}", w.size.0.round() as i64, w.size.1.round() as i64);
        if let Some(row) = self.row_of(id)
            && let Some(s) = &row.strip
            && let Some((_, wa)) = s.view
            && wa > 0.0
            && !w.floating
        {
            t.push_str(&format!(" · {}% width", ashd_niri::strip::width_percent(w.size.0, wa, gap)));
        }
        t
    }

    /// Detail panel: "visible" and whether it is on screen.
    pub fn visible_text(&self, id: u64) -> (String, bool) {
        let Some(row) = self.row_of(id) else { return (String::new(), false) };
        if !row.active {
            return (format!("workspace {} is not shown", row.num()), false);
        }
        if let Some(s) = &row.strip {
            let (Some(c), Some((off, wa))) = (s.columns.iter().find(|c| c.windows.contains(&id)), s.view) else {
                return ("on screen".into(), true);
            };
            if c.x + c.width > off + 1.0 && c.x < off + wa - 1.0 {
                return ("on screen".into(), true);
            }
            let side = if c.x < off { "left" } else { "right" };
            return (format!("off screen, {side}"), false);
        }
        if let Some(c) = &row.canvas {
            let (Some(r), Some(v)) = (c.rect_of(id), c.visible()) else { return ("on screen".into(), true) };
            return match bearing(r.center(), &v) {
                (None, _) => ("on screen".into(), true),
                (Some(a), d) => (format!("{a} {} px from view", fmt_distance(d)), false),
            };
        }
        (String::new(), false)
    }

    /// Detail panel: "state".
    pub fn state_text(&self, id: u64) -> String {
        let Some(w) = self.wins.get(&id) else { return String::new() };
        let mut v = Vec::new();
        if w.focused {
            v.push("focused");
        }
        if w.urgent {
            v.push("urgent");
        }
        if w.floating && self.row_of(id).is_some_and(|r| r.mode == Mode::Scroll) {
            v.push("floating");
        }
        if w.pinned {
            v.push("pinned");
        }
        v.join(" · ")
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
    use ashd_niri::niri_ipc::{Event, LogicalOutput, Output, StripViewState, Transform, WindowLayout, WorkspaceMode};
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
        v.strip.insert(
            1,
            StripViewState {
                workspace_id: 1,
                view_offset: 1700.0,
                target_view_offset: 853.0,
                working_area_width: 2560.0,
                column_xs: vec![0.0, 853.0, 1706.0],
            },
        );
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
        build(&state(), &views(), &|id| (id == "zen").then(|| "Zen".to_string()), &|w| crate::thumb::kind_for(w.app_id.as_deref().unwrap_or(""), w.title.as_deref().unwrap_or("")))
    }

    #[test]
    fn rows_are_by_output_left_to_right_in_screen_order() {
        let m = model();
        assert_eq!(m.outputs.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["HDMI-A-1", "DP-1"]);
        assert_eq!(m.rows.iter().map(|r| r.ws).collect::<Vec<_>>(), [4, 5, 1, 2, 3]);
        assert_eq!(m.rows.iter().map(|r| r.mode).collect::<Vec<_>>(), [Mode::Scroll, Mode::Empty, Mode::Scroll, Mode::Canvas, Mode::Empty]);
        assert!(m.rows[1].last && m.rows[4].last && !m.rows[2].last);
        assert_eq!(m.rows[2].label(), "01 code");
        assert_eq!(m.rows[4].label(), "03 new");
        assert_eq!(m.focus, Some(12), "the active window of the focused workspace stands in");
        assert_eq!(m.initial(), Some(12));
        assert_eq!(m.wins[&10].app, "Zen");
        assert_eq!(m.wins[&13].app, "kitty", "no desktop name: the app id");
    }

    #[test]
    fn strip_geometry_uses_the_settled_view() {
        let m = model();
        let s = m.rows[2].strip.as_ref().unwrap();
        assert_eq!(s.columns.iter().map(|c| (c.index, c.x, c.width)).collect::<Vec<_>>(), [(1, 0.0, 853.0), (2, 853.0, 853.0), (3, 1706.0, 1690.0)]);
        assert_eq!(s.columns[1].windows, [11, 12]);
        assert_eq!(s.view, Some((853.0, 2560.0)), "target offset, not the animating one");
        assert_eq!(s.total, 3396.0);
        assert_eq!(m.rows[2].order, [10, 11, 12, 13]);
        assert_eq!(m.where_text(12), "column 2 of 3 · row 2 of 2");
        assert_eq!(m.size_text(13, 0.0), "1690 × 700 · 66% width");
        assert_eq!(m.visible_text(10), ("off screen, left".into(), false));
        assert_eq!(m.visible_text(13), ("on screen".into(), true));
        assert_eq!(m.visible_text(30).1, true);
        assert_eq!(m.visible_text(20), ("workspace 02 is not shown".into(), false));
        assert_eq!(m.state_text(12), "focused");
    }

    #[test]
    fn canvas_groups_regions_then_clusters() {
        let m = model();
        let c = m.rows[3].canvas.as_ref().unwrap();
        let names: Vec<(&str, Vec<u64>, bool)> = c.groups.iter().map(|g| (g.name.as_str(), g.windows.clone(), g.region)).collect();
        assert_eq!(names, [("refs", vec![20, 21], true), ("imv", vec![23], false), ("kitty", vec![22], false)]);
        assert_eq!(m.rows[3].order, [20, 23, 21, 22], "by x, then y");
        assert_eq!(m.where_text(21), "group refs · x 1400, y 100");
        assert_eq!(m.result_where(22), "group kitty · → 7.1k · DP-1");
        assert_eq!(m.result_where(12), "column 2 of 3 · DP-1");
        assert_eq!(m.map_canvas(Some(10)).map(|r| r.ws), Some(2));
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
    fn walking() {
        let m = model();
        assert_eq!(m.step(10, 1), Some(11));
        assert_eq!(m.step(10, -1), None);
        assert_eq!(m.step(13, 1), None);
        assert_eq!(m.vertical(12, 1), Some(21), "same position (3rd) in the canvas below");
        assert_eq!(m.vertical(12, -1), Some(30), "skips the empty workspace, clamps to the last");
        assert_eq!(m.vertical(30, -1), None);
        assert_eq!(m.neighbour_ws(30, 1), Some(5), "the empty tail is a move target");
        assert_eq!(m.numbered("DP-1", 2).map(|r| r.ws), Some(2));
        assert_eq!(m.other_output("DP-1").map(|o| o.name.as_str()), Some("HDMI-A-1"));
    }

    #[test]
    fn search() {
        let m = model();
        assert_eq!(m.results("zen"), [10, 11, 12]);
        assert_eq!(m.results("board"), [20, 23, 21, 22], "workspace name matches its windows");
        assert_eq!(m.results(""), Vec::<u64>::new());
        assert_eq!(m.results_info("voice"), "1 match on 1 workspace");
        assert_eq!(m.results_info("t1"), "4 matches on 1 workspace");
        assert!(m.row_hit(&m.rows[2], "kitty") && !m.row_hit(&m.rows[0], "kitty"));
    }

    #[test]
    fn directions() {
        let v = PlaneRect::new(0.0, 0.0, 1000.0, 1000.0);
        assert_eq!(bearing_text((600.0, 400.0), &v), "in view");
        assert_eq!(bearing_text((3000.0, 500.0), &v), "→ 2.5k");
        assert_eq!(bearing_text((500.0, -400.0), &v), "↑ 900");
        assert_eq!(bearing_text((-1500.0, 2500.0), &v), "↙ 2.8k");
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

    #[test]
    fn filters() {
        assert!(ModeFilter::Scroll.passes(Mode::Empty) && !ModeFilter::Scroll.passes(Mode::Canvas));
        assert!(ModeFilter::Canvas.passes(Mode::Canvas) && !ModeFilter::Canvas.passes(Mode::Scroll));
        assert!(ModeFilter::ALL.iter().all(|f| f.passes(Mode::Empty)));
    }
}
