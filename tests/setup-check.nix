# The tests of ashd-tokens against the files of a configuration that uses the desktop (`setup`,
# see `lib.setupCheck` in flake.nix). They read, under $ASHD_SETUP_DIR:
#   hosts/*/{desktop,vars}.nix         every pinned or key-bound app has a glyph
#   modules/apps/neovim/{config,tests}  the config uses palette keys only, and headless Neovim
#                                      shows the colours of the design board
# Without that variable they skip themselves, so this is the only place that runs them.
{ pkgs, craneLib, src, setup }:

craneLib.cargoTest {
  pname = "ashd-setup-check";
  version = "0";
  # The whole repository: the same tests also read docs/design and modules/desktop.
  inherit src;
  sourceRoot = "source/ashd";
  inherit (pkgs.ashd) cargoVendorDir;
  cargoArtifacts = null;
  cargoExtraArgs = "--locked -p ashd-tokens";
  strictDeps = true;
  nativeBuildInputs = [ pkgs.neovim-unwrapped ];
  ASHD_SETUP_DIR = "${setup}";
}
