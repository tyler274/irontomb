#!/usr/bin/env bash
# Run from the repository root against a committed revision, with Nix available.
set -euo pipefail
mkdir -p target
fixture=$(mktemp -d "$PWD/target/tier-test.XXXXXXXX")
cleanup() {
  for lane in host wasm; do
    if [[ -f $fixture/$lane/.git ]]; then git worktree remove --force "$fixture/$lane"; fi
  done
  rmdir "$fixture"
}
trap cleanup EXIT

for lane in host wasm; do
  git worktree add --quiet --detach "$fixture/$lane" HEAD
  (
    cd "$fixture/$lane"
    test ! -e target
    unset CI
    shared="$fixture/host/target/shared"
    export CARGO_TARGET_DIR="$shared" CARGO_BUILD_TARGET_DIR="$shared"
    export CARGO_BUILD_BUILD_DIR="$shared-build"
    nix develop .#agent -c bash -es -- "$lane" "$shared" <<'BASH'
      check_dirs() {
        command cargo metadata --locked --no-deps --format-version 1 | python3 -c '
import json, pathlib, sys
metadata = json.load(sys.stdin)
expected = str(pathlib.Path.cwd() / "target")
for key in ("target_directory", "build_directory"):
    if metadata[key] != expected:
        sys.exit(f"{key}: expected {expected}, got {metadata[key]}")'
      }
      check_dirs
      test "$CARGO_INCREMENTAL" = 1
      # Reintroduce the overrides after shell entry, then inspect Cargo inside dev-check.
      cargo() { check_dirs || return 1; command cargo "$@"; }
      export -f check_dirs cargo
      CARGO_TARGET_DIR="$2" CARGO_BUILD_TARGET_DIR="$2" CARGO_BUILD_BUILD_DIR="$2-build" \
        scripts/dev-check.sh --tier full --lane "$1"
BASH
    test -d target
  )
done
test ! -e "$fixture/host/target/shared"
test ! -e "$fixture/host/target/shared-build"
test -s "$fixture/wasm/target/wasm32-unknown-unknown/debug/irontomb-web.wasm"

# Mutate only disposable tracked files. Require the intended error, not just nonzero.
(
  cd "$fixture/host"
  python3 - <<'PY'
from pathlib import Path
lib = Path('crates/core/src/lib.rs')
lib.write_text(lib.read_text().replace('#![forbid(unsafe_code)]', 'pub unsafe fn sentinel() {}'))
PY
  if nix develop .#agent -c scripts/dev-check.sh --tier touched --lane host >target/unsafe.log 2>&1; then
    exit 1
  fi
  grep -F 'declaration of an `unsafe` function' target/unsafe.log
  python3 - <<'PY'
from pathlib import Path
flake = Path('flake.nix')
flake.write_text(flake.read_text().replace('wasm-lint = check', 'omitted = check'))
PY
  if nix flake check --no-build >target/missing.log 2>&1; then exit 1; fi
  grep -F 'Missing required Irontomb check' target/missing.log
)
