# NixOS VM test of the rice session: greetd -> graphical rice-greeter (inside the greeter
# niri) -> login by typing -> niri.service -> rice-shell.service -> `rice ping`.
# Exposed as checks.<system>.vm. Screenshots of the greeter (empty, wrong password) and of
# the session end up in the build result (`result/greeter.png` …).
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

    # The graphical greeter: greetd runs niri (user greeter) with the greeter config, and
    # that niri starts rice-greeter.
    machine.wait_until_succeeds("pgrep -u greeter -x niri", timeout=120)
    machine.wait_until_succeeds("pgrep -u greeter -x rice-greeter", timeout=120)
    machine.succeed("test -s /etc/rice/greeter.json && test -s /etc/rice/greeter-niri.kdl")
    # The greeter logs "first frame presented" once the GPU path (vulkan -> layer
    # surface) works; only then are key presses certain to reach it.
    machine.wait_until_succeeds("journalctl -b --no-pager | grep -q 'first frame presented'", timeout=120)
    machine.sleep(2)
    machine.screenshot("greeter")

    # First try: wrong password. The name field is focused on a fresh machine; Tab moves to
    # the password field, and what is typed there before greetd asks is held back until it
    # does. Wrong password -> greetd error -> shake + error line, the name stays.
    machine.send_chars("alice")
    machine.send_key("tab")
    machine.send_chars("wrong\n")
    machine.wait_until_succeeds("journalctl -b --no-pager | grep -q 'login failed (wrong password: true)'", timeout=60)
    machine.sleep(1)
    machine.screenshot("greeter-wrong")

    # Second try: the password field is focused again with the user kept.
    machine.send_chars("alice\n")
    machine.wait_until_succeeds("journalctl -b --no-pager | grep -q 'authenticated as alice'", timeout=60)
    machine.screenshot("greeter-authenticated")
    # The greeter exits 0 after start_session, its niri quits, greetd starts the session.
    machine.wait_until_fails("pgrep -u greeter -x rice-greeter", timeout=60)
    machine.wait_until_succeeds("journalctl -b --no-pager | grep -q 'session started by greetd'", timeout=60)
    # Next boot's greeter starts with this user.
    machine.succeed("grep -q alice /var/cache/rice-greeter/state.json")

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
