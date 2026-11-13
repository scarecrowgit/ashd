//! `Shell`: the root state entity, and `ShellHandle`, what panels use to talk to it.

use std::collections::HashMap;

use gpui::{App, Context, DisplayId, Entity, WeakEntity};
use rice_ipc::{Response, ShellStatus, SurfaceStatus};
use rice_niri::{NiriHandle, NiriState, niri_ipc};

use crate::{
    DisplayInfo, ModalAnchor, PanelId, PanelInstance, PanelRegistry,
    surfaces::DisplaySurfaces,
};

/// A running service: its latest published state (observe it) + its command handle.
pub struct Service<S: 'static, H> {
    /// Replaced wholesale on every update from the service thread; `cx.notify()`d.
    pub state: Entity<S>,
    pub handle: H,
}

impl<S: 'static, H: Clone> Clone for Service<S, H> {
    fn clone(&self) -> Self {
        Self { state: self.state.clone(), handle: self.handle.clone() }
    }
}

/// Every M1 service. Later services are added here (integrator, additive).
#[derive(Clone)]
pub struct Services {
    pub niri: Service<NiriState, NiriHandle>,
    pub sysinfo: Service<rice_svc_sysinfo::SysinfoState, rice_svc_sysinfo::Handle>,
    pub audio: Service<rice_svc_audio::AudioState, rice_svc_audio::Handle>,
    pub apps: Service<rice_svc_apps::AppsState, rice_svc_apps::Handle>,
    pub notifications: Service<rice_svc_notifications::NotificationsState, rice_svc_notifications::Handle>,
    pub logind: Service<rice_svc_logind::LogindState, rice_svc_logind::Handle>,
}

/// The open modal: which panel, on which display, anchored where.
#[derive(Clone, Debug, PartialEq)]
pub struct ModalState {
    pub panel: PanelId,
    pub display: DisplayId,
    pub anchor: Option<ModalAnchor>,
}

/// Root state. One per process. Panels never hold it strongly (use [`ShellHandle`]).
pub struct Shell {
    pub services: Services,
    pub(crate) registry: PanelRegistry,
    /// Modal panels (singletons), in registration order.
    pub(crate) modal_panels: Vec<PanelInstance>,
    /// Per-display surfaces and their frame/passive panel instances.
    pub(crate) displays: HashMap<DisplayId, DisplaySurfaces>,
    pub(crate) modal: Option<ModalState>,
    /// Scratchpad shown (all displays). Toggled by `rice scratch …`.
    pub scratch_visible: bool,
}

impl Shell {
    pub fn handle(cx: &Context<Self>) -> ShellHandle {
        ShellHandle(cx.entity().downgrade())
    }

    /// Display info for every display that has frame surfaces, by display id.
    pub fn displays(&self) -> Vec<&DisplayInfo> {
        let mut v: Vec<_> = self.displays.values().map(|d| &d.info).collect();
        v.sort_by_key(|d| u64::from(d.id));
        v
    }

    /// The display the user is on: niri's focused output if it maps to a GPUI display,
    /// else the first display.
    pub fn focused_display(&self, cx: &App) -> Option<DisplayId> {
        let niri = self.services.niri.state.read(cx);
        let focused = niri.focused_output();
        self.displays
            .values()
            .find(|d| focused.is_some() && d.info.output.as_deref() == focused)
            .or_else(|| self.displays.values().min_by_key(|d| u64::from(d.info.id)))
            .map(|d| d.info.id)
    }

    /// All live panel instances: modal singletons first, then per-display ones.
    pub fn panels(&self) -> impl Iterator<Item = &PanelInstance> {
        self.modal_panels.iter().chain(self.displays.values().flat_map(|d| d.panels.iter()))
    }

    pub fn modal(&self) -> Option<&ModalState> {
        self.modal.as_ref()
    }

    pub(crate) fn status(&self, cx: &App) -> ShellStatus {
        let mut surfaces = Vec::new();
        for d in self.displays() {
            let Some(d) = self.displays.get(&d.id) else { continue };
            for (kind, size) in d.surface_sizes(cx) {
                surfaces.push(SurfaceStatus {
                    kind: kind.name().into(),
                    output: d.info.output_label(),
                    width: size.width.into(),
                    height: size.height.into(),
                });
            }
        }
        ShellStatus {
            version: env!("CARGO_PKG_VERSION").into(),
            theme: rice_ui::current_theme_name(cx),
            niri_connected: self.services.niri.state.read(cx).connected,
            modal: self.modal.as_ref().map(|m| m.panel.to_string()),
            surfaces,
        }
    }
}

/// What panels hold to reach the shell. All methods are no-ops once the shell is gone.
#[derive(Clone)]
pub struct ShellHandle(pub(crate) WeakEntity<Shell>);

impl ShellHandle {
    pub fn entity(&self) -> Option<Entity<Shell>> {
        self.0.upgrade()
    }

    /// Open `panel` (a `Placement::Modal` panel id) on the focused display, closing any
    /// other modal first. `anchor`: where a popup attaches (output-local px).
    ///
    /// Like every `ShellHandle` method that calls back into panels (`open_modal`,
    /// `close_modal`, `toggle_modal`, `refresh_overlays`, `set_scratch_visible`), it is
    /// deferred to the end of the current effect cycle, so it is safe to call from inside
    /// your own panel's update (listeners, `on_request`, subscriptions).
    pub fn open_modal(&self, panel: PanelId, anchor: Option<ModalAnchor>, cx: &mut App) {
        self.deferred(cx, move |shell, cx| crate::overlay::open_modal(shell, panel, anchor, cx));
    }

    pub fn close_modal(&self, cx: &mut App) {
        self.deferred(cx, crate::overlay::close_modal);
    }

    /// Open if closed (or another modal is open), close if `panel` is the open one.
    pub fn toggle_modal(&self, panel: PanelId, anchor: Option<ModalAnchor>, cx: &mut App) {
        let open = self.modal(cx).map(|m| m.panel) == Some(panel);
        if open { self.close_modal(cx) } else { self.open_modal(panel, anchor, cx) }
    }

    pub fn modal(&self, cx: &App) -> Option<ModalState> {
        self.0.upgrade().and_then(|s| s.read(cx).modal.clone())
    }

    /// The anchor the open modal was opened with, if `panel` is the open modal.
    pub fn modal_anchor(&self, panel: PanelId, cx: &App) -> Option<ModalAnchor> {
        self.modal(cx).filter(|m| m.panel == panel).and_then(|m| m.anchor)
    }

    /// The display the open modal is shown on (or the focused display).
    pub fn modal_display(&self, cx: &App) -> Option<DisplayInfo> {
        let shell = self.0.upgrade()?;
        let shell = shell.read(cx);
        let id = shell.modal.as_ref().map(|m| m.display).or_else(|| shell.focused_display(cx))?;
        shell.displays.get(&id).map(|d| d.info.clone())
    }

    /// Live info for `display` (the output name arrives from niri after startup, so
    /// prefer this over the `PanelContext::display` snapshot).
    pub fn display(&self, display: DisplayId, cx: &App) -> Option<DisplayInfo> {
        let shell = self.0.upgrade()?;
        shell.read(cx).displays.get(&display).map(|d| d.info.clone())
    }

    /// Re-evaluate `Panel::is_live` of passive panels: create / destroy passive overlays.
    pub fn refresh_overlays(&self, cx: &mut App) {
        self.deferred(cx, crate::overlay::refresh_passive);
    }

    pub fn set_scratch_visible(&self, visible: bool, cx: &mut App) {
        self.deferred(cx, move |shell, cx| crate::surfaces::set_scratch_visible(shell, visible, cx));
    }

    /// Run a niri action (fire-and-forget).
    pub fn niri_action(&self, action: niri_ipc::Action, cx: &App) {
        if let Some(shell) = self.0.upgrade() {
            shell.read(cx).services.niri.handle.send_action(action);
        }
    }

    /// Launch a program through niri (`Action::Spawn`): it inherits niri's environment,
    /// not the shell's.
    pub fn spawn(&self, argv: impl IntoIterator<Item = impl Into<String>>, cx: &App) {
        self.niri_action(rice_niri::spawn_action(argv), cx);
    }

    /// Answer for `Request::Status`.
    pub fn status(&self, cx: &App) -> Response {
        match self.0.upgrade() {
            Some(s) => Response::Status(s.read(cx).status(cx)),
            None => Response::error("shell is gone"),
        }
    }

    fn deferred(&self, cx: &mut App, f: impl FnOnce(&Entity<Shell>, &mut App) + 'static) {
        let weak = self.0.clone();
        cx.defer(move |cx| {
            if let Some(shell) = weak.upgrade() {
                f(&shell, cx);
            }
        });
    }
}

