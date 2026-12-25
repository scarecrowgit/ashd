//! Search over the open windows: plain substrings, any case, any script.

use std::ops::Range;

use crate::model::{Model, Row};

/// Windows that match `query` (outer spaces ignored) by title, app or workspace name, the
/// focused workspace's first, then in the order of the desktop. None match an empty query.
pub fn matches(model: &Model, query: &str) -> Vec<u64> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let hit = |text: &str| text.to_lowercase().contains(&q);
    let (here, elsewhere): (Vec<_>, Vec<_>) = model.rows.iter().partition(|r| r.focused);
    here.into_iter()
        .chain(elsewhere)
        .flat_map(|row| {
            let by_name = row.name.as_deref().is_some_and(hit);
            row.order.iter().copied().filter(move |id| {
                by_name || model.wins.get(id).is_some_and(|w| hit(&w.title) || hit(&w.app) || hit(&w.app_id))
            })
        })
        .collect()
}

/// Windows of the canvas `row` that match `query` by title or app, in its order (board CanvasMap).
pub fn on_canvas(model: &Model, row: &Row, query: &str) -> Vec<u64> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let hit = |text: &str| text.to_lowercase().contains(&q);
    row.order.iter().copied().filter(|id| model.wins.get(id).is_some_and(|w| hit(&w.title) || hit(&w.app) || hit(&w.app_id))).collect()
}

/// Where `query` stands in `text`, any case: the bytes to underline.
pub fn hit(text: &str, query: &str) -> Option<Range<usize>> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    // lower case may be longer than the text: map its bytes back to the characters they come from
    let mut lower = String::new();
    let mut from = Vec::new();
    for (i, c) in text.char_indices() {
        for l in c.to_lowercase() {
            lower.push(l);
            from.resize(lower.len(), (i, i + c.len_utf8()));
        }
    }
    let at = lower.find(&q)?;
    Some(from[at].0..from[at + q.len() - 1].1)
}

/// "13 windows", and "3 of 13" while searching (`found`).
pub fn count(total: usize, found: Option<usize>) -> String {
    match found {
        Some(n) => format!("{n} of {total}"),
        None if total == 1 => "1 window".into(),
        None => format!("{total} windows"),
    }
}

/// The counter of a map without a canvas: how many windows are open, and that it shows none of them.
pub fn count_off_canvas(open: usize) -> String {
    let windows = count(open, None);
    if open == 0 { windows } else { format!("{windows}, none on a canvas") }
}

/// The aim to put back after `matches` changed under a search: niri starts again at the first one
/// when a window of the search comes or goes.
pub fn kept_aim(aim: Option<u64>, matches: &[u64]) -> Option<u64> {
    aim.filter(|id| matches.contains(id))
}

/// The match `step` further than `chosen`, stopping at both ends.
pub fn step(matches: &[u64], chosen: Option<u64>, step: i32) -> Option<u64> {
    let last = matches.len().checked_sub(1)?;
    let at = chosen.and_then(|id| matches.iter().position(|m| *m == id)).map_or(0, |i| i.saturating_add_signed(step as isize));
    matches.get(at.min(last)).copied()
}

/// What niri keeps lit for `query` and its `matches` (`SetOverviewHighlight`): nothing is dimmed
/// without a query, everything when none match. Sorted: the order says nothing to niri, so a
/// change of it is not a change of the highlight.
pub fn highlight(query: &str, matches: &[u64]) -> Option<Vec<u64>> {
    (!query.trim().is_empty()).then(|| {
        let mut ids = matches.to_vec();
        ids.sort_unstable();
        ids
    })
}

#[cfg(test)]
mod tests {
    use ashd_niri::LiveViews;
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::model::{
        self,
        tests::{model, state, win},
    };

    #[test]
    fn by_title_app_and_workspace_name() {
        let m = model();
        assert_eq!(matches(&m, "zen"), [10, 11, 12], "app");
        assert_eq!(matches(&m, "GENERAL"), [30], "title, any case");
        assert_eq!(matches(&m, "board"), [20, 23, 21, 22], "workspace name");
        assert_eq!(matches(&m, " zen "), [10, 11, 12], "outer spaces do not count");
        assert_eq!(matches(&m, "nope"), Vec::<u64>::new());
        assert_eq!(matches(&m, ""), Vec::<u64>::new());
        assert_eq!(matches(&m, "  "), Vec::<u64>::new());
        assert_eq!(matches(&m, "02"), Vec::<u64>::new(), "the number is not the name");
    }

    #[test]
    fn cyrillic_in_any_case() {
        let mut s = state();
        s.windows.insert(40, win(40, 4, "org.telegram", "Избранное — Ёлка"));
        let m = model::build(&s, &LiveViews::default(), &|_| None);
        assert_eq!(matches(&m, "избр"), [40]);
        assert_eq!(matches(&m, "ИЗБР"), [40]);
        assert_eq!(matches(&m, "ёлка"), [40]);
    }

    #[test]
    fn the_focused_workspace_comes_first() {
        let m = model();
        // the rows go by output: 30 is on the left one, the focus on workspace 1 of the other
        assert_eq!(m.rows[0].order, [30]);
        assert_eq!(matches(&m, "t"), [10, 11, 12, 13, 30, 22], "titles t10…, vesktop, kitty");
    }

    #[test]
    fn the_map_searches_its_canvas_only() {
        let m = model();
        let board = m.rows.iter().find(|r| r.canvas.is_some()).unwrap();
        assert_eq!(on_canvas(&m, board, "KITTY"), [22], "not the kitty of the strip");
        assert_eq!(on_canvas(&m, board, "c2"), [20, 23, 21, 22]);
        assert_eq!(on_canvas(&m, board, "board"), Vec::<u64>::new(), "its name says nothing about a window");
        assert_eq!(on_canvas(&m, board, " "), Vec::<u64>::new());
    }

    #[test]
    fn the_underlined_part() {
        assert_eq!(hit("NixOS manual", "os"), Some(3..5));
        assert_eq!(hit("Избранное", "БРА"), Some(4..10));
        assert_eq!(hit("İstanbul zen", "zen"), Some(10..13), "a letter that grows in lower case");
        assert_eq!(hit("ray.rs", "zen"), None);
        assert_eq!(hit("ray.rs", " "), None);
    }

    /// Boards DeskOverview, DeskOverviewFind.
    #[test]
    fn the_counter() {
        assert_eq!(count(13, None), "13 windows");
        assert_eq!(count(1, None), "1 window");
        assert_eq!(count(0, None), "0 windows");
        assert_eq!(count(13, Some(3)), "3 of 13");
        assert_eq!(count_off_canvas(12), "12 windows, none on a canvas");
        assert_eq!(count_off_canvas(1), "1 window, none on a canvas");
        assert_eq!(count_off_canvas(0), "0 windows");
    }

    #[test]
    fn the_aim_survives_a_change_of_the_windows() {
        assert_eq!(kept_aim(Some(8), &[7, 8]), Some(8));
        assert_eq!(kept_aim(Some(9), &[7, 8]), None, "its window went: the first one again");
        assert_eq!(kept_aim(None, &[7, 8]), None);
    }

    #[test]
    fn stepping_through_the_matches() {
        let m = [7, 8, 9];
        assert_eq!(step(&m, Some(7), 1), Some(8));
        assert_eq!(step(&m, Some(9), 1), Some(9), "stops at the end");
        assert_eq!(step(&m, Some(7), -1), Some(7));
        assert_eq!(step(&m, None, 1), Some(7));
        assert_eq!(step(&[], Some(7), 1), None);
    }

    #[test]
    fn the_highlight_does_not_depend_on_the_order() {
        assert_eq!(highlight("a", &[3, 1, 2]), Some(vec![1, 2, 3]));
        assert_eq!(highlight("a", &[]), Some(vec![]), "nothing matches: all dimmed");
        assert_eq!(highlight(" ", &[]), None, "no search");
    }
}
