{ lib, stdenv, fetchurl, autoPatchelfHook, openssl }:

# Browser Agent Bridge (github.com/1jehuang/firefox-agent-bridge): the WebExtension
# plus native messaging host that jcode drives a real, logged-in browser through.
# `jcode browser setup` would download these into ~/.jcode/browser and only wire up
# real Firefox; here they are pinned and wired into Zen instead (zen-twilight module).
let
  version = "0.10.1";
  base = "https://github.com/1jehuang/firefox-agent-bridge/releases/download/v${version}";
  # Hashes match the release's checksums.txt.
  host = fetchurl {
    url = "${base}/host-linux-x64";
    hash = "sha256-mLjwbstYKENusg84TRikOYwbPNGIF+FQhCw2mUg1fJc=";
  };
  cli = fetchurl {
    url = "${base}/browser-linux-x64";
    hash = "sha256-bNaCMVW7DH+RA6MnHbJA6tfh+XDvilHH2e8Rh0DbuvM=";
  };
  # AMO-signed, so Zen installs it from a file:// policy URL.
  xpi = fetchurl {
    url = "${base}/browser-agent-bridge-0.9.7.xpi";
    hash = "sha256-QAH4XePFUBNx68t8jVJXOYl46SQ4u++lyeF2GlAYCRU=";
  };
in
stdenv.mkDerivation {
  pname = "browser-agent-bridge";
  inherit version;

  dontUnpack = true;

  nativeBuildInputs = [ autoPatchelfHook ];
  buildInputs = [ openssl stdenv.cc.cc.lib ];

  installPhase = ''
    runHook preInstall
    install -Dm755 ${host} $out/bin/firefox-agent-bridge-host
    install -Dm755 ${cli} $out/bin/browser-agent-bridge
    install -Dm644 ${xpi} $out/share/browser-agent-bridge/browser-agent-bridge.xpi

    # Same manifest upstream's install-native-host.sh writes, both extension IDs allowed.
    install -d $out/lib/mozilla/native-messaging-hosts
    cat > $out/lib/mozilla/native-messaging-hosts/firefox_agent_bridge.json <<EOF
    {
      "name": "firefox_agent_bridge",
      "description": "Native host for Browser Agent Bridge",
      "path": "$out/bin/firefox-agent-bridge-host",
      "type": "stdio",
      "allowed_extensions": [
        "firefox-agent-bridge@local",
        "browser-agent-bridge@1jehuang.github.io"
      ]
    }
    EOF
    runHook postInstall
  '';

  passthru = {
    inherit version;
    extensionId = "browser-agent-bridge@1jehuang.github.io";
  };

  meta = {
    description = "WebExtension + native host that lets jcode drive a real browser";
    homepage = "https://github.com/1jehuang/firefox-agent-bridge";
    license = lib.licenses.unfree; # repo declares no license
    platforms = [ "x86_64-linux" ];
    sourceProvenance = with lib.sourceTypes; [ binaryNativeCode ];
  };
}
