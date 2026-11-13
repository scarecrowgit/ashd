# The rice desktop: niri fork + custom Rust shell. Declares the `rice.*` options
# that the host sets from hostVars; every other file in this directory reads them.
{ config, lib, pkgs, inputs, ... }:

let
  inherit (lib) mkOption mkEnableOption types;
in
{
  imports = [
    ./niri.nix
    ./shell.nix
    ./session.nix
    ./lock.nix
    ./portals.nix
    ./audio.nix
    ./env.nix
    ./theme.nix
    ./power.nix
  ];

  options.rice = {
    enable = mkEnableOption "the rice desktop (niri fork and rice shell)";

    theme = mkOption {
      type = types.enum [ "ash" "ink" "midnight" "moss" "dusk" ];
      default = "ash";
      description = "Colour theme; written to /etc/rice/theme for `rice theme apply`.";
    };

    shell = {
      enable = mkEnableOption "the rice shell (rice-shell service, rice CLI binds, lock screen)";
    };

    package = mkOption {
      type = types.package;
      default = pkgs.rice;
      defaultText = lib.literalExpression "pkgs.rice";
      description = "The rice workspace: bin/rice, bin/rice-shell, bin/rice-lock.";
    };

    niriPackage = mkOption {
      type = types.package;
      default = inputs.niri.packages.${pkgs.stdenv.hostPlatform.system}.niri;
      defaultText = lib.literalExpression "inputs.niri.packages.\${system}.niri";
      description = "The niri fork.";
    };

    input = {
      xkb = {
        layout = mkOption {
          type = types.str;
          default = "us";
          description = "XKB layout(s), comma-separated.";
        };
        options = mkOption {
          type = types.str;
          default = "";
          description = "XKB options.";
        };
      };
      mouse = {
        accelProfile = mkOption {
          type = types.str;
          default = "flat";
          description = "libinput acceleration profile for mice.";
        };
        naturalScroll = mkOption {
          type = types.bool;
          default = false;
          description = "Natural scrolling for mice.";
        };
      };
      focusFollowsMouse = mkOption {
        type = types.bool;
        default = false;
        description = "Focus windows when the pointer hovers over them (only fully visible ones).";
      };
    };

    outputs = mkOption {
      type = types.attrsOf (types.submodule {
        options = {
          mode = mkOption {
            type = types.str;
            example = "1920x1080@180";
            description = "Mode string, WIDTHxHEIGHT[@REFRESH].";
          };
          scale = mkOption {
            type = types.nullOr types.float;
            default = null;
            description = "Output scale; null leaves niri's automatic choice.";
          };
        };
      });
      default = { };
      description = "Outputs by connector name.";
    };

    cursor = {
      name = mkOption {
        type = types.str;
        default = "Bibata-Modern-Ice";
        description = "XCursor theme name (package: bibata-cursors).";
      };
      size = mkOption {
        type = types.int;
        default = 24;
        description = "XCursor size.";
      };
    };

    fm.enable = mkOption {
      type = types.bool;
      default = true;
      description = "Install fm and register it as folder handler and FileManager1 service. Turn off if packages/fm does not build.";
    };

    dock = {
      pinned = mkOption {
        type = types.listOf types.str;
        default = [ ];
        example = [ "obsidian.desktop" "thunderbird.desktop" ];
        description = ''
          Desktop file ids pinned to the dock after the terminal, browser and file manager
          (those three always come first, derived from `rice.apps`). Written to
          /etc/rice/shell.json.
        '';
      };
    };

    apps = {
      terminal = mkOption {
        type = types.str;
        default = "kitty";
        description = "Terminal command (Super+Return); `<command>.desktop` is its dock entry.";
      };
      browser = mkOption {
        type = types.str;
        default = "zen-twilight";
        description = "Browser command (Super+B); `<command>.desktop` is its dock entry.";
      };
      fileManager = mkOption {
        type = types.str;
        default = "fm";
        description = "File manager command (Super+E); `<command>.desktop` is its dock entry.";
      };
    };
  };
}
