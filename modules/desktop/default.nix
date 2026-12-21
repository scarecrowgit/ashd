# The ashd desktop: niri fork + custom Rust shell. Declares the `ashd.*` options
# that the host sets from hostVars; every other file in this directory reads them.
{ config, lib, pkgs, inputs, ... }:

let
  inherit (lib) mkOption mkEnableOption types;
in
{
  imports = [
    ./niri.nix
    ./shell.nix
    ./session.nix
    ./lock.nix
    ./portals.nix
    ./audio.nix
    ./env.nix
    ./theme.nix
    ./power.nix
  ];

  config = lib.mkIf config.ashd.enable {
    assertions = [{
      assertion = lib.all (id: lib.hasSuffix ".desktop" id) config.ashd.dock.pinned;
      message = "ashd.dock.pinned entries are desktop file ids and must end in .desktop: ${lib.concatStringsSep ", " config.ashd.dock.pinned}";
    }];
  };

  options.ashd = {
    enable = mkEnableOption "the ashd desktop (niri fork and ashd shell)";

    theme = mkOption {
      type = types.enum [ "ash" "ink" "midnight" "moss" "lumen" ];
      default = "ash";
      description = ''
        Colour theme; written to /etc/ashd/theme for `ashd theme apply`. Also the initial
        cursor theme (`ashd-<theme>`) unless `ashd.cursor.name` is set.
      '';
    };

    shell = {
      enable = mkEnableOption "the ashd shell (ashd-shell service, ashd CLI binds, lock screen)";

      reduceMotion = mkOption {
        type = types.bool;
        default = false;
        description = ''
          The shell's one motion switch (`reduceMotion` in /etc/ashd/shell.json): movement
          happens at once and only short fades remain. The compositor's own animations are
          not affected.
        '';
      };
    };

    package = mkOption {
      type = types.package;
      default = pkgs.ashd;
      defaultText = lib.literalExpression "pkgs.ashd";
      description = "The ashd workspace: bin/ashd, bin/ashd-shell, bin/ashd-lock.";
    };

    niriPackage = mkOption {
      type = types.package;
      default = inputs.niri.packages.${pkgs.stdenv.hostPlatform.system}.niri;
      defaultText = lib.literalExpression "inputs.niri.packages.\${system}.niri";
      description = "The niri fork.";
    };

    input = {
      xkb = {
        layout = mkOption {
          type = types.str;
          default = "us";
          description = "XKB layout(s), comma-separated.";
        };
        options = mkOption {
          type = types.str;
          default = "";
          description = "XKB options.";
        };
      };
      layoutSwitchKey = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "Ctrl+Space";
        description = ''
          niri key combination that cycles the XKB layouts (`switch-layout "next"`, also
          bound in the greeter and allowed on the lock screen). Prefer it to an XKB
          `grp:*_toggle` option: niri consumes its own binds, while with the XKB option the
          key still reaches the focused window, and Electron/xterm.js terminals turn
          Ctrl+Space into a NUL byte that ends up in sudo's password.
        '';
      };
      mouse = {
        accelProfile = mkOption {
          type = types.str;
          default = "flat";
          description = "libinput acceleration profile for mice.";
        };
        naturalScroll = mkOption {
          type = types.bool;
          default = false;
          description = "Natural scrolling for mice.";
        };
      };
      focusFollowsMouse = mkOption {
        type = types.bool;
        default = false;
        description = "Focus windows when the pointer hovers over them (only fully visible ones).";
      };
      swipeGestureBinds = mkOption {
        type = types.bool;
        default = false;
        description = ''
          Bind the fork's four-finger swipe triggers (TouchpadSwipe4Up/Down,
          TouchscreenSwipe4Up/Down) to the shell's overview. Only a niri that knows these
          triggers parses the binds, so a host turns this on when its niri input has them
          (see hosts/surface/desktop.nix). Without the binds such a niri opens its own overview.
        '';
      };
    };

    outputs = mkOption {
      type = types.attrsOf (types.submodule {
        options = {
          mode = mkOption {
            type = types.str;
            example = "1920x1080@180";
            description = "Mode string, WIDTHxHEIGHT[@REFRESH].";
          };
          scale = mkOption {
            type = types.nullOr types.float;
            default = null;
            description = "Output scale; null leaves niri's automatic choice.";
          };
        };
      });
      default = { };
      description = "Outputs by connector name.";
    };

    cursor = {
      name = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "Bibata-Modern-Ice";
        description = ''
          XCursor theme name. `null` (the default) follows the colour theme: the cursor is
          `ashd-<theme>` (`ashd-ash`, `ashd-ink`, ... from the ashd-cursors package), the
          initial one is `ashd.theme`'s, and `ashd theme set <name>` / the theme switcher
          change it together with the colours (niri's `cursor { xcursor-theme }` in the
          generated fragment, and the GTK `cursor-theme` setting of running apps).
          A name set here is used as it is and no theme switch touches it; install the
          package that provides it with `ashd.cursor.package`.
        '';
      };
      package = mkOption {
        type = types.package;
        default = pkgs.ashd-cursors;
        defaultText = lib.literalExpression "pkgs.ashd-cursors";
        description = "The package that provides the cursor theme (all five ashd-* themes by default).";
      };
      size = mkOption {
        type = types.int;
        default = 24;
        description = "XCursor size.";
      };
      resolvedName = mkOption {
        type = types.str;
        readOnly = true;
        internal = true;
        default = if config.ashd.cursor.name == null then "ashd-${config.ashd.theme}" else config.ashd.cursor.name;
        description = "The cursor theme the static configuration uses: `name`, or `ashd-<theme>` when `name` is null.";
      };
    };

    layout.topStrut = mkOption {
      type = types.numbers.nonnegative;
      default = 39;
      example = 0;
      description = ''
        Space (logical px) reserved at the top of the working area for the shell's strip
        header. Written as `struts { top }` in the static niri config, which is what applies
        until the first `ashd theme apply` has written the generated theme fragment. Once a
        fragment exists it decides the top strut: ashd-tokens' `niri_kdl` writes
        `struts { top }` for every theme (39 px for the header and the focus ring of the
        topmost windows under Ash and Lumen; the floating themes Ink, Midnight and Moss, which
        start the main area one gap below the screen edge, reserve 34 px plus two theme
        gaps so the header clears the work-area outline by one gap), and this option has no
        effect any more. Set it to 0 only
        without the shell.
      '';
    };

    scratchpad = {
      enable = mkOption {
        type = types.bool;
        default = true;
        description = ''
          Declare the hidden scratchpad workspace that `ashd scratch` and Super+H use.
          The fork's workspace indices count visible workspaces only, so it does not
          shift the Super+1..9 binds (`focus-workspace 1..9`).
        '';
      };
      name = mkOption {
        type = types.str;
        default = "scratch";
        description = "Name of the hidden workspace (`workspace \"name\" { hidden }`). The shell finds it by its hidden flag, not by name.";
      };
    };

    windowRules.noTitleBar = mkOption {
      type = types.listOf types.str;
      default = [ ];
      example = [ "^org\\.gnome\\.Nautilus$" "^com\\.mitchellh\\.ghostty$" ];
      description = ''
        app-id regexes of windows that get no compositor-drawn title strip, for apps with
        their own header bar (`window-rule { title-bar false }`). Empty: every window gets
        the strip. `prefer-no-csd` stays on, so most apps drop their own decorations.
      '';
    };

    windowRules.noCanvasRescale = mkOption {
      type = types.listOf types.str;
      default = [
        # Claude desktop reports com.anthropic.Claude (claude, claude-desktop in older builds).
        "(?i)^(com\\.anthropic\\.claude|claude|claude-desktop)$"
        "(?i)^(md\\.obsidian\\.obsidian|obsidian)$"
        "(?i)^(com\\.discordapp\\.discord|discord|vesktop)$"
        "(?i)^(com\\.spotify\\.client|spotify)$"
        # VS Code family.
        "(?i)^(code|code-oss|code-insiders|codium|vscodium|code-url-handler)$"
        # Chromium-family browsers.
        "(?i)^(org\\.chromium\\.chromium|chromium|chromium-browser|google-chrome(-stable|-beta|-unstable)?|brave-browser|microsoft-edge(-stable|-beta|-dev)?)$"
        # Electron apps installed on Ivant-main (hosts/Ivant-main/packages.nix). Their window
        # classes: Mattermost, Morgen, github-desktop, LM-Studio, Multica, learnharness,
        # dolphin_anty and adspower_global (the .desktop StartupWMClass / Electron app name).
        "(?i)^(mattermost|morgen|github-desktop|lm-studio|multica|learnharness|dolphin[_-]anty|adspower[_-]global)$"
        # Octo Browser (Chromium-based; the id of its profile windows is not verified).
        "(?i)^octo[_-]?browser$"
      ];
      example = [ "(?i)^(obsidian|code)$" ];
      description = ''
        app-id regexes of windows that keep the output scale on a zoomed canvas
        (`window-rule { rescale-on-canvas false }`). On a canvas the fork otherwise tells
        every window to render at `output scale x zoom`, once the zoom has been at rest for
        120 ms, so that text is drawn natively and sharp (`rescale-clients` in `modules/desktop/niri/layout.nix`).
        Chromium and Electron apps answer a fractional scale below 1 by shrinking their own
        window for a frame or two, until the compositor notices and gives up on them. The
        entries here are those apps (Claude desktop, Obsidian, Discord, Spotify, VS Code,
        Chromium-family browsers and the other Electron apps of this machine): they are
        opted out up front, keep the output scale and are drawn through a sharp resampling
        kernel instead (a little softer when zoomed). Firefox/Zen, kitty and GTK4 apps follow
        the scale correctly and do not belong here. The app-ids are regexes of the Rust
        `regex` crate, so `(?i)` makes one case-insensitive. Remove an entry to let that app
        try native rendering; if its window then shrinks for a moment while zooming, put it back
        (the compositor also notices a window that resizes itself right after a scale
        change, logs a warning and keeps the output scale for it from then on).
      '';
    };

    fm.enable = mkOption {
      type = types.bool;
      default = true;
      description = "Install ashd-fm (pkgs.fm) and register it as folder handler and FileManager1 service. Turn off if packages/fm does not build.";
    };

    dock = {
      pinned = mkOption {
        type = types.listOf types.str;
        default = [ ];
        example = [ "obsidian.desktop" "thunderbird.desktop" ];
        description = ''
          Desktop file ids pinned to the dock after the terminal, browser and file manager
          (those three always come first, derived from `ashd.apps`). Written to
          /etc/ashd/shell.json.

          This list is the default, not a lock: right-click an app in the dock to pin or
          unpin it, or run `ashd dock pin|unpin <app>`. The first such change copies this
          list to ~/.local/state/ashd/dock.json and from then on that file decides what is
          pinned (a later change of this option no longer shows until `ashd dock reset`
          deletes the file).
        '';
      };
    };

    apps = {
      terminal = mkOption {
        type = types.str;
        default = "kitty";
        description = "Terminal command (Super+Return); `<command>.desktop` is its dock entry.";
      };
      browser = mkOption {
        type = types.str;
        default = "zen-twilight";
        description = "Browser command (Super+B); `<command>.desktop` is its dock entry.";
      };
      fileManager = mkOption {
        type = types.str;
        default = "ashd-fm";
        description = "File manager command (Super+E); `<command>.desktop` is its dock entry.";
      };
    };
  };
}
