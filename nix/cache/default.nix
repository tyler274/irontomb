# Locked Cargo vendor tree for offline CI. crane's split dependency builds remain
# in flake.nix; this path only records the crates.io closure from Cargo.lock.
{ pkgs }:
pkgs.runCommand "irontomb-cargo-vendor" { } ''
  test -d ${./vendor}
  test -f ${./config.toml}
  test -f ${./Cargo.lock.sha256}
  mkdir -p "$out"
  cp -R ${./vendor} "$out/vendor"
  cp ${./config.toml} "$out/config.toml"
  cp ${./Cargo.lock.sha256} "$out/Cargo.lock.sha256"
''
