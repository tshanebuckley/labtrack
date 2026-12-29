{
  description = "labtrack — the lab's experiments, on the bench and on the laptop";

  # Nothing here pins a version of labtrack. The version comes from Cargo.toml, which is the same
  # file the build workflow checks against the tag, so a release and this flake cannot disagree
  # about what they are. A hand-written version here would be a second place to remember, and the
  # one that gets forgotten.

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    { self, nixpkgs, rust-overlay }:
    let
      lib = nixpkgs.lib;

      # Linux only. GPUI builds on macOS too, but a Nix build there needs the Apple frameworks and
      # nobody has tried it; saying so is better than offering something that fails on first use.
      systems = [ "x86_64-linux" "aarch64-linux" ];

      forEachSystem =
        f:
        lib.genAttrs systems (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ (import rust-overlay) ];
            }
          )
        );
    in
    {
      packages = forEachSystem (pkgs: rec {
        labtrack = pkgs.callPackage ./nix/labtrack.nix { };
        default = labtrack;
      });

      apps = forEachSystem (pkgs: rec {
        labtrack = {
          type = "app";
          program = "${self.packages.${pkgs.system}.labtrack}/bin/labtrack";
        };
        default = labtrack;
      });

      # For working on labtrack rather than using it: the pinned toolchain, what it links against,
      # and a PostgreSQL to point LABTRACK_PG at so the server's tests do more than skip.
      devShells = forEachSystem (pkgs: {
        default = pkgs.callPackage ./nix/shell.nix { };
      });

      formatter = forEachSystem (pkgs: pkgs.nixfmt-rfc-style);
    };
}
