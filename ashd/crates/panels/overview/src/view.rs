//! What the shell draws over niri's overview (board Overview): the search line across the top with
//! its counter, the key hints above the bar and, while searching an overview without rows,
//! the first matches. [`ask`] and
//! [`hints`] are the canvas map's too.

use gpui::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use ashd_shell_core::hit_area;
use ashd_ui::{kit, row_tick, theme};

use crate::{OverviewPanel, aside::Aside, geom, glyph, search};

/// "Where is it?": the search line, `width` wide. The text is `query`; the keyboard is the panel's.
pub(crate) fn ask(query: &str, count: String, width: f32, cx: &App) -> Div {
    let t = theme(cx);
    // it takes no room: the first letter stands where the line begins
    let caret = div().relative().w_0().h(px(geom::CARET_H)).flex_none().child(div().absolute().top_0().left_0().w(px(1.)).h_full().bg(t.light()));
    let text = div().flex().flex_none().items_center().pr(px(1.));
    let text = if query.is_empty() {
        text.child(caret).child(kit::title("Where is it?", cx).text_color(t.subtle).whitespace_nowrap())
    } else {
        text.child(kit::title(query.to_string(), cx).whitespace_nowrap()).child(caret)
    };
    div()
        .w(px(width))
        .h(px(geom::ASK_H))
        .pl(px(2.))
        .flex()
        .items_center()
        .gap(px(24.))
        .border_b_1()
        .border_color(t.line)
        // a query longer than the line shows its end: the auto margin takes the free space, and
        // there is none left for it once the text overflows to the left
        .child(div().flex_1().min_w_0().overflow_hidden().flex().justify_end().child(text.mr_auto()))
        // the counter stands a little lower than the middle of the line
        .child(kit::meta(count, cx).flex_none().whitespace_nowrap().mt(px(4.)))
}

/// The key hints, where they stand on an output `h` high: `aside` of a toast when there is one.
pub(crate) fn hints(keys: &[(&[&str], &str)], aside: &Aside, h: f32, cx: &App) -> impl IntoElement + use<> {
    let top = h - f32::from(theme(cx).bar_h) - geom::HINTS_UP;
    aside.place(top, kit::key_hints(keys.iter().copied(), cx))
}

const KEYS: [(&[&str], &str); 6] = [
    (&["←", "→", "↑", "↓"], "Choose"),
    (&["Enter"], "Go there"),
    (&["Shift"], "and an arrow moves the window"),
    (&["Del"], "Close it"),
    (&["Tab"], "Map"),
    (&["Esc"], "Back"),
];

impl Render for OverviewPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl OverviewPanel {
    pub(crate) fn render_lumen(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (w, h) = crate::out_size(&self.ctx, cx);
        let count = search::count(self.model.wins.len(), self.searching().then_some(self.matches.len()));
        let line = ask(self.query.text(), count, w - geom::ASK_LEFT - geom::ASK_RIGHT, cx);
        div()
            .id("overview")
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .key_context(crate::KEY_CONTEXT)
            .on_key_down(cx.listener(Self::on_key_down))
            // the line and the list take the pointer, the rest of the output belongs to niri
            .child(div().absolute().left(px(geom::ASK_LEFT)).top(px(geom::ASK_TOP)).child(hit_area(line)))
            .when(!self.rows && !self.matches.is_empty(), |d| {
                d.child(div().absolute().left(px(geom::ASK_LEFT)).top(px(geom::RESULTS_TOP)).child(hit_area(self.results(cx))))
            })
            .child(hints(&KEYS, &self.aside, h, cx))
    }
}

impl OverviewPanel {
    /// The matches around the chosen one, for an overview without rows. In rows niri marks them in
    /// the captions of the windows.
    fn results(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chosen = self.chosen.and_then(|id| self.matches.iter().position(|m| *m == id)).unwrap_or(0);
        let first = (chosen + 1).saturating_sub(geom::RESULTS_MAX);
        let rows: Vec<AnyElement> = self.matches.iter().skip(first).take(geom::RESULTS_MAX).map(|id| self.result(*id, cx)).collect();
        // niri's ring stays on the focused window: one light at a time
        kit::popup(cx).lit(false).w(px(geom::RESULTS_W)).p(px(6.)).children(rows)
    }

    fn result(&self, id: u64, cx: &mut Context<Self>) -> AnyElement {
        let Some(w) = self.model.wins.get(&id) else { return div().into_any_element() };
        let on = self.chosen == Some(id);
        let hit: Vec<_> = search::hit(w.label(), self.query.text()).into_iter().collect();
        kit::item(("ov-result", id), on)
            .icon(glyph(&self.ctx, &w.app_id, cx))
            .child(kit::clip(div()).flex_1().child(kit::matched(w.label().to_string(), &hit, cx)))
            .trailing(self.model.row_of(id).map(|r| r.label()).unwrap_or_default())
            .child(row_tick(on, 18., cx))
            .on_click(cx.listener(move |this, _, _, cx| this.go_to(id, cx)))
            .into_any_element()
    }
}
