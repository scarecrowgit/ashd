{ ... }:

{
  fileSystems."/mnt/storage" = {
    device = "/dev/disk/by-uuid/7740c17a-4306-4418-b825-b8fa4c8ebf60";
    fsType = "ext4";
    options = [ "defaults" "nofail" ];
  };

  fileSystems."/mnt/archive" = {
    device = "/dev/disk/by-label/archive";
    fsType = "ext4";
    options = [ "defaults" "nofail" ];
  };

  # /tmp lives on the archive SSD, not on root: linkers, rustc and nix-daemon
  # builds (build-dir defaults to $TMPDIR) filled the root A400 to zero on
  # 2026-11-23 and Claude Desktop lost its cookie jar. If the archive disk is
  # missing, the bind fails and /tmp simply stays on root.
  # Apply with `nixos-rebuild boot` + reboot: a live switch would mount over
  # the running /tmp and hide X11/tmux sockets.
  fileSystems."/tmp" = {
    device = "/mnt/archive/tmp";
    fsType = "none";
    options = [ "bind" "nofail" ];
    depends = [ "/mnt/archive" ];
  };
  boot.tmp.cleanOnBoot = true;

  # Nix >= 2.30 no longer builds in $TMPDIR: build-dir defaults to
  # /nix/var/nix/builds on root, so the /tmp bind above doesn't cover it and
  # big Rust builds (jcode-desktop) ran root out of space again on 2026-12-10.
  # Root-owned and not world-writable, as Nix wants for build directories.
  nix.settings.build-dir = "/mnt/archive/nix-builds";

  systemd.tmpfiles.rules = [
    "d /mnt/archive/tmp 1777 root root -"
    "d /mnt/archive/nix-builds 0755 root root -"
  ];
}
