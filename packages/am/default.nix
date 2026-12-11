# ashd-am: activity monitor (htop + btop with history), GPUI. Flake input `am-src`, a plain
# checkout of the ashd-am repo; the Nix attribute is `am`. Modelled on packages/fm.
{
  lib,
  rustPlatform,
  src,
  pkg-config,
  cmake,
  clang,
  mold,
  wayland,
  libxkbcommon,
  vulkan-loader,
  fontconfig,
  freetype,
  openssl,
  zstd,
  libx11,
  libxcb,
  libclang,
  hwdata,
  strace,
}:

let
  # shell.nix `libs`. gpui dlopens wayland / xkbcommon / vulkan / fontconfig at runtime;
  # they go into the binary's RUNPATH below instead of an LD_LIBRARY_PATH wrapper, so
  # nothing the app spawns (strace, pkexec) inherits them.
  runtimeLibs = [
    wayland
    libxkbcommon
    vulkan-loader
    fontconfig
    freetype
    openssl
    zstd
    libx11
    libxcb
  ];
in
rustPlatform.buildRustPackage {
  pname = "ashd-am";
  version = "0.1.0";
  inherit src;

  # crates.io only; xattr (vendor/xattr) is a [patch.crates-io] path dependency without a
  # `source` in Cargo.lock, so no outputHashes are needed.
  cargoLock.lockFile = "${src}/Cargo.lock";

  nativeBuildInputs = [
    pkg-config
    cmake
    clang
    mold
    rustPlatform.bindgenHook
  ];
  buildInputs = runtimeLibs;
  LIBCLANG_PATH = "${libclang.lib}/lib";

  # Baked in with option_env!: GPU marketing names and the strace the detail panel runs.
  ASHD_AM_PCI_IDS = "${hwdata}/share/hwdata/pci.ids";
  ASHD_AM_STRACE = "${strace}/bin/strace";

  # The tests read the live /proc of the build sandbox; they run in the dev shell instead.
  doCheck = false;

  postFixup = ''
    patchelf --add-rpath ${lib.makeLibraryPath runtimeLibs} $out/bin/ashd-am
  '';

  postInstall = ''
    install -Dm644 packaging/ashd-am.desktop $out/share/applications/ashd-am.desktop
    install -Dm644 packaging/ashd-am.svg $out/share/icons/hicolor/scalable/apps/ashd-am.svg
  '';

  meta = {
    description = "Activity monitor for Wayland: htop and btop, with history (GPUI)";
    mainProgram = "ashd-am";
    license = lib.licenses.mit;
    platforms = [ "x86_64-linux" ];
  };
}
