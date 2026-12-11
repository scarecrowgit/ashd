{ pkgs, hostVars, ... }:

# Keep the desktop responsive while Rust (or anything else) compiles.
#
# Compiler processes run under SCHED_IDLE: they get every spare CPU cycle but
# yield instantly to anything interactive (niri, the shell, the browser), so a
# full-core build no longer makes the compositor stutter. Throughput is almost
# unchanged on an otherwise idle machine.
#
# The NVMe drives use the "none" I/O scheduler, so I/O priority classes
# (ionice / daemonIOSchedClass) would be no-ops and are left out.

let
  # cargo calls `<wrapper> <path-to-rustc> <args...>` for every rustc it runs;
  # the linker and anything else rustc spawns inherit the policy.
  idleRustc = pkgs.writeShellScript "rustc-idle" ''
    exec ${pkgs.util-linux}/bin/chrt --idle 0 "$@"
  '';
in
{
  # nixos-rebuild / nix build: all derivation builds (ashd, rustc itself, …).
  nix.daemonCPUSchedPolicy = "idle";
  nix.settings = {
    # Default is max-jobs = cores = nproc, i.e. up to 12×12 threads and as many
    # parallel rustc/link steps as fit — the memory, not the CPU, is what then
    # pushes the desktop into swap. 4 jobs × 6 cores is plenty for 12 threads.
    max-jobs = 4;
    cores = 6;
  };
  # Throttle (reclaim from) builds before they squeeze the session into swap.
  systemd.services.nix-daemon.serviceConfig.MemoryHigh = "70%";

  # Rust build artefacts live on the NVMe, not on the root SATA SSD (a DRAM-less
  # Kingston A400 that stalls for minutes on writes once it is nearly full).
  # ashd's dev shell and xtask both honour CARGO_TARGET_DIR.
  environment.sessionVariables.CARGO_TARGET_DIR = "/mnt/storage/cargo-target";
  systemd.tmpfiles.rules = [
    "d /mnt/storage/cargo-target 0755 ${hostVars.userName} users -"
  ];

  # cargo from dev shells (ashd, rust-analyzer's `cargo check`, …).
  home-manager.sharedModules = [
    (_: {
      home.file.".cargo/config.toml".text = ''
        [build]
        rustc-wrapper = "${idleRustc}"
      '';
    })
  ];
}
