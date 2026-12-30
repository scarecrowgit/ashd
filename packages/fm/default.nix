# ashd-fm: keyboard-first GPUI file manager (flake input `fm-src`, a plain git checkout of
# github:scarecrowgit/ashd-fm; the Nix attribute stays `fm`). Replaces packaging/install.sh
# and the package half of packaging/integrate.sh; the system half (default handler, portal,
# niri rule) lives in modules/desktop/files.nix.
{
  lib,
  rustPlatform,
  src,
  pkg-config,
  cmake,
  clang,
  mold,
  makeWrapper,
  wayland,
  libxkbcommon,
  vulkan-loader,
  fontconfig,
  freetype,
  openssl,
  zstd,
  libx11,
  libxcb,
  libgit2,
  libclang,
  libarchive,
}:

let
  # shell.nix `libs`: gpui dlopens the first four at runtime, the rest are linked.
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
    libgit2
  ];
in
rustPlatform.buildRustPackage {
  pname = "ashd-fm";
  version = "0.1.0";
  inherit src;

  # All dependencies come from crates.io; gpui (vendor/gpui, with the Wayland external
  # drag source) and xattr (vendor/xattr) are [patch.crates-io] path dependencies, which
  # carry no `source` in Cargo.lock and need no outputHashes.
  cargoLock.lockFile = "${src}/Cargo.lock";

  nativeBuildInputs = [
    pkg-config
    cmake
    clang
    mold
    makeWrapper
    rustPlatform.bindgenHook
  ];
  buildInputs = runtimeLibs;
  LIBCLANG_PATH = "${libclang.lib}/lib";

  doCheck = false;

  # Window title "File Manager — <dir>" (and "<picker> — File Manager"); see the .desktop Name below.
  postPatch = ''
    substituteInPlace src/app.rs \
      --replace-fail '"ashd-fm — {}"' '"File Manager — {}"' \
      --replace-fail '"{} — fm"' '"{} — File Manager"'
  '';

  postInstall = ''
    # Same wrapper install.sh generated: the dlopen'd libs are not in any RUNPATH.
    # (ashd-fm launches nothing that inherits it except pkexec/xdg-open helpers.)
    # Archive extraction ("e") uses 7z/7zz/unrar/bsdtar/unzip, whichever is on PATH; bsdtar
    # (libarchive) handles zip, 7z and rar, so it is appended as a fallback (--suffix: a
    # tool already on the user's PATH wins). The terminal for "open terminal here" comes
    # from $TERMINAL or the user's installed terminal, never from this package.
    wrapProgram $out/bin/ashd-fm \
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtimeLibs} \
      --suffix PATH : ${lib.makeBinPath [ libarchive ]}

    # Muscle memory: `fm` still starts the file manager.
    ln -s ashd-fm $out/bin/fm

    install -Dm644 packaging/ashd-fm.desktop $out/share/applications/ashd-fm.desktop
    # Shown as "File Manager" in launchers; the binary, app-id and .desktop id stay ashd-fm.
    substituteInPlace $out/share/applications/ashd-fm.desktop --replace-fail "Name=ashd-fm" "Name=File Manager"
    mkdir -p $out/share/icons
    cp -r packaging/hicolor $out/share/icons/hicolor

    # "Show in folder" from browsers and chat apps (org.freedesktop.FileManager1);
    # picked up through services.dbus.packages.
    mkdir -p $out/share/dbus-1/services
    cat > $out/share/dbus-1/services/org.freedesktop.FileManager1.service <<SERVICE
    [D-BUS Service]
    Name=org.freedesktop.FileManager1
    Exec=$out/bin/ashd-fm --dbus-service
    SERVICE
  '';

  meta = {
    description = "Keyboard-first file manager for Wayland (GPUI)";
    mainProgram = "ashd-fm";
    platforms = [ "x86_64-linux" ];
  };
}
