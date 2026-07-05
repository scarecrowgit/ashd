{ pkgs, ... }:

{
  # rofi launcher with the dpatel0211/dots config + themes. rofi searches
  # $XDG_CONFIG_DIRS (/etc/xdg) for rofi/config.rasi.
  environment.systemPackages = [ pkgs.rofi ];
  environment.etc."xdg/rofi".source = ../../dotfiles/rofi;
}
