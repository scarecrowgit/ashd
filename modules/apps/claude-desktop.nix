{ inputs, pkgs, ... }:

{
  imports = [ inputs.claude-desktop.nixosModules.default ];

  programs.claude-desktop.enable = true;
  # Upstream flake lags Anthropic's apt repo; bump the .deb here until it catches up.
  # Latest: curl -s https://downloads.claude.ai/claude-desktop/apt/stable/dists/stable/main/binary-amd64/Packages
  programs.claude-desktop.package =
    inputs.claude-desktop.packages.${pkgs.stdenv.hostPlatform.system}.claude-desktop.overrideAttrs (old: rec {
      version = "18.57950.2";
      src = pkgs.fetchurl {
        url = "https://downloads.claude.ai/claude-desktop/apt/stable/pool/main/c/claude-desktop/claude-desktop_${version}_amd64.deb";
        sha256 = "de426079f44620487d159b368d3129ebd6bd88d9756ef9dceb4104896dbbb8f4";
      };
      # 4.x native binding links libpipewire (not in the flake's 2.x dep list)
      buildInputs = (old.buildInputs or [ ]) ++ [ pkgs.pipewire ];
      # Chromium doesn't recognise XDG_CURRENT_DESKTOP=niri and falls back to
      # basic_text; the app then refuses to persist OAuth tokens, so every
      # restart (e.g. session logout) signs you out. Point it at gnome-keyring.
      preFixup = (old.preFixup or "") + ''
        gappsWrapperArgs+=(--add-flags "--password-store=gnome-libsecret")
      '';
    });
}
