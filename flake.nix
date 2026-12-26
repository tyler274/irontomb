{
  description = "Irontomb development environments";
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    crane.url = "github:ipetkov/crane";
    rust-overlay.url = "github:oxalica/rust-overlay";
    rust-overlay.inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs =
    {
      nixpkgs,
      rust-overlay,
      crane,
      ...
    }:
    let
      eachSystem = nixpkgs.lib.genAttrs [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
        "x86_64-darwin"
      ];
      packages =
        system:
        import nixpkgs {
          inherit system;
          overlays = [ rust-overlay.overlays.default ];
        };
    in
    {
      devShells = eachSystem (
        system:
        let
          pkgs = packages system;
          rust = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
          linux = pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux;
          shell =
            toolchain: extras:
            pkgs.mkShell {
              packages = [
                toolchain
                pkgs.git
                pkgs.python3
              ]
              ++ extras;
              shellHook = ''
                export CARGO_TARGET_DIR="$PWD/target"
                export CARGO_BUILD_BUILD_DIR="$CARGO_TARGET_DIR"
                export CARGO_INCREMENTAL="''${CARGO_INCREMENTAL:-1}"
              '';
            };
        in
        rec {
          default = agent;
          agent = shell rust ([ pkgs.cargo-nextest ] ++ linux [ pkgs.mold ]);
          web = shell rust [
            pkgs.trunk
            pkgs.wasm-bindgen-cli
          ];
          desktop = shell rust (
            with pkgs;
            [
              trunk
              cargo-tauri
              wasm-bindgen-cli
              pkg-config
              sqlite
            ]
            ++ linux [
              gtk3
              webkitgtk_4_1
              librsvg
              libayatana-appindicator
              openssl
            ]
          );
          verifier = shell rust [ pkgs.z3 ];
          fuzz = shell (pkgs.rust-bin.selectLatestNightlyWith (toolchain: toolchain.minimal)) [
            pkgs.cargo-fuzz
            pkgs.clang
          ];
        }
      );
      packages = eachSystem (
        system:
        let
          pkgs = packages system;
          rust = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
          craneLib = (crane.mkLib pkgs).overrideToolchain rust;
          source = pkgs.lib.fileset.toSource {
            root = ./.;
            fileset = pkgs.lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              (craneLib.fileset.commonCargoSources ./crates)
              (craneLib.fileset.commonCargoSources ./apps/web)
              (craneLib.fileset.commonCargoSources ./apps/mcp)
            ];
          };
          mcpPkg = craneLib.buildPackage {
            pname = "irontomb-mcp";
            version = "0.1.0";
            src = source;
            cargoExtraArgs = "--locked -p irontomb-mcp";
            doCheck = false;
            meta = {
              description = "IronTomb local MCP server for work-item, project, and forge integration";
              mainProgram = "irontomb-mcp";
              platforms = pkgs.lib.platforms.unix;
            };
          };
          webPkg = craneLib.buildPackage {
            pname = "irontomb-web";
            version = "0.1.0";
            src = source;
            CARGO_BUILD_TARGET = "wasm32-unknown-unknown";
            cargoExtraArgs = "--locked -p irontomb-web";
            doCheck = false;
            meta = {
              description = "IronTomb Leptos CSR web application (wasm32-unknown-unknown)";
              platforms = pkgs.lib.platforms.unix;
            };
          };
        in
        {
          default = mcpPkg;
          irontomb-mcp = mcpPkg;
          irontomb-web = webPkg;
        }
      );
      checks = eachSystem (
        system:
        let
          pkgs = packages system;
          rust = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
          craneLib = (crane.mkLib pkgs).overrideToolchain rust;
          source =
            extra:
            pkgs.lib.fileset.toSource {
              root = ./.;
              fileset = pkgs.lib.fileset.unions (
                [
                  ./Cargo.toml
                  ./Cargo.lock
                  (craneLib.fileset.commonCargoSources ./crates)
                  (craneLib.fileset.commonCargoSources ./apps/web)
                  (craneLib.fileset.commonCargoSources ./apps/mcp)
                ]
                ++ extra
              );
            };
          common = {
            pname = "irontomb";
            version = "workspace";
            src = source [ ];
            CARGO_PROFILE = "dev";
            doCheck = false;
          };
          host = common // {
            # Only the embedded adapter and synthetic fixtures, never export directories.
            src = source [
              ./crates/linear-export/src/transport.py
              ./tests/linear/export/capture.rs
              ./tests/linear/export/transport.py
              ./tests/linear/identity/map.rs
              ./tests/browser/storage/previous_schema_v1.json
              ./tests/service/auth/auth.rs
              ./tests/browser/board/fixture.json
              ./tests/mcp/smoke/mod.rs
            ];
            cargoExtraArgs = "--locked --workspace --all-targets";
          };
          wasm = common // {
            CARGO_BUILD_TARGET = "wasm32-unknown-unknown";
            cargoExtraArgs = "--locked -p irontomb-core -p irontomb-web";
          };
          check =
            args: name: command:
            craneLib.mkCargoDerivation (
              args
              // {
                pname = "irontomb-${name}";
                cargoArtifacts = craneLib.buildDepsOnly args;
                buildPhaseCargoCommand = command;
                installPhaseCommand = "touch $out";
                doInstallCargoArtifacts = false;
              }
            );
          required = [
            "selector"
            "host-lint"
            "host-test"
            "wasm-lint"
            "wasm-build"
          ];
          jobs = {
            host-lint = check host "host-lint" ''
              cargo clippy --locked -p irontomb-core --all-targets -- -F unsafe-code
              cargo clippy ${host.cargoExtraArgs} -- -D warnings
            '';
            host-test = check host "host-test" ''
              export PATH="${pkgs.lib.makeBinPath [ pkgs.python3 ]}:$PATH"
              set -o pipefail
              ${pkgs.cargo-nextest}/bin/cargo-nextest nextest run --locked --workspace \
                --no-tests=fail --status-level pass --color never 2>&1 | tee nextest.log
              # A nonempty workspace suite can still silently omit the Python-backed test.
              grep -Eq 'PASS .*irontomb-linear-export .*tests::synthetic_https_headers_and_redirects$' nextest.log
              cargo test --locked --workspace --doc
            '';
            wasm-lint = check wasm "wasm-lint" ''
              cargo clippy ${wasm.cargoExtraArgs} -- -D warnings -F unsafe-code
            '';
            wasm-build = check wasm "wasm-build" "cargo build ${wasm.cargoExtraArgs}";
            selector = pkgs.runCommand "irontomb-selector" { nativeBuildInputs = [ pkgs.python3 ]; } ''
              cp ${./scripts/ci_scope.py} ci_scope.py
              cp ${./scripts/test_ci_scope.py} test_ci_scope.py
              python3 -m unittest test_ci_scope
              touch "$out"
            '';
          };
        in
        assert pkgs.lib.assertMsg (builtins.all (
          name: builtins.hasAttr name jobs
        ) required) "Missing required Irontomb check";
        jobs
      );
    };
}
