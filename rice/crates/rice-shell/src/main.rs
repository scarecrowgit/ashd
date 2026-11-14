//! `rice-shell`: registers every panel crate and runs the shell. Wiring only — no
//! logic belongs here (ARCHITECTURE.md). Adding a panel = one `register` line.

use clap::Parser;
use rice_shell_core::ShellOptions;
use rice_tokens::ThemeName;

#[derive(Parser)]
#[command(name = "rice-shell", version, about = "rice desktop shell (layer-shell surfaces on niri)")]
struct Args {
    /// Theme at startup (default: the persisted one, see `rice theme get`).
    #[arg(long)]
    theme: Option<ThemeName>,
    /// IPC socket (default: $XDG_RUNTIME_DIR/rice/shell.sock, or $RICE_SOCKET).
    #[arg(long, env = "RICE_SOCKET")]
    socket: Option<std::path::PathBuf>,
    /// Do not start D-Bus / pulse / sysinfo services (screenshots, tests).
    #[arg(long)]
    no_services: bool,
    /// Show the scratchpad at startup (hidden by default in M1; `rice scratch toggle`).
    #[arg(long, conflicts_with = "no_scratchpad")]
    scratchpad: bool,
    /// Start with the scratchpad hidden (the default; kept for scripts).
    #[arg(long, hide = true)]
    no_scratchpad: bool,
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,naga=warn,wgpu=warn".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse();
    let options = ShellOptions {
        theme: args.theme,
        socket: args.socket,
        ipc: true,
        services: !args.no_services,
        scratch_visible: args.scratchpad && !args.no_scratchpad,
    };
    rice_shell_core::run(options, |reg| {
        // frame (per display)
        reg.register::<rice_panel_rail::RailPanel>()
            .register::<rice_panel_bar::BarPanel>()
            .register::<rice_panel_dock::DockPanel>()
            .register::<rice_panel_bar::BarEndPanel>()
            .register::<rice_panel_scratchpad::ScratchpadPanel>()
            // passive overlay (per display)
            .register::<rice_panel_rail::RailFlyoutPanel>()
            .register::<rice_panel_toasts::ToastsPanel>()
            .register::<rice_panel_osd::OsdPanel>()
            .register::<rice_panel_strip_header::StripHeaderPanel>()
            .register::<rice_panel_canvas_hud::CanvasHudPanel>()
            .register::<rice_panel_minimap::MinimapPanel>()
            .register::<rice_panel_screenshot::ScreenshotHudPanel>()
            // modal overlay (singletons)
            .register::<rice_panel_launcher::LauncherPanel>()
            .register::<rice_panel_quick_settings::QuickSettingsPanel>()
            .register::<rice_panel_session::SessionPanel>()
            .register::<rice_panel_calendar::CalendarPanel>()
            .register::<rice_panel_media::MediaPanel>()
            .register::<rice_panel_clipboard::ClipboardPanel>()
            .register::<rice_panel_cheatsheet::CheatsheetPanel>()
            .register::<rice_panel_notification_center::NotificationCenterPanel>()
            .register::<rice_panel_screenshot::ScreenshotPanel>()
            .register::<rice_panel_polkit_dialog::PolkitDialogPanel>()
            .register::<rice_panel_battery::BatteryPanel>()
            .register::<rice_panel_theme_switcher::ThemeSwitcherPanel>()
            .register::<rice_panel_rail::RailRenamePanel>()
            .register::<rice_panel_bar::TrayMenuPanel>()
            .register::<rice_panel_bar::TrayOverflowPanel>()
            .register::<rice_panel_bar::TrayTooltipPanel>();
    })
}
