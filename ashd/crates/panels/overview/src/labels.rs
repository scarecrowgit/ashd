//! Where the names of the groups and "what you see now, 62%" stand on the canvas map, so that no
//! two texts are printed over each other. Pure geometry in output px.
//!
//! The rule: the titles on the tiles stay. A group's name stands over the left end of its frame; it
//! is shortened before the next text on its right, and left out when less than [`NAME_MIN`] is left.
//! Of two names in one place the earlier group keeps it (regions, then clusters from the left). The
//! label of the view gives way to all of them: it takes the first free one of eight places around and
//! inside the corners of its frame, above on the right as on the board first, and is left out when
//! none is free (the zoom is in the bar as well).

use ashd_niri::PlaneRect;

use crate::geom;

/// Line heights, and an advance per character that no mono font of the themes exceeds.
const NAME: (f64, f64) = (15.5, 7.0);
const VIEW: (f64, f64) = (16.0, 7.6);
/// Least distance between two texts.
const AIR: f64 = 6.0;
/// The shortest name that still says something: about four letters.
const NAME_MIN: f64 = 32.0;
/// A name may be wider than a narrow group.
const NAME_MAX: f64 = 80.0;
/// From the frame of the view to its label.
const VIEW_OFF: f64 = 6.0;

fn width(text: &str, advance: f64) -> f64 {
    text.chars().count() as f64 * advance
}

/// What a tile at `r` has to be read in: its line of glyph and title, its glyph, or nothing.
pub fn tile_text(r: &PlaneRect) -> Option<PlaneRect> {
    let fits = |(w, h): (f32, f32)| r.w >= w as f64 && r.h >= h as f64;
    if fits(geom::TILE_TITLE) {
        Some(PlaneRect::new(r.x, r.y, r.w, geom::TILE_TITLE.1 as f64))
    } else if fits(geom::TILE_GLYPH) {
        let (x, y) = r.center();
        Some(PlaneRect::new(x - 8.0, y - 8.0, 16.0, 16.0))
    } else {
        None
    }
}

fn touches(a: &PlaneRect, b: &PlaneRect) -> bool {
    a.padded(AIR / 2.0).intersects(&b.padded(AIR / 2.0))
}

/// The place of the name of every group (`frame`, name), in their order; `None`: no room. `right` is
/// where the plane ends.
pub fn names(groups: &[(PlaneRect, &str)], texts: &[PlaneRect], right: f64) -> Vec<Option<PlaneRect>> {
    let mut taken = texts.to_vec();
    groups
        .iter()
        .map(|(frame, name)| {
            let w = width(name, NAME.1).min(frame.w.max(NAME_MAX)).min(right - frame.x);
            let mut at = PlaneRect::new(frame.x, frame.y - geom::GROUP_NAME_UP as f64, w, NAME.0);
            for other in &taken {
                if touches(&at, other) {
                    at.w = other.x - AIR - at.x;
                }
            }
            let short = at.w < NAME_MIN.min(w);
            (!short && at.w > 0.0).then(|| {
                taken.push(at);
                at
            })
        })
        .collect()
}

/// The place of the label `text` of the view `frame` on the `plane`; `None`: every place is taken.
pub fn view(frame: &PlaneRect, text: &str, taken: &[PlaneRect], plane: &PlaneRect) -> Option<PlaneRect> {
    let (h, w) = (VIEW.0, width(text, VIEW.1));
    let (left, right) = (frame.x, frame.right() - w);
    let (over, under) = (frame.y - VIEW_OFF - h, frame.bottom() + VIEW_OFF);
    let (top, bottom) = (frame.y + VIEW_OFF, frame.bottom() - VIEW_OFF - h);
    let inside = [(right - VIEW_OFF, top), (left + VIEW_OFF, top), (right - VIEW_OFF, bottom), (left + VIEW_OFF, bottom)];
    let room = frame.w >= w + 2.0 * VIEW_OFF && frame.h >= h + 2.0 * VIEW_OFF;
    [(right, over), (left, over), (right, under), (left, under)]
        .into_iter()
        .chain(inside.into_iter().filter(|_| room))
        .map(|(x, y)| PlaneRect::new(x, y, w, h))
        .find(|at| {
            let on_plane = at.x >= plane.x && at.right() <= plane.right() && at.y >= plane.y && at.bottom() <= plane.bottom() + VIEW_OFF;
            on_plane && !taken.iter().any(|t| touches(at, t))
        })
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    const PLANE: PlaneRect = PlaneRect { x: 96.0, y: 112.0, w: 1272.0, h: 850.0 };
    const NOW: &str = "what you see now, 62%";

    fn r(x: f64, y: f64, w: f64, h: f64) -> PlaneRect {
        PlaneRect::new(x, y, w, h)
    }

    /// Every text there is, and that no two touch.
    fn check(groups: &[(PlaneRect, &str)], tiles: &[PlaneRect], frame: &PlaneRect) -> (Vec<Option<PlaneRect>>, Option<PlaneRect>) {
        let mut all: Vec<PlaneRect> = tiles.iter().filter_map(tile_text).collect();
        let fixed = all.len();
        let names = names(groups, &all, PLANE.right());
        all.extend(names.iter().flatten());
        let view = view(frame, NOW, &all, &PLANE);
        all.extend(view);
        for (i, a) in all.iter().enumerate().skip(fixed) {
            for b in &all[..i] {
                assert!(!a.intersects(b), "{a:?} over {b:?}");
            }
        }
        (names, view)
    }

    /// Board CanvasMap: nothing is in the way.
    #[test]
    fn as_on_the_board() {
        let groups = [(r(296.0, 220.0, 450.0, 348.0), "shell work"), (r(1056.0, 204.0, 242.0, 410.0), "reading")];
        let frame = r(700.0, 366.0, 520.0, 288.0);
        let (names, view) = check(&groups, &[], &frame);
        assert_eq!(names[0].map(|n| (n.x, n.y)), Some((296.0, 196.0)));
        assert_eq!(view.map(|v| (v.right(), v.y)), Some((1220.0, 344.0)));
    }

    /// Finding 17: the frame of the view ends where the name of the group stands.
    #[test]
    fn the_view_gives_way_to_a_name() {
        let group = r(500.0, 400.0, 300.0, 200.0);
        let frame = r(420.0, 398.0, 160.0, 90.0);
        let (names, view) = check(&[(group, "qa-many ×29")], &[], &frame);
        assert_eq!(names[0].map(|n| n.x), Some(500.0), "the name stays");
        assert_eq!(view.map(|v| (v.x, v.y)), Some((frame.right() - 21.0 * VIEW.1, frame.bottom() + VIEW_OFF)), "under its frame");
        // the same corner exactly
        let (names, view) = check(&[(group, "qa-many ×29")], &[], &group);
        assert!(names[0].is_some() && view.is_some());
    }

    #[test]
    fn names_are_shortened_then_left_out() {
        let a = (r(300.0, 400.0, 400.0, 100.0), "research and reading");
        let near = |x: f64| (r(x, 404.0, 100.0, 100.0), "logs");
        assert_eq!(check(&[near(380.0), a], &[], &r(900.0, 700.0, 300.0, 170.0)).0[1].map(|n| n.right()), Some(374.0));
        assert_eq!(check(&[near(320.0), a], &[], &r(900.0, 700.0, 300.0, 170.0)).0[1], None);
        assert_eq!(check(&[near(300.0), a], &[], &r(900.0, 700.0, 300.0, 170.0)).0[1], None, "one place, two names");
        // a short name that fits whole is never "too short"
        assert!(names(&[(r(300.0, 400.0, 100.0, 100.0), "am")], &[], PLANE.right())[0].is_some());
    }

    /// Many windows, the view frame anywhere on them.
    #[test]
    fn no_two_texts_touch_wherever_the_view_is() {
        for size in [18.0, 40.0, 90.0, 150.0] {
            let tiles: Vec<PlaneRect> =
                (0..30).map(|i| r(140.0 + (i % 6) as f64 * (size + 9.0), 180.0 + (i / 6) as f64 * (size * 0.7 + 9.0), size, size * 0.7)).collect();
            let all = tiles.iter().copied().reduce(|a, b| a.union(&b)).unwrap().padded(16.0);
            let groups = [(all, "qa-many ×29"), (r(all.x + 40.0, all.y + 3.0, 200.0, 90.0), "region"), (r(all.x, all.bottom() + 20.0, 60.0, 60.0), "kitty")];
            for x in 0..40 {
                for y in 0..30 {
                    let frame = r(100.0 + x as f64 * 25.0, 160.0 + y as f64 * 21.0, 60.0 + x as f64 * 9.0, 40.0 + x as f64 * 5.0);
                    check(&groups, &tiles, &frame);
                }
            }
        }
    }
}
