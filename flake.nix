{
  description = "ashd: a Linux desktop in one piece (Rust/GPUI shell on a niri fork), as a NixOS module";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    # The module configures GTK, the cursor and the theme hook through home-manager, which the
    # system that imports it brings itself. This input is for the tests and the example.
    home-manager = {
      url = "github:nix-community/home-manager";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    # Cargo builds with a shared dependency-artifact derivation (packages/ashd)
    crane.url = "github:ipetkov/crane";

    # The niri fork (exports packages.<system>.niri): canvas mode, hidden workspaces,
    # title strips, view IPC — see ASHD-FORK.md there. Refresh the lock with
    # `nix flake update niri` after every commit on its `ashd` branch. To build
    # against a local checkout instead: --override-input niri git+file:///path/to/niri
    niri = {
      url = "github:scarecrowgit/niri/ashd";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    # GPUI file manager (ashd-fm), built by packages/fm
    fm-src = {
      url = "github:scarecrowgit/ashd-fm";
      flake = false;
    };

    # GPUI activity monitor (ashd-am), built by packages/am. Refresh with
    # `nix flake update am-src` after pushing.
    am-src = {
      url = "github:scarecrowgit/ashd-am";
      flake = false;
    };
  };

  outputs = { self, nixpkgs, ... }@inputs:
    let
      system = "x86_64-linux";
      overlay = import ./overlays/ashd.nix inputs;
      pkgs = import nixpkgs {
        inherit system;
        overlays = [ overlay ];
      };
    in
    {
      # pkgs.ashd, pkgs.ashd-niri, pkgs.ashd-cursors, pkgs.fm, pkgs.am
      overlays.default = overlay;

      # The desktop: import it next to home-manager's NixOS module and set `ashd.enable`
      # (options: modules/desktop/default.nix; tests/example.nix is a whole system).
      nixosModules.default = {
        imports = [ ./modules/desktop ];
        nixpkgs.overlays = [ overlay ];
      };

      packages.${system} = {
        inherit (pkgs) ashd ashd-cursors fm am;
        niri = pkgs.ashd-niri;
        default = pkgs.ashd;
      };

      devShells.${system}.default = import ./ashd/shell.nix { inherit pkgs; };

      # The smallest system with the desktop on: its generated files are what the checks and
      # the docs look at. Not meant to be installed.
      nixosConfigurations.example = nixpkgs.lib.nixosSystem {
        modules = [
          inputs.home-manager.nixosModules.home-manager
          self.nixosModules.default
          { nixpkgs.hostPlatform = system; }
          ./tests/example.nix
        ];
      };

      checks.${system} = {
        # The generated niri config parses with the fork's own validator.
        niri-config = pkgs.runCommand "ashd-niri-config-check" { nativeBuildInputs = [ pkgs.ashd-niri ]; } ''
          HOME=$PWD niri validate -c ${pkgs.writeText "config.kdl"
            self.nixosConfigurations.example.config.environment.etc."niri/config.kdl".text}
          touch $out
        '';
        vm = import ./tests/vm.nix { inherit pkgs inputs; };
        # The graphical greeter path; cannot pass without GPU acceleration (see tests/vm.nix).
        vm-greeter = import ./tests/vm.nix { inherit pkgs inputs; greeterKind = "ashd"; };
        # The drawn greeter on greetd's PAM stack: every theme, a wrong and a right password, log out.
        vm-login = import ./tests/vm-login.nix { inherit pkgs; };
      };

      # For a configuration that uses the desktop: the tests of ashd-tokens that read its files
      # (the glyphs of the apps its hosts pin, the colours of its Neovim config). `setup` is that
      # configuration's source; a file missing from it is a failure, not a skip.
      lib.setupCheck = { pkgs, setup }: import ./tests/setup-check.nix {
        inherit setup;
        pkgs = pkgs.extend overlay;
        craneLib = inputs.crane.mkLib pkgs;
        src = self;
      };
    };
}
