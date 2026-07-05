{ pkgs, lib, ... }:

let
  barDeps = with pkgs; [
    lemonbar-xft
    xdotool
    xprop
    networkmanager
    upower
    procps
    coreutils
    gnugrep
    gnused
    gawk
    bash
  ];

  vxwm-bar = pkgs.runCommand "vxwm-bar"
    { nativeBuildInputs = [ pkgs.makeWrapper ]; } ''
    install -Dm755 ${./lemonbar/lemonbar.sh} $out/bin/vxwm-bar
    patchShebangs $out/bin/vxwm-bar
    wrapProgram $out/bin/vxwm-bar --prefix PATH : ${lib.makeBinPath barDeps}
  '';
in
{
  environment.systemPackages = barDeps ++ [ vxwm-bar ];
}
