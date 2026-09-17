{ config, lib, pkgs, ... }:

let
  cfg = config.desktop.vxwm;
in
{
  options.desktop.vxwm = {
    enable = lib.mkEnableOption "vxwm startx session";

    package = lib.mkOption {
      type = lib.types.package;
      default = pkgs.callPackage ../../packages/vxwm { };
      description = "vxwm package to launch for this host.";
    };

    compositorPackage = lib.mkOption {
      type = lib.types.package;
      default = pkgs.picom;
      description = "Compositor package started from xinitrc.";
    };

    videoDrivers = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      description = "Video drivers for the vxwm host.";
    };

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
      description = "XKB keyboard options (e.g. layout switching keybind).";
    };

    extraPackages = lib.mkOption {
      type = lib.types.listOf lib.types.package;
      default = [ ];
      description = "Extra packages installed for the vxwm desktop stack.";
    };

    extraSessionCommands = lib.mkOption {
      type = lib.types.lines;
      default = "";
      description = "Additional shell commands inserted into the host xinitrc before vxwm starts.";
    };
  };

  config = lib.mkIf cfg.enable {
    services.xserver.enable = true;
    services.xserver.displayManager.startx.enable = true;
    services.xserver.displayManager.lightdm.enable = lib.mkForce false;
    services.displayManager.sddm.enable = lib.mkForce false;
    services.xserver.videoDrivers = cfg.videoDrivers;
    services.xserver.xkb.layout = cfg.xkb.layout;
    services.xserver.xkb.variant = cfg.xkb.variant;
    services.xserver.xkb.options = cfg.xkb.options;

    systemd.defaultUnit = lib.mkForce "multi-user.target";

    # Wire portal packages into the DBus session and XDG_DATA_DIRS so flameshot
    # (and other portal clients) can discover the GTK backend. The daemons still
    # need to be launched in the session (see xinitrc below) because startx has
    # no systemd-logind user session to autostart the portal user services.
    xdg.portal = {
      enable = true;
      config.common.default = "*";
      extraPortals = [ pkgs.xdg-desktop-portal-gtk ];
    };
    environment.systemPackages = with pkgs; [
      alacritty
      dbus
      dmenu
      cfg.compositorPackage
      cfg.package
      xinit
      xsetroot
      xterm
    ] ++ cfg.extraPackages;

    environment.etc."X11/xinit/xinitrc" = {
      mode = "0555";
      text = ''
        #!${pkgs.runtimeShell}
        exec ${pkgs.dbus}/bin/dbus-run-session ${pkgs.runtimeShell} <<'EOF'
        ${pkgs.xsetroot}/bin/xsetroot -cursor_name left_ptr
        ${cfg.compositorPackage}/bin/${cfg.compositorPackage.meta.mainProgram or cfg.compositorPackage.pname} &

        # XDG desktop portal + GTK backend. Must run inside this DBus session so
        # screenshotters (flameshot) can reach org.freedesktop.portal.*
        ${pkgs.xdg-desktop-portal}/libexec/xdg-desktop-portal &
        sleep 1
        ${pkgs.xdg-desktop-portal-gtk}/libexec/xdg-desktop-portal-gtk &

        ${cfg.extraSessionCommands}
        exec ${cfg.package}/bin/${cfg.package.meta.mainProgram or cfg.package.pname}
        EOF
      '';
    };
  };
}
