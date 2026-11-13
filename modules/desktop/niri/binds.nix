# The keybind table as data. One list drives three outputs:
#   kdl   -> the `binds { }` block of /etc/niri/config.kdl
#   json  -> /etc/rice/keybinds.json (the shell's cheatsheet)
#   list  -> docs/KEYBINDS.md is written by hand from the same table
#
# Mod is Super on a TTY session (Alt when niri runs nested).
# niri's built-in recent-windows binds (Alt/Super + Tab and grave, Shift reverses) are
# intentionally not repeated here, and pointer drags (Mod+LMB move, Mod+RMB resize)
# are built into niri.
{ lib, cfg }:

let
  q = s: ''"${s}"'';
  shellOn = cfg.shell.enable;
  apps = cfg.apps;

  # Action constructors; each yields the KDL action text.
  spawn = args: "spawn ${lib.concatMapStringsSep " " q args}";
  rice = args: spawn ([ "rice" ] ++ args);
  # Run `shell` when the rice shell is enabled, `fallback` otherwise (null = omit bind).
  ifShell = shell: fallback: if shellOn then shell else fallback;

  b = group: keys: title: action: { inherit group keys title action; };
  # Same, allowed while the session is locked.
  bl = group: keys: title: action: (b group keys title action) // { allowWhenLocked = true; };

  workspaceNums = lib.genList (i: i + 1) 9;

  entries = lib.filter (e: e.action != null) (
    [
      # ---- apps and shell ----
      (b "Apps" "Mod+Space" "Launcher" (ifShell (rice [ "launcher" ]) null))
      (b "Apps" "Mod+Ctrl+Space" "Emoji picker" (ifShell (rice [ "launcher" "--mode" "emoji" ]) null))
      (b "Apps" "Mod+Return" "Terminal" (spawn [ apps.terminal ]))
      (b "Apps" "Mod+E" "File manager" (spawn [ apps.fileManager ]))
      (b "Apps" "Mod+B" "Browser" (spawn [ apps.browser ]))

      # ---- windows ----
      (b "Windows" "Mod+Q" "Quit app" (ifShell (rice [ "app" "quit" ]) "close-window"))
      (b "Windows" "Mod+W" "Close window" "close-window")
      (b "Windows" "Mod+H" "Hide to scratchpad" (ifShell (rice [ "scratch" "hide" ]) null))
      (b "Windows" "Mod+M" "Hide to scratchpad" (ifShell (rice [ "scratch" "hide" ]) null))
      (b "Windows" "Mod+Shift+H" "Show scratchpad" (ifShell (rice [ "scratch" "show" ]) null))
      (b "Windows" "Mod+Escape" "Overview" "toggle-overview")

      # ---- focus ----
      (b "Focus" "Mod+Left" "Focus column left" "focus-column-left")
      (b "Focus" "Mod+Right" "Focus column right" "focus-column-right")
      (b "Focus" "Mod+Up" "Focus window up" "focus-window-up")
      (b "Focus" "Mod+Down" "Focus window down" "focus-window-down")

      # ---- move ----
      (b "Move" "Mod+Shift+Left" "Move column left" "move-column-left")
      (b "Move" "Mod+Shift+Right" "Move column right" "move-column-right")
      (b "Move" "Mod+Shift+Up" "Move window up" "move-window-up")
      (b "Move" "Mod+Shift+Down" "Move window down" "move-window-down")

      # ---- workspaces ----
      (b "Workspaces" "Mod+Ctrl+Up" "Workspace up" "focus-workspace-up")
      (b "Workspaces" "Mod+Ctrl+Down" "Workspace down" "focus-workspace-down")
      (b "Workspaces" "Mod+Ctrl+Shift+Up" "Move column to workspace up" "move-column-to-workspace-up")
      (b "Workspaces" "Mod+Ctrl+Shift+Down" "Move column to workspace down" "move-column-to-workspace-down")
    ]
    ++ map (n: b "Workspaces" "Mod+${toString n}" "Workspace ${toString n}" "focus-workspace ${toString n}") workspaceNums
    ++ map (n: b "Workspaces" "Mod+Ctrl+${toString n}" "Move column to workspace ${toString n}" "move-column-to-workspace ${toString n}") workspaceNums
    ++ [
      # ---- layout ----
      (b "Layout" "Mod+R" "Cycle column width" "switch-preset-column-width")
      (b "Layout" "Mod+F" "Maximize column" "maximize-column")
      (b "Layout" "Mod+Ctrl+F" "Fullscreen" "fullscreen-window")
      (b "Layout" "Mod+BracketLeft" "Consume or expel left" "consume-or-expel-window-left")
      (b "Layout" "Mod+BracketRight" "Consume or expel right" "consume-or-expel-window-right")
      (b "Layout" "Mod+C" "Center column" "center-column")
      (b "Layout" "Mod+Minus" "Narrower column" ''set-column-width "-10%"'')
      (b "Layout" "Mod+Equal" "Wider column" ''set-column-width "+10%"'')

      # ---- screenshots ----
      (b "Screenshots" "Mod+Shift+3" "Screenshot screen" "screenshot-screen")
      (b "Screenshots" "Mod+Shift+4" "Screenshot region" "screenshot")
      (b "Screenshots" "Mod+Shift+5" "Screenshot window" "screenshot-window")

      # ---- session and shell panels ----
      (b "Session" "Mod+Ctrl+Q" "Lock screen" (ifShell (rice [ "lock" ]) null))
      (b "Session" "Mod+Alt+Escape" "Session menu" (ifShell (rice [ "session" ]) null))
      (b "Session" "Mod+N" "Notifications" (ifShell (rice [ "notifications" ]) null))
      (b "Session" "Mod+Shift+V" "Clipboard history" (ifShell (rice [ "clipboard" ]) null))
      (b "Session" "Mod+Comma" "Quick settings" (ifShell (rice [ "quick-settings" ]) null))
      (b "Session" "Mod+Slash" "Keybind cheatsheet" (ifShell (rice [ "cheatsheet" ]) "show-hotkey-overlay"))

      # ---- media and brightness keys ----
      (bl "Media" "XF86AudioRaiseVolume" "Volume up"
        (ifShell (rice [ "osd" "volume" "+5" ]) (spawn [ "wpctl" "set-volume" "-l" "1" "@DEFAULT_AUDIO_SINK@" "5%+" ])))
      (bl "Media" "XF86AudioLowerVolume" "Volume down"
        (ifShell (rice [ "osd" "volume" "-5" ]) (spawn [ "wpctl" "set-volume" "@DEFAULT_AUDIO_SINK@" "5%-" ])))
      (bl "Media" "XF86AudioMute" "Mute"
        (ifShell (rice [ "osd" "volume" "mute" ]) (spawn [ "wpctl" "set-mute" "@DEFAULT_AUDIO_SINK@" "toggle" ])))
      (bl "Media" "XF86AudioMicMute" "Mute microphone"
        (ifShell (rice [ "osd" "mic-mute" ]) (spawn [ "wpctl" "set-mute" "@DEFAULT_AUDIO_SOURCE@" "toggle" ])))
      (bl "Media" "XF86MonBrightnessUp" "Brightness up" (ifShell (rice [ "osd" "brightness" "+5" ]) null))
      (bl "Media" "XF86MonBrightnessDown" "Brightness down" (ifShell (rice [ "osd" "brightness" "-5" ]) null))
    ]
  );

  renderBind = e:
    "${e.keys}"
    + " hotkey-overlay-title=${q e.title}"
    + lib.optionalString (e.allowWhenLocked or false) " allow-when-locked=true"
    + " { ${e.action}; }";

  display = keys: lib.replaceStrings [ "Mod+" ] [ "Super+" ] keys;
in
{
  inherit entries;

  kdl = ''
    binds {
    ${lib.concatMapStringsSep "\n" (e: "    " + renderBind e) entries}
    }
  '';

  json = builtins.toJSON (map
    (e: {
      keys = display e.keys;
      niri = e.keys;
      inherit (e) title group action;
    })
    entries);
}
