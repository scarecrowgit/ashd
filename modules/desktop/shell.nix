# The rice shell: user service, CLI on PATH, keybind table for the cheatsheet,
# and the single home-manager activation hook that applies the theme.
{ config, lib, pkgs, ... }:

let
  cfg = config.rice;
  binds = import ./niri/binds.nix { inherit lib cfg; };

  # What rice-shell reads at startup (/etc/rice/shell.json): dock order and the
  # commands behind Super+Return / Super+B / Super+E.
  shellJson = builtins.toJSON {
    dock = lib.unique (map (cmd: "${cmd}.desktop") [ cfg.apps.terminal cfg.apps.browser cfg.apps.fileManager ] ++ cfg.dock.pinned);
    apps = { inherit (cfg.apps) terminal browser; fileManager = cfg.apps.fileManager; };
  };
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
      environment.etc."rice/shell.json".text = shellJson;

      systemd.user.services.rice-shell = {
        description = "rice desktop shell";
        partOf = [ "graphical-session.target" ];
        after = [ "niri.service" "graphical-session.target" ];
        # The shell launches user apps: it must inherit the PATH niri-session imported
        # into the user manager, not the NixOS default (coreutils only).
        enableDefaultPath = false;
        # WAYLAND_DISPLAY, XDG_*, PATH, DBUS_SESSION_BUS_ADDRESS ... come from the user
        # manager's environment, which niri-session / niri.service import before this
        # unit (ordered After=niri.service) starts.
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
          # `rice completions zsh` output is installed with the package; the explicit
          # fpath entry works even where the system site-functions dir is not in fpath.
          programs.zsh.initContent = lib.mkOrder 500 "fpath=(${cfg.package}/share/zsh/site-functions $fpath)";

          home.activation.riceTheme = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
            run ${cfg.package}/bin/rice theme apply --quiet
          '';
        })
      ];
    })
  ]);
}
