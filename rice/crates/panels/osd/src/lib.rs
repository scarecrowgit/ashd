//! OSD (det-06): volume / brightness / mic / caps / layout, bottom-centre above the
//! dock, `motion::timing::OSD_{IN,HOLD,OUT}` (100 / 1200 / 200 ms). Claims
//! `Request::Osd`: performs the change through the service handle and shows the value.
//!
//! Owner: notifications. M0: shows a placeholder card for 1.2 s.

use std::time::Duration;

use gpui::{Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Task, Window, div, px};
use rice_ipc::{OsdRequest, Request, Response, VolumeChange};
use rice_shell_core::{Panel, PanelContext, PanelId, Placement};
use rice_svc_audio::Target;
use rice_tokens::{metrics, motion};
use rice_ui::{label, theme};

#[derive(Default)]
pub struct OsdState {
    /// What is shown, `None` when hidden.
    pub showing: Option<SharedString>,
    hide: Option<Task<()>>,
}

pub struct OsdPanel {
    pub ctx: PanelContext,
    pub state: OsdState,
}

impl OsdPanel {
    fn show(&mut self, what: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.state.showing = Some(what.into());
        self.state.hide = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(motion::timing::OSD_HOLD)).await;
            let _ = this.update(cx, |this, cx| {
                this.state.showing = None;
                this.ctx.shell.refresh_overlays(cx);
                cx.notify();
            });
            // (refresh_overlays is deferred, so it may be called from inside the update)
        }));
        cx.notify();
    }
}

impl Panel for OsdPanel {
    const ID: PanelId = PanelId("osd");
    const PLACEMENT: Placement = Placement::Passive;

    fn new(ctx: PanelContext, _cx: &mut Context<Self>) -> Self {
        Self { ctx, state: OsdState::default() }
    }

    fn on_request(&mut self, request: &Request, cx: &mut Context<Self>) -> Option<Response> {
        let Request::Osd(osd) = request else { return None };
        let audio = &self.ctx.services.audio.handle;
        let what = match osd {
            OsdRequest::Volume(VolumeChange::Step(d)) => {
                audio.step_volume(Target::DefaultSink, *d);
                format!("volume {d:+}")
            }
            OsdRequest::Volume(VolumeChange::Mute) => {
                audio.toggle_mute(Target::DefaultSink);
                "volume mute".into()
            }
            OsdRequest::MicMute => {
                audio.toggle_mute(Target::DefaultSource);
                "mic mute".into()
            }
            OsdRequest::Brightness(d) => format!("brightness {d:+}"),
        };
        self.show(what, cx);
        Some(Response::Ok)
    }

    fn is_live(&self, _cx: &gpui::App) -> bool {
        self.state.showing.is_some()
    }
}

impl Render for OsdPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let Some(what) = self.state.showing.clone() else { return div() };
        div().size_full().flex().flex_col().items_center().justify_end().pb(px(metrics::OSD_BOTTOM)).child(
            rice_ui::overlay_panel(cx)
                .w(px(metrics::OSD_W))
                .h(px(metrics::OSD_H))
                .px(px(14.))
                .flex()
                .items_center()
                .text_color(t.fg)
                .child(label(what, cx)),
        )
    }
}
