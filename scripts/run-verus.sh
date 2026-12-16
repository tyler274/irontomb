#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
version=0.2026.12.13.c2ee748
verus=${VERUS_BIN:-${XDG_CACHE_HOME:-$HOME/.cache}/irontomb/verus/$version/verus-x86-linux/verus}
if [[ ! -x $verus ]]; then
  echo "Set VERUS_BIN to the Verus $version executable" >&2
  exit 1
fi
export RUSTUP_TOOLCHAIN=1.100.1
if [[ $(uname) == Linux ]]; then
  export LD_LIBRARY_PATH="$(rustup which rustc | xargs dirname)/../lib:$(dirname "$(cc -print-file-name=libstdc++.so.6)"):${LD_LIBRARY_PATH:-}"
fi
"$verus" --version | grep -F "Version: $version"
report=$("$verus" --crate-type=lib verification/verus/board.rs)
printf '%s\n' "$report"
grep -Eq '(^| )2 verified, 0 errors' <<< "$report"
