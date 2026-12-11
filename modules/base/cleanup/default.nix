{ pkgs, hostVars, ... }:

# Automatic disk hygiene beyond the scheduled `nix.gc` in ../nix.nix.

let
  cargoTarget = "/mnt/storage/cargo-target"; # CARGO_TARGET_DIR, ../build-priority.nix

  cargoTargetTrim = pkgs.writers.writePython3Bin "cargo-target-trim" {
    flakeIgnore = [ "E501" ];
  } (builtins.readFile ./cargo-target-trim.py);
in
{
  # Nix: besides the nightly GC, collect garbage mid-build when the root disk
  # (a DRAM-less SATA SSD that stalls once nearly full) drops below 5 GiB free,
  # stopping once 15 GiB are free. Only dead paths go; generations stay.
  nix.settings = {
    min-free = 5 * 1024 * 1024 * 1024;
    max-free = 15 * 1024 * 1024 * 1024;
  };

  # journald: cap persistent logs (they had grown to ~4 GiB).
  services.journald.extraConfig = ''
    SystemMaxUse=1G
    MaxRetentionSec=1month
  '';

  # The shared cargo target dir grows ~25 GiB a week (every feature/profile
  # combination of every project is its own unit). Daily: drop units unused for
  # 14 days, then least-recently-used ones until it fits in 20 GiB. Profiles
  # with a running cargo are skipped. Manual: `cargo-target-trim --dry-run <dir>`.
  environment.systemPackages = [ cargoTargetTrim ];
  systemd.services.cargo-target-trim = {
    description = "Trim stale cargo build artefacts in ${cargoTarget}";
    serviceConfig = {
      Type = "oneshot";
      User = hostVars.userName;
      Nice = 19;
      IOSchedulingClass = "idle";
      ExecStart = "${cargoTargetTrim}/bin/cargo-target-trim ${cargoTarget} --max-age 14 --max-size 20";
    };
  };
  systemd.timers.cargo-target-trim = {
    wantedBy = [ "timers.target" ];
    timerConfig = {
      OnCalendar = "daily";
      RandomizedDelaySec = "1h";
      Persistent = true;
    };
  };
}
