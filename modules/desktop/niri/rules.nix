# Window rules, layer rules and compositor debug flags.
{ lib, cfg }:

let
  # Apps that draw their own header look wrong with a second strip from the compositor:
  # ashd.windowRules.noTitleBar lists their app-id regexes (empty by default).
  # `prefer-no-csd` (layout.nix) already makes most apps drop their own decorations. Lumen has
  # no strips: the rule does nothing there.
  noTitleBar = lib.optionalString (cfg.windowRules.noTitleBar != [ ]) ''
    window-rule {
    ${lib.concatMapStringsSep "\n" (re: "    match app-id=r#\"${re}\"#") cfg.windowRules.noTitleBar}
        title-bar false
    }
  '';

  # Chromium/Electron apps shrink their window when told a fractional scale below 1 (what
  # crisp zoom sends on a zoomed canvas); `rescale-on-canvas false` makes them keep the
  # output scale from the start. The regexes are compiled by the Rust `regex` crate, so a
  # leading `(?i)` is valid. One `match` per entry: several matches in a rule are OR-ed.
  noCanvasRescale = lib.optionalString (cfg.windowRules.noCanvasRescale != [ ]) ''
    // Crisp zoom: Chromium/Electron apps keep the output scale on a zoomed canvas.
    window-rule {
    ${lib.concatMapStringsSep "\n" (re: "    match app-id=r#\"${re}\"#") cfg.windowRules.noCanvasRescale}
        rescale-on-canvas false
    }
  '';

  static = ''
    // Electron/Chromium apps (Dolphin Anty and the like) restore a saved "maximized" state
    // and ask for it before their first frame. niri honours that as maximized-to-edges:
    // the whole non-exclusive zone without gaps and frame, so the window opens stretched
    // between the rail and the bar, in Ash over the strip header's room too. Every window opens at the layout's sizes
    // instead (default column width, or the client's own size on a canvas); maximizing
    // later still works.
    window-rule {
        open-maximized-to-edges false
    }

    // Picture-in-Picture (Firefox, Zen) floats instead of tiling.
    window-rule {
        match app-id=r#"^(firefox|zen|zen-twilight|zen-beta)$"# title="^Picture-in-Picture$"
        open-floating true
    }

    // ashd-fm in file-chooser mode (xdg-desktop-portal-termfilechooser -> ashd-fm --pick),
    // app-id set by ashd-fm itself (src/main.rs).
    window-rule {
        match app-id="^ashd-fm-picker$"
        open-floating true
    }

    // Portal / polkit / file dialogs.
    window-rule {
        match app-id=r#"^(xdg-desktop-portal(-gtk|-gnome)?|org\.freedesktop\.impl\.portal\.desktop\.[a-z]+)$"#
        match app-id=r#"^(polkit-gnome-authentication-agent-1|soteria)$"#
        match title=r#"^(Open Files?|Open Folder|Save File|Save As|Select (a )?File)$"#
        open-floating true
    }

    // The ashd scratchpad panel: a window dropped on it at the end of a move (Mod+drag,
    // title strip in Ash) is hidden to the scratchpad workspace (fork: `hide-dropped-windows`).
    layer-rule {
        match namespace="^ashd-scratchpad$"
        hide-dropped-windows true
    }

    debug {
        // Discord, Telegram and friends request focus with fresh xdg-activation tokens
        // whose serial is invalid; honour them so notification clicks focus.
        honor-xdg-activation-with-invalid-serial
    }
  '';
in
noTitleBar + noCanvasRescale + static
