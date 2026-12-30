# The smallest NixOS system with the whole desktop on (`nixosConfigurations.example`). Checks
# and docs read its generated files; it has no real disk or boot loader, so do not install it.
{
  ashd = {
    enable = true;
    shell.enable = true;
    greeter.kind = "ashd";
    user = "alice";
  };

  users.users.alice = {
    isNormalUser = true;
    extraGroups = [ "wheel" "video" "input" ];
  };
  home-manager = {
    useGlobalPkgs = true;
    useUserPackages = true;
    users.alice.home.stateVersion = "26.11";
  };

  hardware.graphics.enable = true;
  boot.loader.grub.enable = false;
  fileSystems."/" = {
    device = "none";
    fsType = "tmpfs";
  };
  system.stateVersion = "26.11";
}
