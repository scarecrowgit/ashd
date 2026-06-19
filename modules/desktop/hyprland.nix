{ config, lib, pkgs, ... }:

let
  cfg = config.desktop.hyprland;
in
{
  options.desktop.hyprland = {
    enable = lib.mkEnableOption "Hyprland desktop stack";

    extraPackages = lib.mkOption {
      type = lib.types.listOf lib.types.package;
      default = [ ];
      description = "Extra packages installed for the Hyprland desktop stack.";
    };
  };

  config = lib.mkIf cfg.enable {
    programs.hyprland.enable = true;
    xdg.portal.enable = true;
    xdg.portal.extraPortals = [ pkgs.xdg-desktop-portal-gtk ];

    environment.systemPackages = with pkgs; [
      hyprland
      kitty
      waybar
      wl-clipboard
      wofi
      xdg-desktop-portal-hyprland
    ] ++ cfg.extraPackages;
  };
}
