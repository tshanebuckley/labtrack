{
  mkShell,
  lib,
  rust-bin,
  pkg-config,
  openssl,
  postgresql,
  libxkbcommon,
  wayland,
  vulkan-loader,
  libGL,
  xorg,
}:

let
  toolchain = rust-bin.fromRustupToolchainFile ../rust-toolchain.toml;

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

mkShell {
  packages = [
    toolchain
    pkg-config
    openssl
    # For the server's tests, and for looking at what they left behind.
    postgresql
  ]
  ++ atRuntime;

  # cargo run builds an unwrapped binary, so the libraries it opens by name have to be findable
  # the same way the wrapper makes them findable in the built package.
  LD_LIBRARY_PATH = lib.makeLibraryPath atRuntime;

  shellHook = ''
    echo "labtrack: cargo build, cargo test, cargo clippy --workspace --all-targets"
    echo "the server's tests only run with LABTRACK_PG set; without it they skip."
  '';
}
