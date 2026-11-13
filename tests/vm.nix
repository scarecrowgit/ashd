# NixOS VM test of the rice session: greetd/tuigreet -> login -> niri.service ->
# rice-shell.service -> `rice ping`. Exposed as checks.<system>.vm.
#
#   nix build .#checks.x86_64-linux.vm --cores 6 -j 1   # needs KVM, ~2 GB of closure
#
# `pkgs` must already carry overlays/rice.nix (the flake's pkgs does): the test framework
# makes nixpkgs.overlays read-only inside the nodes.
#
# The shell draws with wgpu on Vulkan; in the VM that is lavapipe (mesa's software
# ICD, installed through hardware.graphics) on virtio-gpu.
{ pkgs, inputs }:

pkgs.testers.runNixOSTest {
  name = "rice-vm";

  node.specialArgs = { inherit inputs; };

  nodes.machine = { lib, ... }: {
    imports = [
      inputs.home-manager.nixosModules.home-manager
      ../modules/desktop
    ];

    rice = {
      enable = true;
      shell.enable = true;
      fm.enable = false; # the fm package is not part of this test
      apps = {
        terminal = "kitty";
        browser = "kitty";
        fileManager = "kitty";
      };
      outputs."Virtual-1".mode = "1280x800";
    };

    hardware.graphics.enable = true;

    users.users.alice = {
      isNormalUser = true;
      uid = 1000;
      password = "alice";
      extraGroups = [ "video" "input" ];
    };
    home-manager = {
      useGlobalPkgs = true;
      useUserPackages = true;
      users.alice.home.stateVersion = "25.05";
    };
    system.stateVersion = "25.05";

    virtualisation = {
      memorySize = 3072;
      cores = 4;
      resolution = {
        x = 1280;
        y = 800;
      };
      qemu.options = [ "-vga none" "-device virtio-gpu-pci" ];
    };
  };

  testScript = ''
    machine.start()
    machine.wait_for_unit("greetd.service")

    # tuigreet on tty1: user name, then password.
    machine.wait_until_tty_matches("1", "Username")
    machine.send_chars("alice\n")
    machine.wait_until_tty_matches("1", "Password")
    machine.send_chars("alice\n")

    # The user manager comes up after the PAM session opens; poll it through its bus.
    machine.wait_until_succeeds("systemctl is-active user@1000.service", timeout=120)
    user = "su - alice -c 'XDG_RUNTIME_DIR=/run/user/1000 {}'"
    machine.wait_until_succeeds(user.format("systemctl --user is-active niri.service"), timeout=120)
    machine.wait_until_succeeds(user.format("systemctl --user is-active rice-shell.service"), timeout=120)

    # The CLI finds the socket through XDG_RUNTIME_DIR.
    machine.wait_until_succeeds(user.format("rice ping"), timeout=60)
    machine.succeed(user.format("rice status"))

    # Activation ran `rice theme apply --quiet`.
    machine.succeed("test -s /home/alice/.local/state/rice/generated/niri.kdl")
    machine.succeed("test -s /home/alice/.local/state/rice/generated/kitty.conf")

    machine.screenshot("rice-session")
  '';
}
