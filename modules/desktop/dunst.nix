{ pkgs, ... }:

{
  environment.systemPackages = [ pkgs.dunst pkgs.libnotify ];
  environment.etc."xdg/dunst/dunstrc".source = ./dunst/dunstrc;
}
