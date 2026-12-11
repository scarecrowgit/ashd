{ lib, ... }:

# Keep the desktop responsive once RAM runs out.
#
# The only disk swap is a partition on the root SATA SSD (a DRAM-less Kingston
# A400, see build-priority.nix). With dozens of browser/Electron processes and
# Claude sessions it filled to 100%, and every switch back to a swapped-out
# window stalled the whole session while pages were read back from that drive.
#
# zram takes the swap traffic into compressed RAM first; the disk partition
# (kernel-assigned priority -2) stays as a last-resort overflow.

{
  zramSwap = {
    enable = true;
    algorithm = "zstd";
    # Upper bound on uncompressed data; at ~3:1 zstd this costs ~5 GB of RAM
    # when full and nothing while empty.
    memoryPercent = 50;
    priority = 100;
  };

  # Tuning for swap on zram (as Fedora / Pop!_OS ship it): swapping to RAM is
  # cheap, so prefer it over dropping page cache; readahead makes no sense.
  boot.kernel.sysctl = {
    "vm.swappiness" = 180;
    "vm.page-cluster" = 0;
    "vm.watermark_boost_factor" = 0;
    "vm.watermark_scale_factor" = 125;
  };

  # systemd-oomd was running but monitored no cgroup at all, so it never acted
  # while swap sat at 100%. Watch memory pressure on user sessions: under
  # sustained pressure it kills the worst app scope instead of thrashing.
  systemd.oomd.enableUserSlices = true;

  # enableUserSlices also drops `kill` on every slice of the user manager via
  # a generic slice.d drop-in, session.slice included. That slice holds only
  # niri.service and ashd-shell.service, so a pressure spike there would make
  # oomd kill the compositor (with no other candidate, `avoid` does not help).
  # Monitor only the slices where apps live.
  systemd.user.units."slice".enable = lib.mkForce false;
  systemd.user.slices = lib.genAttrs [ "app" "background" ] (_: {
    sliceConfig = {
      ManagedOOMMemoryPressure = "kill";
      ManagedOOMMemoryPressureLimit = "80%";
    };
  });

  # Under pressure on user.slice as a whole, prefer anything over the session.
  systemd.user.services.niri.serviceConfig.ManagedOOMPreference = "avoid";
  systemd.user.services.ashd-shell.serviceConfig.ManagedOOMPreference = "avoid";
}
