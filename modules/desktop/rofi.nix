{ pkgs, ... }:

{
  environment.systemPackages = [ pkgs.rofi ];
  environment.etc."xdg/rofi".source = ./rofi;
}
