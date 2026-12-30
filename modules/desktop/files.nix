# Files: the ashd-fm file manager (packages/fm, attribute pkgs.fm) as folder handler and
# org.freedesktop.FileManager1 service, plus the gvfs/tumbler/xarchiver plumbing; also the
# ashd-am activity monitor (packages/am, pkgs.am).
# The termfilechooser file-dialog wiring is in ./portals.nix.
{ config, lib, pkgs, ... }:

let
  cfg = config.ashd;
in
{
  config = lib.mkMerge [
    (lib.mkIf cfg.enable {
      services.gvfs.enable = true; # mounts, trash, MTP
      services.tumbler.enable = true; # thumbnails
      environment.systemPackages = [ pkgs.xarchiver ]; # archive extraction helper
    })

    # ashd-am, the activity monitor (packages/am, attribute pkgs.am). It sits here next to
    # the file manager as the other standalone GPUI app; it needs no system wiring.
    (lib.mkIf (cfg.enable && cfg.am.enable) {
      environment.systemPackages = [ pkgs.am ];
    })

    (lib.mkIf (cfg.enable && cfg.fm.enable) {
      environment.systemPackages = [ pkgs.fm ];
      # "Show in folder" from browsers and chat apps: packages/fm ships
      # share/dbus-1/services/org.freedesktop.FileManager1.service
      services.dbus.packages = [ pkgs.fm ];

      # System-wide default; a user-level mimeapps.list still wins.
      xdg.mime.defaultApplications."inode/directory" = "ashd-fm.desktop";
    })

    # ashd-fm takes its theme from `--theme`; it has no generated theme file. With the
    # shell enabled, a higher-priority ashd-fm.desktop launches it through `ashd fm`,
    # which passes the theme currently set in the shell (the dock, the launcher
    # and "open folder" all go through this entry). Shown as "File Manager"; the binary,
    # app-id and .desktop id stay ashd-fm.
    (lib.mkIf (cfg.enable && cfg.fm.enable && cfg.shell.enable) {
      environment.systemPackages = [
        (lib.hiPrio (pkgs.makeDesktopItem {
          name = "ashd-fm";
          desktopName = "File Manager";
          genericName = "File Manager";
          exec = "ashd fm -- %U";
          icon = "ashd-fm";
          categories = [ "System" "FileTools" "FileManager" ];
          mimeTypes = [ "inode/directory" ];
          startupWMClass = "ashd-fm";
          startupNotify = true;
        }))
      ];
    })
  ];
}
