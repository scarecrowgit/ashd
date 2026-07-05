{ pkgs, ... }:

{
  environment.systemPackages = [ pkgs.picom ];

  environment.etc = {
    "xdg/picom.conf".source = ./picom/picom.conf;
    "xdg/picom/foo.glsl".source = ./picom/foo.glsl;
    "xdg/picom/bar.glsl".source = ./picom/bar.glsl;
    "xdg/picom/matrix.glsl".source = ./picom/matrix.glsl;
    "xdg/picom/sphere.glsl".source = ./picom/sphere.glsl;
  };
}
