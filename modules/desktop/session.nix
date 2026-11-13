# Login: greetd + tuigreet starting niri-session. Interim; a custom greeter comes later.
{ config, lib, pkgs, ... }:

let
  cfg = config.rice;
in
{
  config = lib.mkIf cfg.enable {
    services.greetd = {
      enable = true;
      settings.default_session = {
        command = "${pkgs.tuigreet}/bin/tuigreet --time --remember --remember-session --cmd niri-session";
        user = "greeter";
      };
    };

    # tuigreet prints to the tty; keep boot messages off it.
    systemd.services.greetd.serviceConfig = {
      Type = "idle";
      StandardInput = "tty";
      StandardOutput = "tty";
      StandardError = "journal";
      TTYReset = true;
      TTYVHangup = true;
      TTYVTDisallocate = true;
    };

    # Sleep targets and HandlePowerKey=poweroff stay host-level (hosts/<name>/default.nix).
  };
}
