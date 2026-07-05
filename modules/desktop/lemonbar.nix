{ pkgs, lib, ... }:

let
  barDeps = with pkgs; [
    lemonbar-xft
    xdotool
    xprop
    networkmanager   # nmcli (wifi status)
    upower           # battery
    procps           # free, top
    coreutils        # df, date, cat
    gnugrep
    gnused
    gawk
    bash
  ];

  # dpatel0211/dots lemonbar.sh, wrapped with its runtime deps on PATH.
  vxwm-bar = pkgs.runCommand "vxwm-bar"
    { nativeBuildInputs = [ pkgs.makeWrapper ]; } ''
    install -Dm755 ${../../dotfiles/lemonbar/lemonbar.sh} $out/bin/vxwm-bar
    patchShebangs $out/bin/vxwm-bar
    wrapProgram $out/bin/vxwm-bar --prefix PATH : ${lib.makeBinPath barDeps}
  '';
in
{
  # lemonbar external bar (replaces vxwm's internal bar; showbar=0 in config.h).
  environment.systemPackages = barDeps ++ [ vxwm-bar ];
}
