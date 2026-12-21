# The ashd cursor themes (ashd-ash, ashd-ink, ashd-midnight, ashd-moss, ashd-lumen): 27 cursors
# drawn on docs/design/pages/det-16-cursors-hover-to-try.html, as Xcursor files at 24/32/48/64 px,
# one theme per accent. svg/ holds the shapes in the Ash colours, manifest.json the hotspots,
# alias names, animation timing and the colours of the five themes; build.py recolours,
# rasterises with rsvg-convert and assembles with xcursorgen; check.py parses the result back
# (it runs as the installCheck, so a package that exists is a package that passed).
# tools/extract-board.py regenerates svg/ from the board.
{ lib, stdenvNoCC, python3, librsvg, xcursorgen }:

stdenvNoCC.mkDerivation {
  pname = "ashd-cursors";
  version = "1.0";

  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [ ./manifest.json ./svg ./build.py ./check.py ];
  };

  nativeBuildInputs = [ python3 librsvg xcursorgen ];

  dontConfigure = true;
  dontBuild = true;

  installPhase = ''
    runHook preInstall
    mkdir -p $out
    python3 build.py manifest.json svg $out
    runHook postInstall
  '';

  doInstallCheck = true;
  installCheckPhase = ''
    python3 check.py $out manifest.json svg
  '';

  meta = {
    description = "ashd Xcursor themes in five accent variants (ashd-ash, ashd-ink, ashd-midnight, ashd-moss, ashd-lumen)";
    platforms = lib.platforms.all;
  };
}
