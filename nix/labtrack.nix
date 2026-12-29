{
  lib,
  stdenv,
  makeRustPlatform,
  rust-bin,
  pkg-config,
  makeWrapper,
  openssl,
  libxkbcommon,
  wayland,
  vulkan-loader,
  libGL,
  xorg,
}:

let
  # The toolchain the repository asks for, read from the file that asks for it. GPUI follows the
  # latest stable Rust and nixpkgs is usually a version or two behind, so taking whatever rustc
  # nixpkgs happens to carry would break at some point for a reason nobody would guess from the
  # error.
  toolchain = rust-bin.fromRustupToolchainFile ../rust-toolchain.toml;

  rustPlatform = makeRustPlatform {
    cargo = toolchain;
    rustc = toolchain;
  };

  # Loaded by name while running, not linked, so nothing puts them in the binary's rpath and the
  # wrapper below has to. Checked against the binary rather than guessed: labtrack dlopens
  # libwayland-client.so.0, libwayland-egl.so.1 and libxkbcommon.so.0, and reaches Vulkan through
  # wgpu, which opens libvulkan.so.1.
  atRuntime = [
    libxkbcommon
    wayland
    vulkan-loader
    libGL
    xorg.libX11
    xorg.libXcursor
    xorg.libXi
    xorg.libXrandr
    xorg.libxcb
  ];
in

rustPlatform.buildRustPackage {
  pname = "labtrack";
  version = (lib.importTOML ../Cargo.toml).workspace.package.version;

  src = lib.cleanSourceWith {
    src = ../.;
    # The build script walks library/modules and bakes what it finds into the binary, so that tree
    # has to come along; target/ and the dotfiles only make the source hash change for no reason.
    filter =
      path: type:
      let
        name = baseNameOf path;
      in
      !(lib.hasPrefix "." name || name == "target" || name == "result");
  };

  cargoLock.lockFile = ../Cargo.lock;

  nativeBuildInputs = [
    pkg-config
    makeWrapper
  ];

  buildInputs = [
    openssl
    libxkbcommon
    xorg.libxcb
    xorg.libXau
    xorg.libXdmcp
  ];

  # The app's own tests open windows through GPUI's test harness and the server's want a PostgreSQL
  # to point LABTRACK_PG at; a sandboxed build has neither, and tests that quietly skip are worse
  # than tests that are honestly not run here. The build workflow runs the suite on three platforms.
  doCheck = false;

  postFixup = ''
    wrapProgram $out/bin/labtrack \
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath atRuntime}
  '';

  meta = {
    description = "The lab's experiments, on the bench and on the laptop";
    homepage = "https://github.com/tshanebuckley/labtrack";
    license = lib.licenses.mit;
    mainProgram = "labtrack";
    platforms = lib.platforms.linux;
  };
}
