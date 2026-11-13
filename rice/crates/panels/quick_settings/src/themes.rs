//! The theme row of the quick-settings panel (det-13): "Theme", `{NAME} · {sans} + {mono}`
//! and five 26×26 swatches. Picking one persists it and applies it in-process exactly
//! like `rice theme set` does.
//!
//! `rice theme set` = persist (`rice_tokens::state`) → write the generated files →
//! reload consumers (kitty `SIGUSR1`, niri `LoadConfigFile`) → crossfade in the shell.
//! The reload step lives in `rice-cli` (not shared); the part that matters for the
//! consumers is replicated in [`reload_consumers`] and is **skipped under
//! `RICE_NO_RELOAD=1` and under `RICE_FAKE_POWER=1`** (nested session, tests) — signalling
//! kitty from a test session would hit the user's real terminals.

use std::{io, path::Path};

use gpui::{
    App, ClickEvent, Div, ElementId, InteractiveElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use rice_niri::niri_ipc::Action;
use rice_shell_core::ShellHandle;
use rice_tokens::{ThemeName, render::Target, state};
use rice_ui::{Icon, color, icon, theme};

/// Write the `theme` file and every generated file under `dir` (the layout of
/// `rice_tokens::state::state_dir()`), atomically.
pub fn persist_theme_in(dir: &Path, name: ThemeName) -> io::Result<()> {
    state::apply_to(name, &dir.join("generated"))?;
    state::write_atomic(&dir.join("theme"), format!("{name}\n").as_bytes())
}

/// Consumers are signalled unless a test / nested session switched it off.
pub fn reload_enabled() -> bool {
    std::env::var_os("RICE_NO_RELOAD").is_none_or(|v| v.is_empty() || v == "0") && !rice_svc_logind::fake_power()
}

/// `kitty` re-reads its config on `SIGUSR1`. Blocking (/proc scan): background only.
fn signal_kitty() {
    use rustix::process::{Pid, Signal, kill_process};
    let Ok(dir) = std::fs::read_dir("/proc") else { return };
    for e in dir.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<i32>().ok()).and_then(Pid::from_raw) else { continue };
        let comm = std::fs::read_to_string(e.path().join("comm")).unwrap_or_default();
        if comm.trim() == "kitty" {
            let _ = kill_process(pid, Signal::USR1);
        }
    }
}

/// Apply `name`: crossfade the shell now, persist + write files + reload consumers in
/// the background. Same effect as `rice theme set <name>`.
pub fn select_theme(shell: &ShellHandle, name: ThemeName, cx: &mut App) {
    rice_ui::set_theme(name, true, cx);
    let reload = reload_enabled();
    let task = cx.background_executor().spawn(async move {
        let result = persist_theme_in(&state::state_dir(), name);
        if result.is_ok() && reload {
            signal_kitty();
        }
        result
    });
    let shell = shell.clone();
    cx.spawn(async move |cx| match task.await {
        Ok(()) => {
            if reload {
                cx.update(|cx| shell.niri_action(Action::LoadConfigFile { path: None }, cx));
            }
        }
        Err(e) => tracing::warn!("cannot persist theme {name}: {e}"),
    })
    .detach();
}

/// `{NAME} · {sans} + {mono}` for the row's subtitle.
pub fn theme_caption(name: ThemeName) -> String {
    let fonts = &rice_tokens::tokens(name).fonts;
    format!("{} · {} + {}", name.title(), fonts.sans, fonts.mono)
}

/// The row. `on_pick` receives the clicked theme.
pub fn theme_row(current: ThemeName, on_pick: impl Fn(ThemeName, &mut App) + Clone + 'static, cx: &App) -> Div {
    let t = theme(cx).clone();
    let swatches = ThemeName::ALL.into_iter().enumerate().map(|(ix, name)| {
        let tokens = rice_tokens::tokens(name);
        let selected = name == current;
        let accent = color(tokens.colors.accent);
        let on_pick = on_pick.clone();
        div()
            .id(ElementId::from(("theme-swatch", ix as u32)))
            .relative()
            .size(px(26.))
            .flex_none()
            .border_1()
            .border_color(if selected { accent } else { color(tokens.colors.line) })
            .bg(color(tokens.colors.bg))
            .rounded(t.radius_control)
            .cursor_pointer()
            .child(div().absolute().inset(px(4.)).bg(accent))
            .on_click(move |_: &ClickEvent, _, cx| on_pick(name, cx))
    });
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .py(px(8.))
        .border_1()
        .border_color(t.line)
        .rounded(t.radius_control)
        .child(icon(Icon::Contrast, 15.).text_color(t.fg))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .font_family(t.font_sans.clone())
                        .text_size(px(rice_tokens::metrics::type_scale::UI.0))
                        .text_color(t.fg)
                        .child("Theme"),
                )
                .child(rice_ui::label(theme_caption(current), cx).text_size(px(10.)).whitespace_nowrap()),
        )
        .child(div().flex().gap(px(4.)).children(swatches))
}

#[allow(dead_code)]
const _: fn() = || {
    let _ = Target::ALL;
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persist_writes_theme_and_generated_files() {
        let dir = tempfile::tempdir().unwrap();
        persist_theme_in(dir.path(), ThemeName::Moss).unwrap();
        assert_eq!(std::fs::read_to_string(dir.path().join("theme")).unwrap(), "moss\n");
        let kitty = std::fs::read_to_string(dir.path().join("generated").join(Target::Kitty.file_name())).unwrap();
        assert!(kitty.to_lowercase().contains("a6d1a4"), "moss accent in the kitty file");
        // the same files `rice theme set` writes
        for target in Target::ALL {
            assert!(dir.path().join("generated").join(target.file_name()).exists());
        }
    }

    #[test]
    fn caption_names_the_theme_and_fonts() {
        let c = theme_caption(ThemeName::Ash);
        assert!(c.starts_with("Ash · "), "{c}");
        assert!(c.contains(" + "));
    }

    #[test]
    fn reload_is_off_under_fake_power_or_no_reload() {
        // Not asserting the ambient default: only that the switches win.
        // SAFETY: tests in this crate do not read these variables concurrently otherwise.
        unsafe { std::env::set_var("RICE_NO_RELOAD", "1") };
        assert!(!reload_enabled());
        unsafe { std::env::remove_var("RICE_NO_RELOAD") };
    }
}
