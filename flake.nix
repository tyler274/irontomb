{
  description = "Irontomb development environments";
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay.url = "github:oxalica/rust-overlay";
    rust-overlay.inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs = { nixpkgs, rust-overlay, ... }:
    let
      eachSystem = nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" "x86_64-darwin" ];
      packages = system: import nixpkgs { inherit system; overlays = [ rust-overlay.overlays.default ]; };
    in {
      devShells = eachSystem (system:
        let
          pkgs = packages system;
          rust = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
          linux = pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux;
          shell = toolchain: extras: pkgs.mkShell {
            packages = [ toolchain pkgs.git pkgs.python3 pkgs.cargo-nextest pkgs.pkg-config pkgs.sqlite ]
              ++ linux [ pkgs.mold ] ++ extras;
          };
        in rec {
          default = agent;
          agent = shell rust [];
          web = shell rust [ pkgs.trunk pkgs.wasm-bindgen-cli ];
          desktop = shell rust (with pkgs; [ trunk cargo-tauri wasm-bindgen-cli ]
            ++ linux [ gtk3 webkitgtk_4_1 librsvg libayatana-appindicator openssl ]);
          verifier = shell rust [ pkgs.z3 ];
          fuzz = shell (pkgs.rust-bin.selectLatestNightlyWith (toolchain: toolchain.minimal))
            [ pkgs.cargo-fuzz pkgs.clang ];
        });
      checks = eachSystem (system:
        let pkgs = packages system; in {
          selector = pkgs.runCommand "irontomb-selector" { nativeBuildInputs = [ pkgs.python3 ]; } ''
            cp ${./scripts/ci_scope.py} ci_scope.py
            cp ${./scripts/test_ci_scope.py} test_ci_scope.py
            python3 -m unittest test_ci_scope
            touch "$out"
          '';
        });
    };
}
