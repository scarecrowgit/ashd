{ appimageTools, fetchurl, lib }:

let
  pname = "dolphin-anty";
  version = "latest";
  src = fetchurl {
    url = "https://app.dolphin-anty-mirror3.net/anty-app/dolphin-anty-linux-x86_64-latest.AppImage";
    # 2026.329.86243 — the URL is mutable; when the app shows a blank window
    # after login, upstream moved on: compare latest-linux.yml and re-prefetch.
    hash = "sha256-YOHqc9XOU8Jco+AvxiMgjDdq+tciYXd9qqWmizwFid0=";
  };
  appimageContents = appimageTools.extractType2 { inherit pname version src; };
in
appimageTools.wrapType2 {
  inherit pname version src;

  extraInstallCommands = ''
    install -Dm644 ${appimageContents}/dolphin_anty.desktop $out/share/applications/dolphin-anty.desktop
    substituteInPlace $out/share/applications/dolphin-anty.desktop \
      --replace-fail 'Exec=AppRun --no-sandbox' 'Exec=${pname} --no-sandbox'
    cp -r ${appimageContents}/usr/share/icons $out/share/
  '';
}
