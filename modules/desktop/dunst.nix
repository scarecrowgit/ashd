{ pkgs, ... }:

{
  # dunst notifications with the dpatel0211/dots dunstrc. dunst reads
  # $XDG_CONFIG_DIRS (/etc/xdg) for dunst/dunstrc. Launched from the xinitrc.
  environment.systemPackages = [ pkgs.dunst pkgs.libnotify ];
  environment.etc."xdg/dunst/dunstrc".source = ../../dotfiles/dunst/dunstrc;
}
