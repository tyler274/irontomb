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
    CARGO_TARGET_DIR="$fixture/shared" nix develop .#agent -c bash -ec '
      test "$CARGO_TARGET_DIR" = "$PWD/target"
      test "$CARGO_INCREMENTAL" = 1
      scripts/dev-check.sh --tier full --lane "$1"
    ' bash "$lane"
    test -d target
  )
done
test ! -e "$fixture/shared"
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
