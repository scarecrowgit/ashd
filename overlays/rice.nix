# Adds the rice workspace and the fm file manager (built from flake inputs) to pkgs.
# Usage: nixpkgs.overlays = [ (import ../../overlays/rice.nix inputs) ];
inputs: final: prev: {
  rice = final.callPackage ../packages/rice {
    craneLib = inputs.crane.mkLib final;
  };
  fm = final.callPackage ../packages/fm {
    src = inputs.fm-src;
  };
}
