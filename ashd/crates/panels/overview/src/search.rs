//! Search over the open windows: plain substrings, any case, any script.

use crate::model::Model;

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
    fn the_highlight_does_not_depend_on_the_order() {
        assert_eq!(highlight("a", &[3, 1, 2]), Some(vec![1, 2, 3]));
        assert_eq!(highlight("a", &[]), Some(vec![]), "nothing matches: all dimmed");
        assert_eq!(highlight(" ", &[]), None, "no search");
    }
}
