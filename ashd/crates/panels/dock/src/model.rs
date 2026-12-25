//! What the dock shows about an app's windows, as plain data (no GPUI): the marks under the
//! button (`Bar.dc.html` `.s-pips`), the windows of the hover popup and the age groups of its list
//! (`DockPeek.dc.html`).
//!
//! "Here" is the desk the dock's output shows (a fullscreen workspace counts as the desk it
//! came from, like every other label of the shell). Windows on a hidden (scratchpad)
//! workspace are not the app's windows here: the scratchpad lists them.

use std::{ops::Range, time::Duration};

use ashd_niri::{NiriState, niri_ipc::Window};
use ashd_shell_core::ages;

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

// ── marks under the button ────────────────────────────────────────────────────

/// The marks of one button: `(window id, has the focus)` each, and the total when the windows are
/// too many to mark one by one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pips {
    pub marks: Vec<(u64, bool)>,
    pub total: Option<usize>,
}

/// One mark per window up to four; from five on a single mark (lit when the app has the focus) and
/// the total. The marks keep the windows' opening order: a focus change lights another mark
/// instead of moving one. `windows`: `(id, has the focus)`.
pub fn pips(windows: &[(u64, bool)]) -> Pips {
    let mut marks = windows.to_vec();
    marks.sort_unstable();
    if marks.len() <= geom::MAX_PIPS {
        return Pips { marks, total: None };
    }
    // One mark for the app, whichever of its windows has the focus.
    Pips { marks: vec![(0, marks.iter().any(|m| m.1))], total: Some(marks.len()) }
}

// ── the windows of the popup ──────────────────────────────────────────────────

/// The app's windows when the popup opened, most recently used first, with the time since each had
/// the focus (`None`: never). Order and groups come from it, so nothing jumps while it is open.
pub type Snapshot = Vec<(u64, Option<Duration>)>;

/// The snapshot of `app_id` now.
pub fn snapshot(niri: &NiriState, app_id: &str) -> Snapshot {
    let current = current_window(niri);
    crate::visible_windows_mru(niri, app_id)
        .into_iter()
        .map(|id| {
            let age = if current == Some(id) { Some(Duration::ZERO) } else { niri.windows.get(&id).and_then(ages::unfocused_for) };
            (id, age)
        })
        .collect()
}

/// `ASHD_DOCK_AGES="0,120,1860,18000,-"` (seconds, by the order of use; `-`: never): ages for
/// pictures and tests, the compositor's own cannot be older than its session.
pub fn with_ages(mut order: Snapshot, ages: &str) -> Snapshot {
    for (window, age) in order.iter_mut().zip(ages.split(',')) {
        window.1 = age.trim().parse().ok().map(Duration::from_secs);
    }
    order
}

/// One window of the app as the popup shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: u64,
    /// The window title (the app id when it has none).
    pub title: String,
    /// On the desk this dock's output shows.
    pub here: bool,
    pub focused: bool,
    /// Time since it had the focus (`None`: never).
    pub age: Option<Duration>,
    pub group: Age,
}

impl Entry {
    /// `now`, `2 min`, `5 h`, `1 d`; empty for a window that never had the focus.
    pub fn age_text(&self) -> String {
        if self.focused { ages::short(Duration::ZERO) } else { self.age.map(ages::short).unwrap_or_default() }
    }
}

/// The list's groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Age {
    LastHour,
    Today,
    Earlier,
}

impl Age {
    /// The group of a window that had the focus `age` ago, `since_midnight` into the day. A window
    /// that never had it has nothing to be recent by.
    pub fn of(age: Option<Duration>, since_midnight: Duration) -> Self {
        match age {
            Some(a) if a < Duration::from_secs(3600) => Age::LastHour,
            Some(a) if a <= since_midnight => Age::Today,
            _ => Age::Earlier,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Age::LastHour => "Last hour",
            Age::Today => "Today",
            Age::Earlier => "Earlier",
        }
    }
}

/// The app's windows (not the hidden ones), most recently used first by the snapshot `order`;
/// windows opened since come after the others of the last hour.
pub fn entries(niri: &NiriState, app_id: &str, here: Option<u64>, order: &Snapshot, since_midnight: Duration) -> Vec<Entry> {
    let current = current_window(niri);
    let mut v: Vec<(usize, Entry)> = niri
        .windows
        .values()
        .filter(|w| w.app_id.as_deref() == Some(app_id) && !is_hidden(niri, w))
        .map(|w| {
            let at = order.iter().position(|o| o.0 == w.id);
            let age = at.map_or(Some(Duration::ZERO), |i| order[i].1);
            let desk = window_desk(niri, w);
            let entry = Entry {
                id: w.id,
                title: w.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| app_id.to_string()),
                here: desk.is_some() && desk == here,
                focused: current == Some(w.id),
                age,
                group: Age::of(age, since_midnight),
            };
            (at.unwrap_or(order.len()), entry)
        })
        .collect();
    v.sort_by_key(|(at, e)| (e.group, *at, e.id));
    v.into_iter().map(|(_, e)| e).collect()
}

/// The row the popup starts on: the window used before the one in focus, like Alt+Tab; the most
/// recent one when the app does not have the focus.
pub fn first_choice(rows: &[Entry]) -> usize {
    usize::from(rows.len() > 1 && rows[0].focused)
}

/// What to choose after `gone` left the windows `order` (its neighbour below, else above).
pub fn neighbour(order: &[u64], gone: u64, alive: impl Fn(u64) -> bool) -> Option<u64> {
    let at = order.iter().position(|id| *id == gone)?;
    let below = order[at + 1..].iter().copied().find(|id| alive(*id));
    below.or_else(|| order[..at].iter().rev().copied().find(|id| alive(*id)))
}

/// A run of rows of one age.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub age: Age,
    /// Indices into the list's rows.
    pub rows: Range<usize>,
}

/// The groups of `rows` (entries in popup order, so each age is one run); empty ones are left out.
pub fn groups(rows: &[&Entry]) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for (i, e) in rows.iter().enumerate() {
        match out.last_mut() {
            Some(g) if g.age == e.group => g.rows.end = i + 1,
            _ => out.push(Group { age: e.group, rows: i..i + 1 }),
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

/// Top of every group caption and the total height of the list's content (fixed row heights, the
/// list's padding at both ends).
pub fn layout(groups: &[Group]) -> (Vec<f32>, f32) {
    let mut y = geom::LIST_PAD;
    let mut tops = Vec::with_capacity(groups.len());
    for g in groups {
        tops.push(y);
        y += geom::GROUP_H + g.rows.len() as f32 * geom::ROW_H;
    }
    (tops, y + geom::LIST_PAD)
}

/// Top of row `row` in the list.
pub fn row_top(groups: &[Group], tops: &[f32], row: usize) -> Option<f32> {
    let g = groups.iter().position(|g| g.rows.contains(&row))?;
    Some(tops[g] + geom::GROUP_H + (row - groups[g].rows.start) as f32 * geom::ROW_H)
}

/// The scroll offset (≥ 0, px from the top) that shows row `row` below the caption that stays on
/// top, moving `offset` as little as possible.
pub fn scroll_to_row(groups: &[Group], tops: &[f32], total: f32, row: usize, offset: f32, view_h: f32) -> f32 {
    let Some(top) = row_top(groups, tops, row) else { return offset };
    let max = (total - view_h).max(0.0);
    let mut o = offset.min(top - geom::GROUP_H);
    if o <= geom::LIST_PAD {
        // the first row: the list's own padding too
        o = 0.0;
    }
    let bottom = top + geom::ROW_H + geom::LIST_PAD;
    if bottom > o + view_h {
        o = bottom - view_h;
    }
    o.clamp(0.0, max)
}

/// The caption kept on top at scroll offset `offset`: the group whose rows are there, and how far
/// up the next caption pushes it (≤ 0). `None` while the first one is still in its place.
pub fn sticky(tops: &[f32], offset: f32) -> Option<(usize, f32)> {
    let g = tops.iter().rposition(|t| *t < offset)?;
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

    /// Bar.dc.html: `mine.slice(0, mine.length > 4 ? 1 : 4)`, and the total from five on.
    #[test]
    fn a_mark_per_window_up_to_four_then_one_and_the_total() {
        assert_eq!(pips(&[]), Pips::default());
        assert_eq!(pips(&[(1, true)]), Pips { marks: vec![(1, true)], total: None });
        // opening order, whatever the focus order
        let three = pips(&[(3, true), (1, false), (2, false)]);
        assert_eq!(three, Pips { marks: vec![(1, false), (2, false), (3, true)], total: None });
        assert_eq!(pips(&[(1, false), (2, false), (3, false), (4, true)]).marks.len(), 4);
        let five: Vec<_> = (1..=5).map(|i| (i, i == 5)).collect();
        assert_eq!(pips(&five), Pips { marks: vec![(0, true)], total: Some(5) });
        let elsewhere: Vec<_> = (1..=42).map(|i| (i, false)).collect();
        assert_eq!(pips(&elsewhere), Pips { marks: vec![(0, false)], total: Some(42) });
    }

    const MIN: u64 = 60;
    const HOUR: u64 = 3600;

    fn secs(s: u64) -> Option<Duration> {
        Some(Duration::from_secs(s))
    }

    /// DockPeek.dc.html, cards: `now`, `2 min`, `31 min`, `2 h`, whatever desk they are on.
    #[test]
    fn the_windows_are_in_the_order_they_were_used() {
        let n = niri();
        let ids: Vec<_> = snapshot(&n, "kitty").iter().map(|s| s.0).collect();
        // 11 has the focus; 14 is hidden
        assert_eq!(ids, vec![11, 12, 10, 13]);
        assert_eq!(snapshot(&n, "kitty")[0].1, Some(Duration::ZERO));
        let order = vec![(11, secs(0)), (12, secs(2 * MIN)), (10, secs(31 * MIN)), (13, secs(2 * HOUR))];
        let e = entries(&n, "kitty", here_desk(&n, Some("DP-1")), &order, Duration::from_secs(14 * HOUR));
        assert_eq!(e.iter().map(|e| e.id).collect::<Vec<_>>(), vec![11, 12, 10, 13]);
        assert_eq!(e.iter().map(Entry::age_text).collect::<Vec<_>>(), vec!["now", "2 min", "31 min", "2 h"]);
        assert_eq!(e.iter().map(|e| e.here).collect::<Vec<_>>(), vec![true, false, false, true]);
        // the one before the focused window is chosen, as Alt+Tab does
        assert_eq!(first_choice(&e), 1);
        assert_eq!(first_choice(&e[1..]), 0, "the app does not have the focus");
        assert_eq!(first_choice(&e[..1]), 0);
        // a window that opened since: after the others of the last hour, not at the very end
        let e = entries(&n, "kitty", None, &vec![(11, secs(0)), (12, secs(2 * MIN)), (13, secs(2 * HOUR))], Duration::from_secs(14 * HOUR));
        assert_eq!(e.iter().map(|e| e.id).collect::<Vec<_>>(), vec![11, 12, 10, 13]);
    }

    /// DockPeek.dc.html, list: "Last hour", "Today", "Earlier"; empty groups are left out.
    #[test]
    fn the_list_groups_windows_by_age() {
        let noon = Duration::from_secs(12 * HOUR);
        let of = |s| Age::of(secs(s), noon);
        assert_eq!([of(0), of(HOUR - 1), of(HOUR), of(12 * HOUR), of(12 * HOUR + 1)], [Age::LastHour, Age::LastHour, Age::Today, Age::Today, Age::Earlier]);
        assert_eq!(Age::of(None, noon), Age::Earlier, "never had the focus");
        // half past midnight: 40 minutes ago is yesterday, and still the last hour
        assert_eq!(Age::of(secs(40 * MIN), Duration::from_secs(30 * MIN)), Age::LastHour);
        assert_eq!(Age::of(secs(2 * HOUR), Duration::from_secs(30 * MIN)), Age::Earlier);

        let n = niri();
        let order = vec![(11, secs(0)), (12, secs(5 * MIN)), (10, secs(30 * HOUR)), (13, None)];
        let e = entries(&n, "kitty", None, &order, noon);
        assert_eq!(e.last().map(Entry::age_text).as_deref(), Some(""));
        let rows: Vec<&Entry> = e.iter().collect();
        let g: Vec<_> = groups(&rows).into_iter().map(|g| (g.age.label(), g.rows)).collect();
        assert_eq!(g, vec![("Last hour", 0..2), ("Earlier", 2..4)]);
    }

    #[test]
    fn fixture_ages_go_by_the_order_of_use() {
        let order = vec![(7, secs(0)), (5, secs(3)), (6, None), (4, secs(9))];
        assert_eq!(with_ages(order, "0, 120,-"), vec![(7, secs(0)), (5, secs(120)), (6, None), (4, secs(9))]);
    }

    #[test]
    fn closing_the_chosen_window_chooses_its_neighbour() {
        let order = [1, 2, 3, 4];
        assert_eq!(neighbour(&order, 2, |id| id != 2), Some(3));
        assert_eq!(neighbour(&order, 4, |id| id != 4), Some(3));
        assert_eq!(neighbour(&order, 4, |id| id < 3), Some(2));
        assert_eq!(neighbour(&order, 1, |_| false), None);
        assert_eq!(neighbour(&order, 9, |_| true), None);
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
        let e = entries(&n, "kitty", Some(1), &Vec::new(), Duration::ZERO);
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
        let e = entries(&n, "kitty", Some(1), &Vec::new(), Duration::ZERO);
        assert_eq!(filter(&e, "T1", "kitty").len(), 4); // t10 … t13
        assert_eq!(filter(&e, "t12", "kitty").iter().map(|e| e.id).collect::<Vec<_>>(), vec![12]);
        assert_eq!(filter(&e, "KIT", "kitty").len(), 4, "the app id matches every window");
        assert_eq!(filter(&e, "  ", "kitty").len(), 4);
    }

    #[test]
    fn the_list_scrolls_rows_into_view_and_keeps_its_caption() {
        // groups of 3 and 20 rows
        let g = vec![Group { age: Age::LastHour, rows: 0..3 }, Group { age: Age::Today, rows: 3..23 }];
        let (tops, total) = layout(&g);
        assert_eq!(tops, vec![6.0, 6.0 + geom::GROUP_H + 3.0 * geom::ROW_H]);
        assert_eq!(total, 12.0 + 2.0 * geom::GROUP_H + 23.0 * geom::ROW_H);
        let view = geom::LIST_H;
        // a row below the view scrolls up just enough
        let o = scroll_to_row(&g, &tops, total, 15, 0.0, view);
        let top = row_top(&g, &tops, 15).unwrap();
        assert_eq!(o, top + geom::ROW_H + geom::LIST_PAD - view);
        // going back up keeps the row under the caption
        let o2 = scroll_to_row(&g, &tops, total, 3, o, view);
        assert_eq!(o2, row_top(&g, &tops, 3).unwrap() - geom::GROUP_H);
        // a row that is already in view does not scroll
        assert_eq!(scroll_to_row(&g, &tops, total, 4, o2, view), o2);
        // the first row brings the list's own padding back, the last one never passes the end
        assert_eq!(scroll_to_row(&g, &tops, total, 0, o, view), 0.0);
        assert_eq!(scroll_to_row(&g, &tops, total, 22, 0.0, view), total - view);
        // nothing sticks at the top; then the caption of the rows that are there
        assert_eq!(sticky(&tops, 0.0), None);
        assert_eq!(sticky(&tops, 6.0), None);
        assert_eq!(sticky(&tops, 10.0), Some((0, 0.0)));
        // the next caption pushes it up
        assert_eq!(sticky(&tops, tops[1] - 10.0), Some((0, -(geom::GROUP_H - 10.0))));
        assert_eq!(sticky(&tops, tops[1] + 1.0), Some((1, 0.0)));
    }
}
