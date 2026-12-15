{
  description = "Glimp development shell";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    { nixpkgs, rust-overlay, ... }:
    let
      systems = [ "aarch64-darwin" ];
      forEachSystem =
        f:
        nixpkgs.lib.genAttrs systems (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ rust-overlay.overlays.default ];
            }
          )
        );
    in
    {
      devShells = forEachSystem (pkgs: {
        # Compile and link with Xcode's clang and SDK, as rustup and CI do. The toolchain pulls
        # in Nix's clang wrapper, which links against /nix/store libraries a shipped Glimp.app
        # can't load on another Mac, so cargo and the cc crate are pointed at /usr/bin instead.
        default = pkgs.mkShellNoCC {
          CC = "/usr/bin/clang";
          CXX = "/usr/bin/clang++";
          CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER = "/usr/bin/clang";

          packages = [
            # The same toolchain rustup installs, read from rust-toolchain.toml.
            ((pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml).override {
              extensions = [
                "clippy"
                "rustfmt"
                "rust-src"
                "rust-analyzer"
              ];
            })
            pkgs.cargo-audit
          ];
        };
      });

      formatter = forEachSystem (pkgs: pkgs.nixfmt-rfc-style);
    };
}
