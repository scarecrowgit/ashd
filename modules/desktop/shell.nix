# The rice shell: user service, CLI on PATH, keybind table for the cheatsheet,
# and the single home-manager activation hook that applies the theme.
{ config, lib, pkgs, ... }:

let
  cfg = config.rice;
  binds = import ./niri/binds.nix { inherit lib cfg; };
in
{
  config = lib.mkIf cfg.enable (lib.mkMerge [
    {
      # Interim polkit agent (installs polkit-soteria.service, started with the session).
      security.soteria.enable = true;

      environment.etc."rice/theme".text = cfg.theme + "\n";
    }

    (lib.mkIf cfg.shell.enable {
      environment.systemPackages = [ cfg.package ];

      environment.etc."rice/keybinds.json".text = binds.json;

      systemd.user.services.rice-shell = {
        description = "rice desktop shell";
        partOf = [ "graphical-session.target" ];
        after = [ "niri.service" "graphical-session.target" ];
        # The shell launches user apps: it must inherit the PATH niri-session imported
        # into the user manager, not the NixOS default (coreutils only).
        enableDefaultPath = false;
        serviceConfig = {
          ExecStart = "${cfg.package}/bin/rice-shell";
          Restart = "on-failure";
          RestartSec = 1;
          Slice = "session.slice";
        };
      };
      # How niri's docs wire session services (`systemctl --user add-wants niri.service X`).
      systemd.user.services.niri.wants = [ "rice-shell.service" ];

      home-manager.sharedModules = [
        ({ lib, ... }: {
          home.activation.riceTheme = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
            run ${cfg.package}/bin/rice theme apply --quiet
          '';
        })
      ];
    })
  ]);
}
