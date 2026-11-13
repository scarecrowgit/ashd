//! rice shell runtime (GPUI): the [`Shell`] root state, the [`Panel`] contract, the
//! surface registry (rail / bar / scratchpad / overlays per display), the overlay host,
//! IPC dispatch and the bridge from service threads into GPUI entities.
//!
//! `rice-shell`'s `main` is wiring only:
//!
//! ```ignore
//! rice_shell_core::run(ShellOptions::from_env(), |reg| {
//!     reg.register::<rice_panel_bar::BarPanel>();
//!     reg.register::<rice_panel_launcher::LauncherPanel>();
//! })
//! ```

mod ipc;
mod overlay;
mod panel;
mod shell;
mod surfaces;

use std::{collections::HashMap, path::PathBuf};

use async_channel::Receiver;
use gpui::{App, AppContext as _, Entity, QuitMode};
pub use ipc::dispatch;
pub use overlay::{ModalDismiss, hit_area};
pub use panel::{ModalAnchor, ModalStyle, Panel, PanelContext, PanelId, PanelInstance, PanelRegistry, Placement, Slot};
use rice_tokens::ThemeName;
pub use shell::{ModalState, Service, Services, Shell, ShellHandle};
pub use surfaces::{DisplayInfo, SurfaceKind, SurfaceRoot, layer_options, output_uuid};

/// Startup options (`rice-shell --help`).
#[derive(Clone, Debug)]
pub struct ShellOptions {
    /// Theme at startup; default: the persisted one (`rice_tokens::state::current_theme`).
    pub theme: Option<ThemeName>,
    /// IPC socket path; default `rice_ipc::socket_path()`. `None` + `ipc = false`: no IPC.
    pub socket: Option<PathBuf>,
    pub ipc: bool,
    /// Start the D-Bus / pulse / sysinfo service threads. Off: panels get default states
    /// and disconnected handles (for screenshots and tests).
    pub services: bool,
    /// Show the scratchpad at startup.
    pub scratch_visible: bool,
}

impl Default for ShellOptions {
    fn default() -> Self {
        Self { theme: None, socket: None, ipc: true, services: true, scratch_visible: true }
    }
}

/// Run the shell until `Request::Quit` (or `cx.quit()`). Fails fast — before any window
/// opens — if another shell already serves the IPC socket.
pub fn run(options: ShellOptions, register: impl FnOnce(&mut PanelRegistry)) -> anyhow::Result<()> {
    let mut registry = PanelRegistry::default();
    register(&mut registry);

    let server = if options.ipc {
        let path = options.socket.clone().unwrap_or_else(rice_ipc::socket_path);
        Some(rice_ipc::Server::bind(&path).map_err(|e| anyhow::anyhow!("ipc socket {}: {e}", path.display()))?)
    } else {
        None
    };

    gpui_platform::application()
        .with_assets(rice_ui::Assets)
        // A shell has no "last window": surfaces come and go (overlays, scratchpad,
        // display hotplug) and the process must stay.
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            rice_ui::init(options.theme.unwrap_or_else(rice_tokens::state::current_theme), cx);
            overlay::bind_keys(cx);
            let services = start_services(options.services, cx);
            let shell = cx.new(|_| Shell {
                services: services.clone(),
                registry: registry.clone(),
                modal_panels: Vec::new(),
                displays: HashMap::new(),
                modal: None,
                scratch_visible: options.scratch_visible,
            });
            // Panels are built outside any Shell update: their `new` may read the shell.
            let ctx = PanelContext {
                shell: ShellHandle(shell.downgrade()),
                services: services.clone(),
                niri: services.niri.state.clone(),
                niri_handle: services.niri.handle.clone(),
                display: None,
            };
            let modal_panels = registry.build(|p| matches!(p, Placement::Modal(_)), &ctx, cx);
            shell.update(cx, |s, _| s.modal_panels = modal_panels);
            surfaces::sync_displays(&shell, cx);

            let weak = shell.downgrade();
            cx.observe_displays(move |_, cx| {
                if let Some(s) = weak.upgrade() {
                    surfaces::sync_displays(&s, cx);
                }
            })
            .detach();
            // Output names come from niri (display uuid = v5(output name)).
            let weak = shell.downgrade();
            cx.observe(&services.niri.state, move |_, cx| {
                if let Some(s) = weak.upgrade() {
                    surfaces::sync_displays(&s, cx);
                }
            })
            .detach();

            if let Some(server) = server {
                ipc::serve(server, shell.downgrade(), cx);
            }
            // The app owns the root entity for the whole run (windows/panels hold weak refs).
            cx.set_global(ShellGlobal(shell));
        });
    Ok(())
}

/// Strong handle to the root [`Shell`] entity, owned by the app.
pub struct ShellGlobal(pub Entity<Shell>);

impl gpui::Global for ShellGlobal {}

/// Copy every value from a service thread into `entity` and notify observers.
pub fn bridge<S: 'static>(rx: Receiver<S>, entity: Entity<S>, cx: &mut App) {
    cx.spawn(async move |cx| {
        while let Ok(state) = rx.recv().await {
            cx.update(|cx| {
                entity.update(cx, |s, cx| {
                    *s = state;
                    cx.notify();
                })
            });
        }
    })
    .detach();
}

/// `start()` a service and bridge its state into a new entity.
pub fn start_service<S: Default + 'static, H>(start: impl FnOnce() -> (H, Receiver<S>), cx: &mut App) -> Service<S, H> {
    let (handle, rx) = start();
    let state = cx.new(|_| S::default());
    bridge(rx, state.clone(), cx);
    Service { state, handle }
}

fn idle<S: Default + 'static, H>(handle: H, cx: &mut App) -> Service<S, H> {
    Service { state: cx.new(|_| S::default()), handle }
}

fn start_services(enabled: bool, cx: &mut App) -> Services {
    // niri always: the frame is useless without it (and it degrades to `connected: false`).
    let niri = start_service(rice_niri::start, cx);
    if !enabled {
        return Services {
            niri,
            sysinfo: idle(rice_svc_sysinfo::Handle::disconnected(), cx),
            audio: idle(rice_svc_audio::Handle::disconnected(), cx),
            apps: idle(rice_svc_apps::Handle::disconnected(), cx),
            notifications: idle(rice_svc_notifications::Handle::disconnected(), cx),
            logind: idle(rice_svc_logind::Handle::disconnected(), cx),
        };
    }
    Services {
        niri,
        sysinfo: start_service(rice_svc_sysinfo::start, cx),
        audio: start_service(rice_svc_audio::start, cx),
        apps: start_service(rice_svc_apps::start, cx),
        notifications: start_service(rice_svc_notifications::start, cx),
        logind: start_service(rice_svc_logind::start, cx),
    }
}
