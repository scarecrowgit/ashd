//! The key hints step aside for a toast. Both stand at the bottom left: a toast over the overview or
//! the canvas map covers the hints (a board that shows both does not exist; the toast has its
//! place on every board, at x 76 over the bar, and is the one that says something new). While one
//! is up the hints stand right of it.

use std::time::Duration;

use gpui::{App, Context, Div, IntoElement, ParentElement as _, Styled as _, Task, div, px};
use ashd_shell_core::{
    PanelContext, PanelId,
    corner::{self, Seat},
};
use ashd_tokens::metrics::popup;
use ashd_ui::{
    Design, theme,
    anim::motion::{self, lumen},
    follow,
    presence::Timing,
};

use crate::geom;

const TOASTS: PanelId = PanelId("toasts");
const CAPTURE: PanelId = PanelId("screenshot-hud");
/// A toast says nobody that it went: look again this often while one is up.
const LOOK: Duration = Duration::from_millis(200);

/// Whether the hints are aside, and the timer that looks when they can go back.
#[derive(Default)]
pub(crate) struct Aside {
    on: bool,
    timer: Option<Task<()>>,
}

/// A card stands in the corner of the display the modal is on.
fn occupied(ctx: &PanelContext, cx: &App) -> bool {
    let (Some(shell), Some(display)) = (ctx.shell.entity(), ctx.shell.modal_display(cx)) else { return false };
    let shell = shell.read(cx);
    let live = |id: PanelId| shell.panels().any(|p| p.id == id && p.is_live(cx));
    live(TOASTS) || (live(CAPTURE) && corner::lift(display.id, Seat::Toasts, cx) > px(0.))
}

impl Aside {
    /// Look now; `get` finds this state in the panel, `open` says that the panel is on screen.
    pub(crate) fn look<T: 'static>(this: &mut T, get: fn(&mut T) -> &mut Aside, open: fn(&T) -> bool, ctx: &PanelContext, cx: &mut Context<T>) {
        // the Classic faces have no hints
        let on = theme(cx).design == Design::Lumen && open(this) && occupied(ctx, cx);
        let aside = get(this);
        if on != aside.on {
            aside.on = on;
            cx.notify();
        }
        let ctx = ctx.clone();
        get(this).timer = on.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LOOK).await;
                let _ = this.update(cx, |this, cx| Self::look(this, get, open, &ctx, cx));
            })
        });
    }

    /// `hints` where they stand now, `top` px from the top edge.
    pub(crate) fn place(&self, top: f32, hints: Div) -> impl IntoElement + use<> {
        follow("hints", if self.on { 1. } else { 0. }, Timing::new(lumen::HOVER, motion::EASE_MOVE), move |p| {
            let left = geom::ASK_LEFT + (popup::LEFT + popup::TOAST_W + geom::HINTS_GAP - geom::ASK_LEFT) * p;
            div().absolute().left(px(left)).top(px(top)).child(hints)
        })
    }
}
