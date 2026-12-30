# Adds the ashd workspace, the niri fork (attribute `ashd-niri`), the ashd cursor themes, the
# ashd-fm file manager (attribute `fm`) and the ashd-am activity monitor (attribute `am`), built
# from this flake's inputs, to pkgs. Exported as `overlays.default`; the NixOS module applies it.
inputs: final: prev: {
  ashd = final.callPackage ../packages/ashd {
    craneLib = inputs.crane.mkLib final;
  };
  ashd-niri = inputs.niri.packages.${final.stdenv.hostPlatform.system}.niri;
  ashd-cursors = final.callPackage ../packages/ashd-cursors { };
  fm = final.callPackage ../packages/fm {
    src = inputs.fm-src;
  };
  am = final.callPackage ../packages/am {
    src = inputs.am-src;
  };
}
