# The rice Cargo workspace (../../rice): bin/rice (CLI), bin/rice-shell, bin/rice-lock.
#
# Built with crane so the (huge) dependency graph, including gpui from the Zed git
# repo, is compiled once in `cargoArtifacts` and reused when only workspace sources
# change. Git dependencies are vendored straight from Cargo.lock.
{
  lib,
  craneLib,
  pkg-config,
  cmake,
  clang,
  mold,
  patchelf,
  wayland,
  libxkbcommon,
  fontconfig,
  freetype,
  vulkan-loader,
  libpulseaudio,
  pam,
  dbus,
  openssl,
  zstd,
  libclang,
}:

let
  root = ../../rice;

  # cleanCargoSource keeps *.rs/Cargo.*/etc; the workspace also needs its design
  # tokens, embedded assets and vendored crates at build time.
  extraFilter = path: _type:
    builtins.match ".*/(tokens|assets|vendor)(/.*)?$" path != null;
  src = lib.cleanSourceWith {
    src = root;
    filter = path: type: (extraFilter path type) || (craneLib.filterCargoSources path type);
    name = "rice-source";
  };

  # Libraries gpui/winit/wgpu dlopen at run time. They are put in the RUNPATH of the
  # binaries (patchelf below) instead of an LD_LIBRARY_PATH wrapper: the shell
  # launches user apps and the variable would leak into every one of them.
  dlopenLibs = [
    wayland
    libxkbcommon
    vulkan-loader
    fontconfig
  ];

  commonArgs = {
    pname = "rice";
    inherit src;
    strictDeps = true;

    nativeBuildInputs = [
      pkg-config
      cmake
      clang
      mold
      patchelf
    ];
    buildInputs = [
      wayland
      libxkbcommon
      fontconfig
      freetype
      vulkan-loader
      libpulseaudio
      pam
      dbus
      openssl
      zstd
    ];

    LIBCLANG_PATH = "${libclang.lib}/lib";
  };

  cargoArtifacts = craneLib.buildDepsOnly commonArgs;
in
craneLib.buildPackage (commonArgs // {
  inherit cargoArtifacts;
  doCheck = false;

  postFixup = ''
    for bin in $out/bin/*; do
      [ -f "$bin" ] && [ -x "$bin" ] || continue
      patchelf --add-rpath ${lib.makeLibraryPath dlopenLibs} "$bin" 2>/dev/null || true
    done
  '';

  meta = {
    description = "rice: Wayland desktop shell, lock screen and CLI for the niri fork";
    mainProgram = "rice";
    platforms = [ "x86_64-linux" ];
  };
})
