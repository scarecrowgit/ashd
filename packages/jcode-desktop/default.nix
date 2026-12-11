# Native GPUI desktop client for jcode, built from source (`github:1jehuang/jcode-desktop`
# with its sibling `github:1jehuang/jcode` runtime crates).
#
# Built with crane so git dependencies in Cargo.lock (1jehuang/gpui, handterm, etc.) are
# vendored directly without manual outputHashes. `./Cargo.lock` carries the lockfile synced
# with upstream's Cargo.toml (commit 921f615 bumped gpui in Cargo.toml without updating
# Cargo.lock).
{
  lib,
  runCommand,
  craneLib,
  rustPlatform,
  src,
  jcodeSrc,
  jcode,
  pkg-config,
  cmake,
  clang,
  mold,
  perl,
  makeWrapper,
  patchelf,
  libclang,
  alsa-lib,
  fontconfig,
  freetype,
  libxkbcommon,
  wayland,
  libx11,
  libxcb,
  libGL,
  vulkan-loader,
  openssl,
  sqlite,
  zstd,
  poppler-utils,
}:

let
  version = "0.7.4";

  # jcode-desktop crates reference `../../../jcode/crates/*`, so place both checkouts as
  # siblings, drop upstream's host-specific `.cargo/config.toml` (which invokes
  # `scripts/rustc-parallel-frontend`), and use the synced lockfile.
  combinedSrc = runCommand "jcode-desktop-src" { } ''
    mkdir -p $out
    cp -r ${src} $out/jcode-desktop
    chmod -R u+w $out/jcode-desktop
    cp ${./Cargo.lock} $out/jcode-desktop/Cargo.lock
    rm -f $out/jcode-desktop/.cargo/config.toml
    cp -r ${jcodeSrc} $out/jcode
  '';

  # GPUI and audio/windowing backends dlopen these at runtime. Put them in RUNPATH via
  # patchelf rather than LD_LIBRARY_PATH so child processes (jcode, terminals) never inherit it.
  dlopenLibs = [
    wayland
    libxkbcommon
    vulkan-loader
    libGL
    fontconfig
    alsa-lib
    libxcb
    libx11
  ];
in
craneLib.buildPackage {
  pname = "jcode-desktop";
  inherit version;

  src = combinedSrc;
  postUnpack = ''
    sourceRoot="$sourceRoot/jcode-desktop"
  '';

  # Adapt to jcode v1.2.4's simplified DeliveryState / IntentUnderstanding enums.
  postPatch = ''
    substituteInPlace crates/jcode-desktop-ui/src/panel.rs \
      --replace-fail 't::DeliveryState::WorkflowValidated' 't::DeliveryState::Delivered' \
      --replace-fail 't::DeliveryState::Integrated' 't::DeliveryState::PartiallyDelivered' \
      --replace-fail 'I::Clear | I::Complete => TodoTone::Ok,' 'I::Clear => TodoTone::Ok,' \
      --replace-fail 'jcode_base::todo::DeliveryState::ChangeMade' 'jcode_base::todo::DeliveryState::PartiallyDelivered' \
      --replace-fail 'jcode_base::todo::DeliveryState::OutcomeDelivered' 'jcode_base::todo::DeliveryState::Delivered'
  '';

  cargoVendorDir = craneLib.vendorCargoDeps {
    cargoLock = ./Cargo.lock;
    # 1jehuang/gpui ships a stray Cargo.toml.orig that cargo rejects when vendoring.
    overrideVendorGitCheckout = _: drv:
      drv.overrideAttrs (old: {
        postPatch = (old.postPatch or "") + ''
          find . -name Cargo.toml.orig -delete
        '';
      });
  };
  cargoArtifacts = null;

  strictDeps = true;

  nativeBuildInputs = [
    pkg-config
    cmake
    clang
    mold
    perl
    makeWrapper
    patchelf
    rustPlatform.bindgenHook
  ];

  buildInputs = [
    alsa-lib
    fontconfig
    freetype
    libxkbcommon
    wayland
    libx11
    libxcb
    libGL
    vulkan-loader
    openssl
    sqlite
    zstd
  ];

  LIBCLANG_PATH = "${libclang.lib}/lib";
  JCODE_DESKTOP_VERSION = version;

  cargoExtraArgs = "--locked --bin jcode-desktop";
  doCheck = false;

  postInstall = ''
    mkdir -p $out/libexec/jcode-desktop
    mv $out/bin/jcode-desktop $out/libexec/jcode-desktop/jcode-desktop

    patchelf --add-rpath ${lib.makeLibraryPath dlopenLibs} \
      $out/libexec/jcode-desktop/jcode-desktop

    install -Dm644 assets/app-icon/icon-1024.png \
      $out/share/icons/hicolor/1024x1024/apps/jcode-desktop.png

    # Pin JCODE_BIN to the matching Nix-packaged jcode CLI so the app never falls back
    # to ~/.local/bin/jcode or mutates itself. poppler-utils is appended for PDF previews.
    makeWrapper $out/libexec/jcode-desktop/jcode-desktop $out/bin/jcode-desktop \
      --set-default JCODE_BIN ${jcode}/bin/jcode \
      --set-default JCODE_NO_AUTO_UPDATE 1 \
      --set-default JCODE_NO_TELEMETRY 1 \
      --set-default JCODE_BROWSER_AUTO_UPDATE 0 \
      --set-default JCODE_BROWSER_AUTOLAUNCH 0 \
      --suffix PATH : ${lib.makeBinPath [ poppler-utils ]}

    # Icon= by file path: the dock otherwise upscales a small theme icon.
    install -Dm644 packaging/linux/jcode.desktop $out/share/applications/jcode-desktop.desktop
    substituteInPlace $out/share/applications/jcode-desktop.desktop \
      --replace-fail 'Exec=jcode-desktop' "Exec=$out/bin/jcode-desktop" \
      --replace-fail 'Icon=jcode' "Icon=$out/share/icons/hicolor/1024x1024/apps/jcode-desktop.png"
  '';

  meta = {
    description = "Native desktop client for jcode";
    homepage = "https://github.com/1jehuang/jcode-desktop";
    license = lib.licenses.mit;
    mainProgram = "jcode-desktop";
    platforms = [ "x86_64-linux" ];
  };
}
