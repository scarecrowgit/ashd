//! Rendering (boards Launcher, LauncherStates, DeskLauncher): the field, the list with the
//! thread of light that runs from the field to the selected row, and the footer of modes.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnimationExt as _, AnyElement, App, Context, Div, FontWeight, HighlightStyle, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Render, ScrollDelta, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledText, Window, div, linear_color_stop, linear_gradient, px,
};
use ashd_ipc::LauncherMode;
use ashd_ui::{
    Icon, Theme, anim, app_icon, follow, hovered, icon,
    kit::{self, KeyTone},
    metrics::{popup, radius, text as ts},
    mix,
    presence::Timing,
    alpha, theme,
};

use crate::{
    AltSubmit, CopyOutput, CtrlSubmit, ExitMode, LauncherPanel, OutputDown, OutputUp, RunStatus, RunView, SelectNext,
    SelectPrev, Submit,
    calc::{self, CalcOut},
    model::{Act, CAPTION_H, LIST_TOP, MAX_VISIBLE, Row, RowIcon, RowKind, highlight_ranges, mode_label, thread_to},
    runner::{Exit, Stream, duration_label, exit_label},
};

/// Sizes only the launcher uses (`.s-launch` of the mock).
const FIELD_H: f32 = 60.0;
/// Column of the prefix and of the row glyphs.
const GLYPH: f32 = 18.0;
const LIST_PAD: f32 = 8.0;
const LIST_BOTTOM: f32 = 10.0;
/// Where the text of a row begins, inside the row.
const ROW_TEXT: f32 = 52.0;
/// The thread: 1 px, its lit part 2 px. The mock has them at 28.5 and 28 and draws the first on
/// the whole pixel after it.
const THREAD_X: f32 = 29.0;
const LIT_X: f32 = 28.0;
/// The thread ends on the middle of the last row.
const THREAD_BOTTOM: f32 = 32.0;
const NODE: f32 = 8.0;
const NODE_HALO: f32 = 4.0;
const DOT: f32 = 5.0;
const DOT_HALO: f32 = 3.0;
const FOOT_H: f32 = 44.0;
/// Output lines shown at once (the output scrolls past that), and their height.
pub const OUT_LINES: usize = 5;
const OUT_LINE_H: f32 = ts::MONO.1;
/// One sweep of the light over "Running, 3.2 s".
const SWEEP_MS: u64 = 1800;

const SELECT: Timing = Timing::new(anim::motion::lumen::INSTANT, anim::motion::EASE_MOVE);
const THREAD: Timing = Timing::new(anim::motion::lumen::BASE, anim::motion::EASE_MOVE);

/// The modes of the footer, in the order of the board.
const MODES: [LauncherMode; 5] =
    [LauncherMode::Calc, LauncherMode::Files, LauncherMode::Run, LauncherMode::Emoji, LauncherMode::Web];

impl Render for LauncherPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match ashd_ui::design(cx) {
            ashd_ui::Design::Classic => self.render_classic(window, cx).into_any_element(),
            ashd_ui::Design::Lumen => self.render_lumen(window, cx).into_any_element(),
        }
    }
}

impl LauncherPanel {
    pub(crate) fn render_lumen(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme(cx).clone();
        let q = self.query(cx);
        div().size_full().flex().justify_center().items_start().child(
            kit::popup(cx)
                .key_context("Launcher")
                .on_action(cx.listener(|this, _: &AltSubmit, _, cx| this.activate(Submit::Alt, cx)))
                .on_action(cx.listener(|this, _: &CtrlSubmit, _, cx| this.activate(Submit::Ctrl, cx)))
                .on_action(cx.listener(|this, _: &CopyOutput, _, cx| this.copy_output(cx)))
                .on_action(cx.listener(|this, _: &ExitMode, _, cx| this.exit_mode(cx)))
                .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.move_selection(1, cx)))
                .on_action(cx.listener(|this, _: &SelectPrev, _, cx| this.move_selection(-1, cx)))
                .on_action(cx.listener(|this, _: &OutputUp, _, cx| this.scroll_output(-(OUT_LINES as isize), cx)))
                .on_action(cx.listener(|this, _: &OutputDown, _, cx| this.scroll_output(OUT_LINES as isize, cx)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        use gpui::Focusable as _;
                        this.input.focus_handle(cx).focus(window, cx)
                    }),
                )
                .mt(px(popup::LAUNCHER_TOP))
                .w(px(popup::LAUNCHER_W))
                .child(self.render_field(&t, cx))
                .children(self.render_list(&t, cx))
                .children(self.render_empty(&q, cx))
                .child(self.render_footer(&t, cx)),
        )
    }
}

impl LauncherPanel {
    fn render_field(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let lead: AnyElement = match self.mode {
            None => icon(Icon::Search, GLYPH).text_color(t.fg).into_any_element(),
            Some(m) => div()
                .id("mode-key")
                .w(px(GLYPH))
                .flex()
                .justify_center()
                .font_family(t.font_mono.clone())
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(17.))
                .line_height(px(24.))
                .text_color(t.strong)
                .cursor_pointer()
                .child(SharedString::from(m.prefix().to_string()))
                .on_click(cx.listener(|this, _, _, cx| this.exit_mode(cx)))
                .into_any_element(),
        };
        // magnifier <-> prefix: the lead dips and comes back when the mode changes
        let lead = ashd_ui::swap("launcher-lead", self.mode.map(|m| m.prefix().to_string()), move |p| {
            div().flex().flex_none().w(px(GLYPH)).items_center().opacity(p).child(lead)
        });
        let context = if self.run.is_some() {
            // Ctrl+C copies the output (see CopyOutput)
            Some("LauncherOutput")
        } else if self.mode.is_some() && self.input.read(cx).text().is_empty() {
            // Backspace in an empty prefix mode leaves the mode (see ExitMode)
            Some("LauncherEmpty")
        } else {
            None
        };
        div()
            .h(px(FIELD_H))
            .px(px(popup::PAD))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(22.))
            .border_b_1()
            .border_color(t.line)
            .child(lead)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .text_size(px(17.))
                    .line_height(px(24.))
                    .text_color(t.strong)
                    .child(self.input.clone())
                    .when_some(context, |d, c| d.key_context(c)),
            )
            .child(
                kit::keycap("Esc", KeyTone::Subtle, cx)
                    .id("launcher-esc")
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.ctx.shell.close_modal(cx))),
            )
    }

    /// The rows on screen on their thread; nothing at all when there are none.
    fn render_list(&self, t: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        if self.rows.is_empty() {
            return None;
        }
        let shown = self.rows.iter().enumerate().skip(self.scroll).take(MAX_VISIBLE);
        let to = thread_to(shown.clone().map(|(_, r)| (r.kind, r.section.is_some())), self.selected.wrapping_sub(self.scroll));
        let mut els: Vec<AnyElement> = Vec::new();
        for (ix, row) in shown {
            if let Some(caption) = row.section {
                els.push(
                    div()
                        .h(px(CAPTION_H))
                        .flex_none()
                        .pt(px(9.))
                        .pl(px(ROW_TEXT))
                        .child(kit::label(caption, cx))
                        .into_any_element(),
                );
            }
            els.push(match (row.kind, &self.run) {
                (RowKind::Line, _) => self.render_row(ix, row, t, cx),
                (RowKind::Answer, _) => self.render_answer(ix, t, cx),
                (RowKind::Output, Some(run)) => self.render_output(ix, run, t, cx),
                (RowKind::Output, None) => div().h(px(row.kind.height())).into_any_element(),
            });
        }
        Some(
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_none()
                .pt(px(LIST_TOP))
                .px(px(LIST_PAD))
                .pb(px(LIST_BOTTOM))
                .child(div().absolute().left(px(THREAD_X)).top_0().bottom(px(THREAD_BOTTOM)).w(px(1.)).bg(t.line_2))
                .children(els)
                .child(lit_thread(to, t))
                .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                    let rows = scroll_steps(&ev.delta, RowKind::Line.height(), 1.0);
                    if rows != 0 {
                        this.scroll_by(rows, cx);
                    }
                })),
        )
    }

    /// What every kind of row does under the pointer: it takes the selection.
    fn select_on_move(&self, ix: usize, cx: &Context<Self>) -> Box<dyn Fn(&gpui::MouseMoveEvent, &mut Window, &mut App)> {
        Box::new(cx.listener(move |this, _, _, cx| {
            if this.selected != ix {
                this.selected = ix;
                cx.notify();
            }
        }))
    }

    fn render_row(&self, ix: usize, row: &Row, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let on = ix == self.selected;
        let glyph: AnyElement = match &row.icon {
            RowIcon::App(path) => app_icon(path.as_deref(), GLYPH, cx),
            RowIcon::Glyph(ic) => icon(*ic, GLYPH).text_color(if on { t.strong } else { t.fg_muted }).into_any_element(),
            RowIcon::Text(s) => div()
                .text_size(px(17.))
                .line_height(px(20.))
                .whitespace_nowrap()
                .child(SharedString::from(s.clone()))
                .into_any_element(),
        };
        let title = kit::matched(row.title.clone(), &highlight_ranges(&row.title, &row.matched), cx);
        let (plate, dot, halo) = (t.line, t.line_3, t.surface);
        div()
            .id(("launcher-row", ix as u32))
            .relative()
            .h(px(row.kind.height()))
            .pl(px(ROW_TEXT))
            .pr(px(12.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .text_color(if on { t.strong } else { t.fg })
            .cursor_pointer()
            // the plate and the dot of the thread trade places
            .child(
                follow("plate", if on { 1. } else { 0. }, SELECT, move |p| {
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .rounded(px(radius::row()))
                        .bg(alpha(plate, p))
                        .child(dot_on_thread(alpha(dot, 1. - p), alpha(halo, 1. - p)))
                })
                .fade(),
            )
            .on_mouse_move(self.select_on_move(ix, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = ix;
                this.activate(Submit::Primary, cx);
            }))
            .child(div().w(px(GLYPH)).flex().flex_none().justify_center().child(glyph))
            .child(
                kit::clip(div())
                    .map(|d| if row.mono { d.font_family(t.font_mono.clone()).text_size(px(14.)).line_height(px(20.)) } else { d.text_size(px(15.)).line_height(px(22.)) })
                    .child(title),
            )
            .child(kit::clip(kit::meta(row.subtitle.clone(), cx)).flex_1())
            .children(row.place.clone().map(|p| kit::small(p, cx).flex_none().whitespace_nowrap()))
            .children(row.hint.clone().map(|h| kit::keycap(h, KeyTone::Subtle, cx)))
            .into_any_element()
    }

    /// The answer of the calculator: the sum and, big, what it makes.
    fn render_answer(&self, ix: usize, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (sum, answer) = match &self.calc_out {
            CalcOut::Value { text, .. } => (format!("{} =", self.query(cx).trim()), calc::shown(text)),
            CalcOut::Error(why) => (why.clone(), "…".to_string()),
            CalcOut::Empty => ("15% of 80, 0xFF, 2 ^ 10".to_string(), "0".to_string()),
        };
        div()
            .id("launcher-answer")
            .h(px(RowKind::Answer.height()))
            .flex_none()
            .flex()
            .flex_col()
            .justify_center()
            .pt(px(14.))
            .pl(px(ROW_TEXT))
            .pr(px(12.))
            .cursor_pointer()
            .on_mouse_move(self.select_on_move(ix, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = ix;
                this.activate(Submit::Primary, cx);
            }))
            .child(kit::clip(kit::mono(sum, cx).text_color(t.subtle)))
            .child(kit::clip(kit::display(answer, cx).line_height(px(48.))))
            .into_any_element()
    }

    /// The end of the output of the command that was run, and how it goes with it.
    fn render_output(&self, ix: usize, run: &RunView, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let lines = run.buf.window(run.scroll, OUT_LINES);
        let running = matches!(run.status, RunStatus::Running);
        let empty_note = lines.is_empty().then_some(if running { "No output yet" } else { "No output" });
        let (status, failed) = status_text(run);
        let status: AnyElement = if running {
            sweeping(status, t)
        } else {
            div().text_color(if failed { t.strong } else { t.fg_muted }).child(SharedString::from(status)).into_any_element()
        };
        let link = if running {
            kit::link("launcher-stop", "Stop").on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.interrupt_run(cx);
            }))
        } else {
            let line = run.command.clone();
            kit::link("launcher-again", "Run again").on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.exec(Act::Run(line.clone()), cx);
            }))
        };
        div()
            .id("launcher-output")
            .h(px(RowKind::Output.height()))
            .flex_none()
            .pt(px(14.))
            .pl(px(ROW_TEXT))
            .pr(px(12.))
            .on_mouse_move(self.select_on_move(ix, cx))
            .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                cx.stop_propagation();
                let lines = scroll_steps(&ev.delta, OUT_LINE_H, 3.0);
                if lines != 0 {
                    this.scroll_output(lines, cx);
                }
            }))
            .child(
                div()
                    .h(px(OUT_LINES as f32 * OUT_LINE_H))
                    .overflow_hidden()
                    .children(lines.into_iter().map(|l| {
                        // stderr is brighter, not red
                        let color = if l.stream == Stream::Err { t.strong } else { t.fg_muted };
                        kit::clip(kit::mono(l.text, cx)).h(px(OUT_LINE_H)).text_color(color)
                    }))
                    .children(empty_note.map(|n| kit::meta(n, cx).line_height(px(OUT_LINE_H)))),
            )
            .child(
                div()
                    .mt(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .text_size(px(ts::SMALL.0))
                    .line_height(px(ts::SMALL.1))
                    .child(div().flex_none().whitespace_nowrap().child(status))
                    .child(kit::clip(kit::meta(hidden_lines(run), cx)).flex_1())
                    .child(link.focusable(false)),
            )
            .with_animation(
                ("launcher-output-in", run.seq),
                anim::tween(anim::motion::lumen::POPUP_IN, anim::motion::EASE_MOVE),
                |el, p| el.opacity(p),
            )
            .into_any_element()
    }

    /// Files and emoji nobody is called: a title and a sentence in place of the list.
    fn render_empty(&self, q: &str, cx: &App) -> Option<Div> {
        let q = q.trim();
        if !self.rows.is_empty() || q.is_empty() {
            return None;
        }
        let (title, hint) = match self.mode {
            Some(LauncherMode::Files) if !self.files.searching && self.files.results.is_some() => {
                ("No files", format!("Nothing in your files matches “{q}”."))
            }
            Some(LauncherMode::Emoji) => ("No emoji", format!("Nothing is called “{q}”.")),
            _ => return None,
        };
        Some(kit::empty(title, hint, cx).px(px(popup::PAD)).pt(px(48.)).pb(px(56.)))
    }

    /// The sentence at the right end of the footer.
    fn hint_text(&self) -> String {
        hint_text(
            self.mode,
            self.rows.get(self.selected),
            &self.calc_out,
            self.files.searching,
            self.files.results.as_ref().map_or((0, 0), |r| (r.hits.len().min(r.found), r.found)),
            self.run.as_ref().is_some_and(|r| !r.buf.is_empty()),
        )
    }

    fn render_footer(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        div()
            .h(px(FOOT_H))
            .px(px(14.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .border_t_1()
            .border_color(t.line)
            .children(MODES.into_iter().map(|m| {
                let on = self.mode == Some(m);
                let (ink, subtle, strong, plate) = (t.fg, t.subtle, t.strong, t.surface_2);
                let mono = t.font_mono.clone();
                div()
                    .id(("launcher-mode", m.prefix() as u32))
                    .flex_none()
                    .cursor_pointer()
                    // a second click leaves the mode
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_mode(if this.mode == Some(m) { None } else { Some(m) }, String::new(), cx)
                    }))
                    .child(hovered("mode", move |p| {
                        let p = if on { 1. } else { p };
                        div()
                            .h(px(28.))
                            .px(px(8.))
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .rounded(px(radius::key()))
                            .bg(alpha(plate, p))
                            .child(
                                div()
                                    .font_family(mono)
                                    .text_size(px(13.))
                                    .line_height(px(16.))
                                    .text_color(ink)
                                    .child(SharedString::from(m.prefix().to_string())),
                            )
                            .child(
                                div()
                                    .text_size(px(ts::SMALL.0))
                                    .line_height(px(ts::SMALL.1))
                                    .text_color(mix(subtle, strong, p))
                                    .child(mode_label(m)),
                            )
                    }))
            }))
            .child(kit::clip(kit::meta(self.hint_text(), cx)).flex_1().pr(px(6.)).text_right())
    }
}

/// What the keys do now, and nothing they cannot do: without a row there is nothing to open or
/// copy. `files` is (shown, found), `output` whether a command printed something.
fn hint_text(
    mode: Option<LauncherMode>,
    selected: Option<&Row>,
    calc: &CalcOut,
    searching: bool,
    files: (usize, usize),
    output: bool,
) -> String {
    match (mode, selected) {
        (None, _) => String::new(),
        (Some(LauncherMode::Files), _) if searching => "Searching…".into(),
        (Some(LauncherMode::Run), None) => "No history yet, type a command".into(),
        (Some(_), None) => String::new(),
        (Some(LauncherMode::Calc), Some(Row { kind: RowKind::Line, place: Some(result), .. })) => {
            format!("Enter puts it back, Shift+Enter copies {result}")
        }
        (Some(LauncherMode::Calc), Some(_)) => match calc {
            CalcOut::Value { int: Some(int), .. } => format!("Enter copies, Shift+Enter copies {int}"),
            CalcOut::Value { .. } => "Enter copies".into(),
            CalcOut::Empty | CalcOut::Error(_) => String::new(),
        },
        (Some(LauncherMode::Files), Some(_)) => format!("{} of {}, Shift+Enter opens the folder", files.0, files.1),
        (Some(LauncherMode::Run), Some(_)) if output => "Ctrl+Enter in a terminal, Ctrl+C copies".into(),
        (Some(LauncherMode::Run), Some(_)) => "Ctrl+Enter in a terminal".into(),
        (Some(LauncherMode::Emoji), Some(_)) => "Enter copies".into(),
        (Some(LauncherMode::Web), Some(Row { primary: Act::Put(_), .. })) => "Enter picks the engine".into(),
        (Some(LauncherMode::Web), Some(_)) => "Enter opens your browser".into(),
    }
}

/// Wheel up (positive) scrolls towards the top.
fn scroll_steps(delta: &ScrollDelta, step: f32, factor: f32) -> isize {
    let dy = match delta {
        ScrollDelta::Lines(p) => p.y,
        ScrollDelta::Pixels(p) => f32::from(p.y) / step,
    };
    (-dy * factor).round() as isize
}

/// The light that runs from the field down to the selected row and ends in a node. It covers
/// the hairline under the field.
fn lit_thread(to: f32, t: &Theme) -> impl IntoElement + use<> {
    let (light, halo) = (t.light(), t.line);
    follow("launcher-thread", to, THREAD, move |to| {
        div()
            .absolute()
            .left(px(LIT_X))
            .top(px(-1.))
            .w(px(2.))
            .h(px(to))
            .bg(linear_gradient(180., linear_color_stop(alpha(light, 0.15), 0.), linear_color_stop(light, 1.)))
            .child(disc(NODE + 2. * NODE_HALO, halo).left(px(1. - NODE / 2. - NODE_HALO)).bottom(px(-NODE / 2. - NODE_HALO)))
            .child(disc(NODE, light).left(px(1. - NODE / 2.)).bottom(px(-NODE / 2.)))
    })
}

/// A row's own mark on the thread, with a gap around it.
fn dot_on_thread(dot: gpui::Hsla, halo: gpui::Hsla) -> Div {
    disc(DOT + 2. * DOT_HALO, halo)
        .left(px(THREAD_X + 0.5 - LIST_PAD - DOT / 2. - DOT_HALO))
        .top(px(RowKind::Line.mid() - DOT / 2. - DOT_HALO))
        .child(disc(DOT, dot).left(px(DOT_HALO)).top(px(DOT_HALO)))
}

fn disc(d: f32, color: gpui::Hsla) -> Div {
    div().absolute().size(px(d)).rounded_full().bg(color)
}

/// "Running, 3.2 s", "Exit 3, 0.4 s", "Stopped, 12 s"; whether it went wrong.
fn status_text(run: &RunView) -> (String, bool) {
    match &run.status {
        RunStatus::Running => (format!("Running, {}", duration_label(run.started.elapsed())), false),
        RunStatus::Done { took, .. } if run.stopped => (format!("Stopped, {}", duration_label(*took)), false),
        RunStatus::Done { exit, took } => {
            (format!("{}, {}", exit_label(*exit), duration_label(*took)), *exit != Exit::Code(0))
        }
        RunStatus::Failed(why) => (why.clone(), true),
    }
}

/// What of the output is not on screen.
fn hidden_lines(run: &RunView) -> String {
    hidden_text(run.scroll, run.buf.visible_len().saturating_sub(run.scroll + OUT_LINES), run.buf.dropped)
}

fn hidden_text(above: usize, below: usize, dropped: usize) -> String {
    let more = |n: usize, place: &str| match n {
        0 => None,
        1 => Some(format!("1 more line {place}")),
        n => Some(format!("{n} more lines {place}")),
    };
    let dropped = (dropped > 0).then(|| format!("the first {dropped} are gone"));
    [more(above, "above"), more(below, "below"), dropped].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// Text with a light that wanders through it (`.lm-thinking`), for as long as it is on screen.
/// Plain and muted under reduced motion.
fn sweeping(text: String, t: &Theme) -> AnyElement {
    if anim::reduced_motion() {
        return div().text_color(t.fg_muted).child(SharedString::from(text)).into_any_element();
    }
    let (dim, bright) = (t.subtle, t.strong);
    let sweep = gpui::Animation::new(std::time::Duration::from_millis(anim::duration_ms(SWEEP_MS))).repeat();
    div()
        .with_animation("launcher-sweep", sweep, move |el, p| {
            let n = text.chars().count().max(1) as f32;
            let runs: Vec<_> = text
                .char_indices()
                .enumerate()
                .map(|(i, (at, c))| {
                    let color = mix(dim, bright, sweep_light((i as f32 + 0.5) / n, p));
                    (at..at + c.len_utf8(), HighlightStyle { color: Some(color), ..Default::default() })
                })
                .collect();
            el.child(StyledText::new(text.clone()).with_highlights(runs))
        })
        .into_any_element()
}

/// Brightness at `x` (0..=1 of the text) at the moment `p` of a sweep: a gradient twice as wide
/// as the text, its peak in the middle and gone 20 % to either side, that moves by its own width.
fn sweep_light(x: f32, p: f32) -> f32 {
    let at = ((x + 1.0 - 2.0 * p) / 2.0).rem_euclid(1.0);
    (1.0 - (at - 0.5).abs() / 0.2).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tester T2: "No files" still offered to open the folder.
    #[test]
    fn the_footer_offers_only_what_can_be_done() {
        use LauncherMode::*;
        let row = Row::new(RowIcon::Glyph(Icon::File), "a", "", Act::Copy("a".into()));
        let hint = |mode, row, files, output| hint_text(Some(mode), row, &CalcOut::Empty, false, files, output);
        assert_eq!(hint(Files, None, (0, 0), false), "");
        assert_eq!(hint(Files, Some(&row), (4, 14), false), "4 of 14, Shift+Enter opens the folder");
        assert_eq!(hint(Emoji, None, (0, 0), false), "");
        assert_eq!(hint(Run, Some(&row), (0, 0), false), "Ctrl+Enter in a terminal", "no output, nothing to copy");
        assert_eq!(hint(Run, Some(&row), (0, 0), true), "Ctrl+Enter in a terminal, Ctrl+C copies");
        let calc = |out: CalcOut| hint_text(Some(Calc), Some(&Row::answer()), &out, false, (0, 0), false);
        assert_eq!(calc(CalcOut::Empty), "");
        assert_eq!(calc(CalcOut::Error("no".into())), "");
        assert_eq!(calc(CalcOut::Value { text: "606.6667".into(), int: Some("607".into()) }), "Enter copies, Shift+Enter copies 607");
    }

    #[test]
    fn hidden_output_is_counted_in_words() {
        assert_eq!(hidden_text(4, 0, 0), "4 more lines above");
        assert_eq!(hidden_text(1, 2, 0), "1 more line above, 2 more lines below");
        assert_eq!(hidden_text(1995, 0, 300), "1995 more lines above, the first 300 are gone");
        assert_eq!(hidden_text(0, 0, 0), "");
    }

    #[test]
    fn the_sweep_crosses_the_text_once_a_loop() {
        assert!(sweep_light(0.5, 0.25) > 0.7);
        assert_eq!(sweep_light(0.5, 0.75), 0.0);
        assert!((sweep_light(0.3, 0.0) - sweep_light(0.3, 1.0)).abs() < 1e-4, "no jump where the loop closes");
    }

    /// Board LauncherStates, "Commands": five lines and the status row fit the block.
    #[test]
    fn the_output_fits_its_block() {
        assert!(14.0 + OUT_LINES as f32 * OUT_LINE_H + 8.0 + ts::SMALL.1 + 1.0 <= RowKind::Output.height());
    }
}
