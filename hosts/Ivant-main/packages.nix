{ pkgs, inputs, ... }:

let
  flakePkgs = inputs.self.packages.${pkgs.stdenv.hostPlatform.system};
in

{
  environment.systemPackages = with pkgs; [
    # Communication
    thunderbird
    mattermost-desktop
    ayugram-desktop
    discord

    # Desktop apps
    obsidian
    morgen
    obs-studio
    spotify
    spicetify-cli
    github-desktop
    proton-vpn
    lmstudio
    zoom-us

    # AI assistants
    opencode
    gemini-cli
    codex
    # ~/.claude/hooks/talosctl-guard.sh parses hook JSON with jq; without it the guard allows everything
    jq

    # Terminal & eye candy
    kitty
    tmux
    fastfetch
    microfetch
    pfetch
    cava

    # DevOps / cloud
    awscli2
    yandex-cloud   # `yc` - Yandex Cloud CLI (S3 backups live in the kz1 region)
    terraform
    kubectl
    kubernetes-helm
    k9s
    argocd
    ansible
    postgresql
    rclone
    bind

    # Development
    nodejs_22
    (python3.withPackages (ps: with ps; [ pyftpdlib ]))
    jetbrains.datagrip
    zed-editor     # `zeditor` - Zed code editor
    delta          # syntax-highlighting pager for git diffs
    lazygit        # git TUI
    lazydocker     # docker / compose TUI

    # System utilities
    blueman
    pavucontrol
    unzip
    zip
    p7zip
    flameshot
    btop
    wireguard-tools
  ] ++ (with flakePkgs; [
    # Anti-detect browsers (built from ./packages)
    octo-browser
    dolphin-anty
    adspower

    # Learning harness (AppImage, built from ./packages)
    learnharness

    # Multica desktop client for AI coding agents (AppImage, built from ./packages)
    multica

    # jcode coding agent: CLI release binary + desktop client built from source (./packages)
    jcode
    jcode-desktop

  ]);

  # Octo Browser binds its local API to the fixed port 58888, which lies inside
  # the kernel's ephemeral range (32768-60999). When another app's outgoing
  # connection happens to get 58888 as its source port (seen with Dolphin Anty),
  # Octo hits EADDRINUSE on every retry and exits without a window. Keep the
  # kernel from ever handing that port out to outgoing connections.
  boot.kernel.sysctl."net.ipv4.ip_local_reserved_ports" = "58888";
}
