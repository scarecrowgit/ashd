# RGB lighting without Windows: OpenRGB drives the B450 AORUS ELITE's RGB Fusion 2
# controller, the case fans on its 5V D_LED headers and the Trident Z RGB sticks. All of them
# sit on the chipset SMBus (i2c-piix4): this board has no RGB Fusion USB controller.
# The Gigabyte RX 6650 XT (1002:73EF, subsystem 1458:2405) is not in OpenRGB's Gigabyte GPU
# list (1.0rc3), so its lighting stays as it is.
#
# The nixpkgs module loads i2c-dev + i2c-piix4, installs OpenRGB's udev rules and runs a
# root `openrgb --server` that owns the hardware. It listens on 0.0.0.0:6742, but the
# firewall keeps that port closed, so only this machine reaches it. The `openrgb` GUI and CLI
# started as the user find that server and act as its clients, but they save profiles on
# the client side, in ~/.config/OpenRGB, while the server reads them from /var/lib/OpenRGB.
#
# Boot-time lighting: save a profile named "default" in the GUI (Profiles -> Save Profile)
# or with `openrgb --save-profile default`. /var/lib/OpenRGB/default.orp is a link to that
# file, so the server applies it on every start. Until it exists the server just reports
# "Profile failed to load" and runs as usual.
{ config, hostVars, ... }:

let
  userProfile = "${config.users.users.${hostVars.userName}.home}/.config/OpenRGB/default.orp";
in
{
  systemd.tmpfiles.rules = [ "L+ /var/lib/OpenRGB/default.orp - - - - ${userProfile}" ];

  services.hardware.openrgb = {
    enable = true;
    motherboard = "amd";
    startupProfile = "default";
  };

  # The firmware declares the SMBus I/O range (0xB00, \GSA1.SMBI) as an ACPI OpRegion, so
  # i2c-piix4 backs off ("SystemIO range ... conflicts with OpRegion") and no SMBus adapter
  # appears: OpenRGB then finds neither the board nor the RAM. `lax` lets the driver take it.
  boot.kernelParams = [ "acpi_enforce_resources=lax" ];
}
