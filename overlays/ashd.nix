# Adds the ashd workspace, the ashd cursor themes and the ashd-fm file manager, attribute `fm` (built from flake
# inputs) to pkgs.
# Usage: nixpkgs.overlays = [ (import ../../overlays/ashd.nix inputs) ];
inputs: final: prev: {
  ashd = final.callPackage ../packages/ashd {
    craneLib = inputs.crane.mkLib final;
  };
  ashd-cursors = final.callPackage ../packages/ashd-cursors { };
  fm = final.callPackage ../packages/fm {
    src = inputs.fm-src;
  };
}
