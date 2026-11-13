{ config, lib, pkgs, inputs, ... }:

let
  cfg = config.desktop.niri;
  inirPkg = config.programs.inir.package;
  runtime = "${inirPkg}/share/quickshell/inir";
  pyEnv = pkgs.python3.withPackages (ps: with ps; [
    materialyoucolor
    pillow
    numpy
    opencv4
    click
    loguru
    tqdm
    psutil
    pygobject3
    pycairo
    websockets
    ytmusicapi
    yt-dlp
    secretstorage
  ]);
  runtimeDeps = inirPkg.passthru.runtimeDependencies or [ ];
  runtimePath = lib.makeBinPath runtimeDeps;
  # iNiR's SDDM login theme; iNiR normally rewrites theme.conf in place on
  # wallpaper change, which the store can't do, so colors are baked in via
  # theme.conf.user (SDDM reads it on top of theme.conf).
  greeterTheme = pkgs.runCommand "sddm-theme-ii-pixel" { nativeBuildInputs = [ pkgs.imagemagick ]; } ''
    dir=$out/share/sddm/themes/ii-pixel
    mkdir -p $out/share/sddm/themes
    cp -r ${inputs.inir}/dots/sddm/pixel $dir
    chmod -R u+w $dir
    mkdir -p $dir/assets
    magick -size 1920x1080 xc:'${cfg.greeter.colors.backgroundColor}' $dir/assets/background.png
    cat > $dir/theme.conf.user <<'EOF'
    [General]
    ${lib.concatStringsSep "\n" (lib.mapAttrsToList (k: v: "${k}=${v}") cfg.greeter.colors)}
    EOF
  '';
  settingsFile = pkgs.writeText "inir-settings.json" (builtins.toJSON cfg.shellSettings);
  accelSpeed = toString cfg.mouse.accelSpeed;
  renderedAccelSpeed = if lib.hasInfix "." accelSpeed then accelSpeed else "${accelSpeed}.0";
in
{
  imports = [ inputs.inir.nixosModules.inir ];

  options.desktop.niri = {
    enable = lib.mkEnableOption "Niri + iNiR Wayland session";

    xkb.layout = lib.mkOption {
      type = lib.types.str;
      default = "us";
      description = "XKB keyboard layout(s), comma-separated for multiple layouts.";
    };

    xkb.variant = lib.mkOption {
      type = lib.types.str;
      default = "";
      description = "XKB keyboard variant(s), comma-separated for multiple layouts.";
    };

    xkb.options = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = "XKB keyboard options.";
    };

    mouse.accelProfile = lib.mkOption {
      type = lib.types.enum [ "flat" "adaptive" ];
      default = "flat";
      description = "Mouse acceleration profile.";
    };

    mouse.accelSpeed = lib.mkOption {
      type = lib.types.float;
      default = 0.0;
      description = "Mouse acceleration speed.";
    };

    mouse.naturalScroll = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Enable natural mouse scrolling.";
    };

    focusFollowsMouse.enable = lib.mkEnableOption "focusing windows when the mouse hovers over them";

    focusFollowsMouse.maxScrollAmount = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = "0%";
      description = ''
        Only focus a hovered window if that scrolls the view by at most this
        much of the screen. "0%" focuses fully visible windows only; null
        allows any scroll.
      '';
    };

    disablePowerKeyHandling = lib.mkEnableOption ''
      leaving the power button to logind (HandlePowerKey) instead of niri,
      which otherwise grabs it and always requests suspend
    '';

    outputs.connectors = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      description = "Output connector names to configure.";
    };

    outputs.mode = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = "Output mode string like 1920x1080; niri picks the highest refresh rate.";
    };

    cursor.name = lib.mkOption {
      type = lib.types.str;
      default = "Bibata-Modern-Ice";
      description = "XCursor theme name.";
    };

    cursor.size = lib.mkOption {
      type = lib.types.int;
      default = 24;
      description = "XCursor theme size.";
    };

    cursor.package = lib.mkOption {
      type = lib.types.package;
      default = pkgs.bibata-cursors;
      description = "Package providing the XCursor theme.";
    };

    greeter.enable = lib.mkEnableOption "SDDM with iNiR's ii-pixel login screen, starting the niri session";

    greeter.colors = lib.mkOption {
      type = lib.types.attrsOf lib.types.str;
      # material-black, as iNiR's sync-pixel-sddm.py derives it
      default = {
        primaryColor = "#a0a0a0";
        onPrimaryColor = "#000000";
        surfaceColor = "#000000";
        surfaceContainerColor = "#0d0d0d";
        onSurfaceColor = "#E0E0E0";
        onSurfaceVariantColor = "#878787";
        backgroundColor = "#000000";
        errorColor = "#ba7b86";
      };
      description = "ii-pixel theme.conf colors; backgroundColor also fills the background image.";
    };

    autoStartOnTty1 = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Exec niri-session from a zsh login shell on tty1.";
    };

    extraPackages = lib.mkOption {
      type = lib.types.listOf lib.types.package;
      default = [ ];
      description = "Extra packages installed for the Niri desktop stack.";
    };

    shellSettings = lib.mkOption {
      type = lib.types.attrs;
      default = { };
      example = { appearance.theme = "material-black"; };
      description = ''
        iNiR settings deep-merged into ~/.config/illogical-impulse/config.json on
        activation. iNiR rewrites that file itself, so it stays mutable; keys set
        here win over changes made in the settings UI after the next rebuild.
      '';
    };

    extraConfig = lib.mkOption {
      type = lib.types.lines;
      default = "";
      description = "Additional Niri KDL appended to /etc/niri/nixos.kdl.";
    };
  };

  config = lib.mkIf cfg.enable {
    programs.niri.enable = true;
    programs.inir = {
      enable = true;
      extraPackages = [ config.programs.niri.package ];
    };

    systemd.user.services.inir.environment = {
      INIR_VENV = "${pyEnv}";
      ILLOGICAL_IMPULSE_VIRTUAL_ENV = "${pyEnv}";
    };

    environment.systemPackages = [
      pkgs.xwayland-satellite
      pkgs.wl-clipboard
      pkgs.cliphist
      pkgs.adw-gtk3
      cfg.cursor.package
    ] ++ lib.optional cfg.greeter.enable greeterTheme ++ cfg.extraPackages;

    environment.etc."niri/nixos.kdl".text = ''
      // Generated by NixOS (modules/desktop/niri-inir.nix). Do not edit.
      input {
          keyboard {
              xkb {
                  layout "${cfg.xkb.layout}"
      ${lib.optionalString (cfg.xkb.variant != "") ''            variant "${cfg.xkb.variant}"''}
      ${lib.optionalString (cfg.xkb.options != null) ''            options "${cfg.xkb.options}"''}
              }
          }
          mouse {
              accel-profile "${cfg.mouse.accelProfile}"
              accel-speed ${renderedAccelSpeed}
      ${lib.optionalString cfg.mouse.naturalScroll "        natural-scroll"}
                  }
      ${lib.optionalString cfg.focusFollowsMouse.enable "    focus-follows-mouse${lib.optionalString (cfg.focusFollowsMouse.maxScrollAmount != null) " max-scroll-amount=\"${cfg.focusFollowsMouse.maxScrollAmount}\""}"}
      ${lib.optionalString cfg.disablePowerKeyHandling "    disable-power-key-handling"}
      }
      ${lib.optionalString (cfg.outputs.mode != null) (lib.concatMapStrings (connector: ''
      output "${connector}" { mode "${cfg.outputs.mode}"; }
      '') cfg.outputs.connectors)}
      cursor {
          xcursor-theme "${cfg.cursor.name}"
          xcursor-size ${toString cfg.cursor.size}
      }
      environment {
          INIR_VENV "${pyEnv}"
          ILLOGICAL_IMPULSE_VIRTUAL_ENV "${pyEnv}"
      }
      spawn-at-startup "${pkgs.bash}/bin/bash" "-c" "export PATH=${runtimePath}:$PATH; exec ${pkgs.wl-clipboard}/bin/wl-paste --no-newline --type text --watch ${pyEnv}/bin/python3 ${runtime}/scripts/clipboard-store.py"
      spawn-at-startup "${pkgs.bash}/bin/bash" "-c" "export PATH=${runtimePath}:$PATH; exec ${pkgs.wl-clipboard}/bin/wl-paste --type image --watch ${pkgs.bash}/bin/bash ${runtime}/scripts/clipboard-image-store.sh"
      binds {
          Super+E { spawn "~/.local/bin/fm"; }
          // iNiR binds Mod+T (terminal); niri keys Mod+T and Super+T apart
          Mod+T { spawn "zen-twilight"; }
          // mic mute for keyboards without XF86AudioMicMute; iNiR shows the OSD
          Mod+Alt+M allow-when-locked=true { spawn "inir" "audio" "micMute"; }
      }
      ${cfg.extraConfig}
    '';

    # `inir run --session` swaps its PATH for the systemd user manager's (the
    # login PATH), dropping the wrapper's runtime deps, so unwrapped helpers
    # (settings window, wallpaper picker, icon theme, calculator) can't find
    # qs/jq/gsettings/qalc/... Append them to the login PATH, after everything
    # else so installed packages keep priority.
    environment.extraInit = ''
      export PATH="$PATH:${runtimePath}"
    '';

    services.displayManager = lib.mkIf cfg.greeter.enable {
      defaultSession = "niri";
      sddm = {
        enable = true;
        package = pkgs.kdePackages.sddm;
        wayland.enable = true;
        theme = "ii-pixel";
        extraPackages = [ pkgs.kdePackages.qt5compat ];
      };
    };

    home-manager.sharedModules = [
      ({ lib, ... }: {
        home.activation.seedNiriConfig = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
          dir="$HOME/.config/niri"
          if [ ! -e "$dir/config.kdl" ]; then
            run ${pkgs.coreutils}/bin/mkdir -p "$dir"
            run ${pkgs.coreutils}/bin/cp -r --no-preserve=mode,ownership ${runtime}/defaults/niri/. "$dir/"
            run ${pkgs.gnused}/bin/sed -i -e '/polkit/d' -e '/clipboard/d' "$dir/config.d/50-startup.kdl"
          fi
          if ! ${pkgs.gnugrep}/bin/grep -qxF 'include "/etc/niri/nixos.kdl"' "$dir/config.kdl"; then
            run ${pkgs.runtimeShell} -c 'printf "\n// Managed by nix-new: host overrides\ninclude \"/etc/niri/nixos.kdl\"\n" >> "$1"' _ "$dir/config.kdl"
          fi
        '';
        home.activation.inirShellSettings = lib.mkIf (cfg.shellSettings != { })
          (lib.hm.dag.entryAfter [ "writeBoundary" ] ''
            conf="$HOME/.config/illogical-impulse/config.json"
            if [ ! -s "$conf" ]; then
              run ${pkgs.coreutils}/bin/mkdir -p "$(dirname "$conf")"
              run ${pkgs.coreutils}/bin/install -m 644 ${runtime}/defaults/config.json "$conf"
            fi
            run ${pkgs.runtimeShell} -c '${pkgs.jq}/bin/jq --slurpfile nix "$2" ". * \$nix[0]" "$1" > "$1.tmp" && ${pkgs.coreutils}/bin/mv "$1.tmp" "$1"' _ "$conf" ${settingsFile}
          '');
        programs.zsh.profileExtra = lib.mkIf cfg.autoStartOnTty1 ''
          if [ -z "$WAYLAND_DISPLAY" ] && [ -z "$DISPLAY" ] && [ "$XDG_VTNR" = 1 ]; then
            # -l: we're already the login shell; without it niri-session re-execs
            # one, which re-reads this profile and loops forever
            exec niri-session -l
          fi
        '';
      })
    ];

    home-manager.backupFileExtension = lib.mkDefault "hm-bak";
  };
}
