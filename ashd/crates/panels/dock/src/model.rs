//! What the dock shows about an app's windows, as plain data (no GPUI): the indicator under
//! the button and the rows of the window preview ("Dock — several windows of one app",
//! "Dock — 40+ windows or tabs").
//!
//! "Here" is the desk the dock's output shows (a fullscreen workspace counts as the desk it
//! came from, like every other label of the shell). Windows on a hidden (scratchpad)
//! workspace are not the app's windows here: the scratchpad lists them.

use std::ops::Range;

use ashd_niri::{NiriState, niri_ipc::Window};

use crate::geom;

/// The desk the dock of `output` shows now (the focused one when the output is unknown).
pub fn here_desk(niri: &NiriState, output: Option<&str>) -> Option<u64> {
    let ws = match output {
        Some(o) => niri.active_workspace(o),
        None => niri.focused_workspace(),
    }?;
    Some(niri.desk(ws.id).map_or(ws.id, |d| d.id))
}

/// The window that has (or gets back) the focus: niri's focused window, else the active window
/// of the focused workspace. While a layer surface holds the keyboard (the preview, any popup)
/// niri reports no focused window, but focus changes still land on the layout and come back
/// when the popup closes.
pub fn current_window(niri: &NiriState) -> Option<u64> {
    niri.focused_window().map(|w| w.id).or_else(|| niri.focused_workspace().and_then(|ws| ws.active_window_id))
}

/// The desk of window `w` (its workspace, or the origin of its fullscreen workspace).
pub fn window_desk(niri: &NiriState, w: &Window) -> Option<u64> {
    let ws = w.workspace_id?;
    Some(niri.desk(ws).map_or(ws, |d| d.id))
}

/// `w` sits on a hidden (scratchpad) workspace.
pub fn is_hidden(niri: &NiriState, w: &Window) -> bool {
    w.workspace_id.and_then(|id| niri.workspaces.get(&id)).is_some_and(|ws| ws.is_hidden)
}

// ── indicator ─────────────────────────────────────────────────────────────────

/// How one indicator segment is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seg {
    /// The focused window: wide, accent.
    Focused,
    /// A window on this desk: fg.
    Here,
    /// A window on another desk: dimmed.
    Elsewhere,
}

/// The indicator of one button: segments (window id, look) and the `+N` of the rest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Indicator {
    pub segments: Vec<(u64, Seg)>,
    pub extra: usize,
}

/// "One 4 × 2 segment per window, at most four; past that, a mono +N." The segments keep
/// the windows' opening order (a focus change recolours a segment instead of moving it);
/// the focused window is always among them.
pub fn indicator(windows: &[(u64, bool, bool)]) -> Indicator {
    let mut v: Vec<(u64, bool, bool)> = windows.to_vec();
    v.sort_unstable_by_key(|w| w.0);
    let mut shown: Vec<(u64, bool, bool)> = v.iter().copied().take(geom::MAX_SEGMENTS).collect();
    if let Some(f) = v.iter().skip(geom::MAX_SEGMENTS).find(|w| w.2)
        && let Some(last) = shown.last_mut()
    {
        *last = *f;
    }
    let segments = shown
        .into_iter()
        .map(|(id, here, focused)| {
            let seg = if focused {
                Seg::Focused
            } else if here {
                Seg::Here
            } else {
                Seg::Elsewhere
            };
            (id, seg)
        })
        .collect();
    Indicator { segments, extra: v.len().saturating_sub(geom::MAX_SEGMENTS) }
}

/// Width of a segment: 4, the focused one 10 (14 when it is the app's only window).
pub fn segment_width(seg: Seg, windows: usize) -> f32 {
    match seg {
        Seg::Focused if windows == 1 => geom::SEG_ONLY,
        Seg::Focused => geom::SEG_FOCUSED,
        _ => geom::SEG_W,
    }
}

// ── preview rows ──────────────────────────────────────────────────────────────

/// One window of the app as the preview shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: u64,
    /// The window title (the app id when it has none).
    pub title: String,
    pub desk: Option<u64>,
    /// The number of its desk (`02`), as the rail and the bar show it.
    pub number: Option<usize>,
    pub here: bool,
    pub focused: bool,
}

/// The app's windows (not the hidden ones) in preview order: this desk first, then the other
/// desks in on-screen order; inside a desk in `order` (the MRU order when the preview
/// opened, so rows do not jump while it is open), windows opened since at the end.
pub fn entries(niri: &NiriState, app_id: &str, here: Option<u64>, order: &[u64]) -> Vec<Entry> {
    let desks: Vec<u64> = niri.workspaces_sorted().iter().map(|w| w.id).collect();
    let mru = crate::windows_mru(niri, app_id);
    let current = current_window(niri);
    let rank = |id: u64| {
        order.iter().position(|o| *o == id).unwrap_or_else(|| order.len() + mru.iter().position(|m| *m == id).unwrap_or(0))
    };
    let mut v: Vec<Entry> = niri
        .windows
        .values()
        .filter(|w| w.app_id.as_deref() == Some(app_id) && !is_hidden(niri, w))
        .map(|w| {
            let desk = window_desk(niri, w);
            Entry {
                id: w.id,
                title: w.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| app_id.to_string()),
                desk,
                number: desk.and_then(|d| niri.visible_number(d)),
                here: desk.is_some() && desk == here,
                focused: current == Some(w.id),
            }
        })
        .collect();
    let desk_pos = |d: Option<u64>| d.and_then(|d| desks.iter().position(|x| *x == d)).unwrap_or(usize::MAX);
    v.sort_by_key(|e| (!e.here, desk_pos(e.desk), e.desk, rank(e.id), e.id));
    v
}

/// `4 windows · 2 here` (the preview header; the theme decides the case).
pub fn count_label(entries: &[Entry]) -> String {
    let here = entries.iter().filter(|e| e.here).count();
    let n = entries.len();
    format!("{n} window{} · {here} here", if n == 1 { "" } else { "s" })
}

/// The workspace chip: `02`.
pub fn chip(number: Option<usize>) -> String {
    number.map_or_else(|| "--".into(), |n| format!("{n:02}"))
}

/// A run of rows on one desk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub desk: Option<u64>,
    pub number: Option<usize>,
    pub here: bool,
    /// Indices into the list's rows.
    pub rows: Range<usize>,
}

impl Group {
    /// `here · 14` / `workspace 04 · 5`.
    pub fn label(&self) -> String {
        let n = self.rows.len();
        if self.here { format!("here · {n}") } else { format!("workspace {} · {n}", chip(self.number)) }
    }
}

/// The groups of `rows` (entries in preview order, so each desk is one run).
pub fn groups(rows: &[&Entry]) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for (i, e) in rows.iter().enumerate() {
        match out.last_mut() {
            Some(g) if g.desk == e.desk => g.rows.end = i + 1,
            _ => out.push(Group { desk: e.desk, number: e.number, here: e.here, rows: i..i + 1 }),
        }
    }
    out
}

/// The entries that match `query` (case-insensitive, in the title or the app id; all of them
/// for an empty query), in order.
pub fn filter<'a>(entries: &'a [Entry], query: &str, app_id: &str) -> Vec<&'a Entry> {
    let q = query.trim();
    if q.is_empty() || find_ci(app_id, q).is_some() {
        return entries.iter().collect();
    }
    entries.iter().filter(|e| find_ci(&e.title, q).is_some()).collect()
}

/// Byte range of the first case-insensitive occurrence of `needle` in `hay`.
pub fn find_ci(hay: &str, needle: &str) -> Option<Range<usize>> {
    let want: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    if want.is_empty() {
        return None;
    }
    for (start, _) in hay.char_indices() {
        let mut got = hay[start..].char_indices().flat_map(|(i, c)| c.to_lowercase().map(move |l| (i, c, l)));
        let mut end = start;
        let mut ok = true;
        for w in &want {
            match got.next() {
                Some((i, c, l)) if l == *w => end = start + i + c.len_utf8(),
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            return Some(start..end);
        }
    }
    None
}

/// The text right of the search field: `38 windows`, or `5 of 38` while filtering.
pub fn shown_label(matched: usize, total: usize, query: &str) -> String {
    if query.trim().is_empty() { format!("{total} windows") } else { format!("{matched} of {total}") }
}

/// Top of every group header and the total height of the list (fixed row heights).
pub fn layout(groups: &[Group]) -> (Vec<f32>, f32) {
    let mut y = 0.0;
    let mut tops = Vec::with_capacity(groups.len());
    for g in groups {
        tops.push(y);
        y += geom::GROUP_H + g.rows.len() as f32 * geom::ROW_H;
    }
    (tops, y)
}

/// Top of row `row` in the list.
pub fn row_top(groups: &[Group], tops: &[f32], row: usize) -> Option<f32> {
    let g = groups.iter().position(|g| g.rows.contains(&row))?;
    Some(tops[g] + geom::GROUP_H + (row - groups[g].rows.start) as f32 * geom::ROW_H)
}

/// The scroll offset (≥ 0, px from the top) that shows row `row` below the sticky header,
/// moving `offset` as little as possible.
pub fn scroll_to_row(groups: &[Group], tops: &[f32], total: f32, row: usize, offset: f32, view_h: f32) -> f32 {
    let Some(top) = row_top(groups, tops, row) else { return offset };
    let max = (total - view_h).max(0.0);
    let mut o = offset;
    if top - geom::GROUP_H < o {
        // below the sticky header (the first row of a group: right under its own header)
        o = top - geom::GROUP_H;
    }
    if top + geom::ROW_H > o + view_h {
        o = top + geom::ROW_H - view_h;
    }
    o.clamp(0.0, max)
}

/// The sticky header at scroll offset `offset`: the group whose rows are at the top, and
/// how far up the next header pushes it (≤ 0). `None` while the list is at its top.
pub fn sticky(tops: &[f32], offset: f32) -> Option<(usize, f32)> {
    if offset <= 0.5 {
        return None;
    }
    let g = tops.iter().rposition(|t| *t <= offset)?;
    let push = tops.get(g + 1).map_or(0.0, |next| (next - offset - geom::GROUP_H).min(0.0));
    Some((g, push))
}

#[cfg(test)]
mod tests {
    use ashd_niri::niri_ipc::{Event, Timestamp, WindowLayout, Workspace};

    use super::*;

    fn ws(id: u64, idx: u8, active: bool, hidden: bool) -> Workspace {
        Workspace {
            id,
            idx,
            name: None,
            output: Some("DP-1".into()),
            is_urgent: false,
            is_active: active,
            is_focused: active,
            active_window_id: None,
            mode: Default::default(),
            is_hidden: hidden,
            fullscreen_window_id: None,
            fullscreen_origin_id: None,
        }
    }

    fn win(id: u64, ws: u64, focused: bool, ts: u64) -> Window {
        Window {
            id,
            title: Some(format!("t{id}")),
            app_id: Some("kitty".into()),
            pid: None,
            workspace_id: Some(ws),
            is_focused: focused,
            is_floating: false,
            is_urgent: false,
            layout: WindowLayout {
                pos_in_scrolling_layout: Some((1, 1)),
                tile_size: (1.0, 1.0),
                window_size: (1, 1),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0.0, 0.0),
                pos_in_canvas: None,
                is_pinned: false,
            },
            focus_timestamp: Some(Timestamp { secs: ts, nanos: 0 }),
            hidden_from_workspace_id: None,
        }
    }

    /// desks 1 (02, here) · 2 (01) · 3 (03), and the hidden scratch workspace 9
    fn niri() -> NiriState {
        let mut n = NiriState::default();
        n.apply(Event::WorkspacesChanged {
            workspaces: vec![ws(2, 1, false, false), ws(1, 2, true, false), ws(3, 3, false, false), ws(9, 0, false, true)],
        });
        n.apply(Event::WindowsChanged {
            windows: vec![win(10, 3, false, 5), win(11, 1, true, 9), win(12, 2, false, 7), win(13, 1, false, 3), win(14, 9, false, 8)],
        });
        n
    }

    #[test]
    fn the_indicator_counts_windows_and_marks_the_focused_one() {
        // one window, focused: the 14 px bar
        let one = indicator(&[(1, true, true)]);
        assert_eq!(one.segments, vec![(1, Seg::Focused)]);
        assert_eq!(segment_width(Seg::Focused, 1), 14.0);
        // three: focused wide, one here, one elsewhere
        let three = indicator(&[(3, false, false), (1, true, true), (2, true, false)]);
        assert_eq!(three.segments, vec![(1, Seg::Focused), (2, Seg::Here), (3, Seg::Elsewhere)]);
        assert_eq!(three.extra, 0);
        assert_eq!(segment_width(Seg::Focused, 3), 10.0);
        assert_eq!(segment_width(Seg::Here, 3), 4.0);
        // six, all elsewhere: four segments and +2
        let six: Vec<_> = (1..=6).map(|i| (i, false, false)).collect();
        let six = indicator(&six);
        assert_eq!(six.segments.len(), 4);
        assert_eq!(six.extra, 2);
        // the focused one past the fourth replaces the last segment
        let mut many: Vec<_> = (1..=38).map(|i| (i, true, false)).collect();
        many[30].2 = true;
        let many = indicator(&many);
        assert_eq!(many.segments.last(), Some(&(31, Seg::Focused)));
        assert_eq!(many.extra, 34);
        assert_eq!(indicator(&[]), Indicator::default());
    }

    #[test]
    fn entries_put_this_desk_first_then_the_others_in_screen_order() {
        let n = niri();
        let here = here_desk(&n, Some("DP-1"));
        assert_eq!(here, Some(1));
        let order = crate::windows_mru(&n, "kitty");
        let e = entries(&n, "kitty", here, &order);
        // hidden window 14 is not listed; here (11 focused, 13), then 01 (12), then 03 (10)
        let ids: Vec<_> = e.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![11, 13, 12, 10]);
        assert_eq!(e.iter().map(|e| chip(e.number)).collect::<Vec<_>>(), vec!["02", "02", "01", "03"]);
        assert_eq!(count_label(&e), "4 windows · 2 here");
        let rows: Vec<&Entry> = e.iter().collect();
        let g = groups(&rows);
        assert_eq!(g.iter().map(Group::label).collect::<Vec<_>>(), vec!["here · 2", "workspace 01 · 1", "workspace 03 · 1"]);
        // a snapshot order wins over the live MRU order
        let e = entries(&n, "kitty", here, &[13, 11]);
        assert_eq!(e[0].id, 13);
    }

    #[test]
    fn the_current_window_survives_a_layer_holding_the_keyboard() {
        let mut n = niri();
        assert_eq!(current_window(&n), Some(11));
        // a popup holds the keyboard: niri reports no focused window
        n.apply(Event::WindowsChanged {
            windows: n.windows.values().cloned().map(|mut w| {
                w.is_focused = false;
                w
            }).collect(),
        });
        assert_eq!(current_window(&n), None);
        let mut ws = n.workspaces.values().cloned().collect::<Vec<_>>();
        for w in &mut ws {
            if w.id == 1 {
                w.active_window_id = Some(13);
            }
        }
        n.apply(Event::WorkspacesChanged { workspaces: ws });
        assert_eq!(current_window(&n), Some(13));
        let e = entries(&n, "kitty", Some(1), &[]);
        assert!(e.iter().find(|e| e.id == 13).unwrap().focused);
    }

    #[test]
    fn the_filter_is_case_insensitive_on_title_and_app_id() {
        assert_eq!(find_ci("Pull request #1421", "REQ"), Some(5..8));
        assert_eq!(find_ci("ArchWiki — Bluetooth", "wiki — b"), Some(4..14));
        assert_eq!(find_ci("abc", "abcd"), None);
        assert_eq!(find_ci("abc", ""), None);
        // a non-ASCII title keeps byte ranges on char boundaries
        let r = find_ci("Ünïcode Ärger", "ärg").unwrap();
        assert_eq!(&"Ünïcode Ärger"[r], "Ärg");
        let n = niri();
        let e = entries(&n, "kitty", Some(1), &[]);
        assert_eq!(filter(&e, "T1", "kitty").len(), 4); // t10 … t13
        assert_eq!(filter(&e, "t12", "kitty").iter().map(|e| e.id).collect::<Vec<_>>(), vec![12]);
        assert_eq!(filter(&e, "KIT", "kitty").len(), 4, "the app id matches every window");
        assert_eq!(filter(&e, "  ", "kitty").len(), 4);
        assert_eq!(shown_label(1, 38, "x"), "1 of 38");
        assert_eq!(shown_label(38, 38, ""), "38 windows");
    }

    #[test]
    fn the_list_scrolls_rows_into_view_and_keeps_a_sticky_header() {
        // groups of 3 and 20 rows
        let g = vec![
            Group { desk: Some(1), number: Some(2), here: true, rows: 0..3 },
            Group { desk: Some(2), number: Some(1), here: false, rows: 3..23 },
        ];
        let (tops, total) = layout(&g);
        assert_eq!(tops, vec![0.0, geom::GROUP_H + 3.0 * geom::ROW_H]);
        assert_eq!(total, 2.0 * geom::GROUP_H + 23.0 * geom::ROW_H);
        let view = geom::LIST_H;
        // a row below the view scrolls up just enough
        let o = scroll_to_row(&g, &tops, total, 15, 0.0, view);
        let top = row_top(&g, &tops, 15).unwrap();
        assert_eq!(o, top + geom::ROW_H - view);
        // going back up keeps the row under the sticky header
        let o2 = scroll_to_row(&g, &tops, total, 3, o, view);
        assert_eq!(o2, row_top(&g, &tops, 3).unwrap() - geom::GROUP_H);
        // a row that is already in view does not scroll
        assert_eq!(scroll_to_row(&g, &tops, total, 4, o2, view), o2);
        // never past the end
        assert!(scroll_to_row(&g, &tops, total, 22, 0.0, view) <= total - view);
        // sticky: nothing at the top; the second group's header once its own scrolled away
        assert_eq!(sticky(&tops, 0.0), None);
        assert_eq!(sticky(&tops, 10.0), Some((0, 0.0)));
        // the next header pushes the sticky one up
        let (gi, push) = sticky(&tops, tops[1] - 10.0).unwrap();
        assert_eq!(gi, 0);
        assert_eq!(push, -(geom::GROUP_H - 10.0));
        assert_eq!(sticky(&tops, tops[1] + 1.0), Some((1, 0.0)));
    }
}
