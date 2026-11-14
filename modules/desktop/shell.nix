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
    apps = {
      inherit (cfg.apps) terminal browser;
      # `rice fm` passes the current theme to fm (see modules/apps/files.nix).
      fileManager = if cfg.apps.fileManager == "fm" then "rice fm" else cfg.apps.fileManager;
    };
  };
in
{
  # Polkit authentication agent of the session. "rice": the shell's built-in agent
  # (rice-svc-polkit + the polkit dialog panel), switched on by RICE_POLKIT_AGENT=rice in
  # the rice-shell unit; polkit's socket-activated helper (/run/polkit/agent-helper.socket,
  # polkit-agent-helper.socket, set up by security.polkit) does the PAM conversation.
  # "soteria": the interim third-party agent; the built-in one stays off.
  options.rice.polkitAgent = lib.mkOption {
    type = lib.types.enum [ "rice" "soteria" ];
    default = "soteria";
    description = ''
      Which polkit authentication agent runs in the rice session. "soteria" (default
      until the built-in agent has been tested on real hardware) or "rice" (built into
      rice-shell; needs rice.shell.enable).
    '';
  };

  config = lib.mkIf cfg.enable (lib.mkMerge [
    {
      assertions = [{
        assertion = cfg.polkitAgent != "rice" || cfg.shell.enable;
        message = "rice.polkitAgent = \"rice\" needs rice.shell.enable (the agent lives in rice-shell).";
      }];

      # Exactly one agent per session: soteria (polkit-soteria.service, started with the
      # session) unless the shell's own agent is selected.
      security.soteria.enable = cfg.polkitAgent == "soteria";
      security.polkit.enable = true;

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
        # The built-in polkit agent reads this (rice-svc-polkit, `options_from_env`).
        environment = lib.mkIf (cfg.polkitAgent == "rice") { RICE_POLKIT_AGENT = "rice"; };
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
