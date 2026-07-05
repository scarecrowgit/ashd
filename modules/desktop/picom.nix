{ pkgs, ... }:

{
  # picom compositor with the dpatel0211/dots vxwm config: blur, shadows,
  # open/close/geometry animations and GLSL shaders. Launched bare by the vxwm
  # xinitrc, which reads /etc/xdg/picom.conf. Shaders live in /etc/xdg/picom/
  # (paths in the config were rewritten to match).
  environment.systemPackages = [ pkgs.picom ];

  environment.etc = {
    "xdg/picom.conf".source = ../../dotfiles/picom/picom.conf.vxwm;
    "xdg/picom/foo.glsl".source = ../../dotfiles/picom/foo.glsl;
    "xdg/picom/bar.glsl".source = ../../dotfiles/picom/bar.glsl;
    "xdg/picom/matrix.glsl".source = ../../dotfiles/picom/matrix.glsl;
    "xdg/picom/sphere.glsl".source = ../../dotfiles/picom/sphere.glsl;
  };
}
