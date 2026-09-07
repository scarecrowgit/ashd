{ pkgs, ... }:

{
  programs.thunar = {
    enable = true;
    plugins = [
      pkgs.thunar-archive-plugin
      pkgs.thunar-volman
    ];
  };

  programs.xfconf.enable = true; # persist thunar settings

  services.gvfs.enable = true; # mounts, trash, MTP
  services.tumbler.enable = true; # thumbnails

  environment.systemPackages = [ pkgs.xarchiver ]; # backend for the archive plugin
}
