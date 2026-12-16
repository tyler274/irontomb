#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
# verus-lang/verus release/0.2026.12.13.c2ee748, x86-linux.zip SHA256:
# 89abcab3d7c28414c3f6b8a438e67a5d1f45d4432e67a6f565130be60d76e865
# Clean checkout (x86_64 Linux; Nix flakes, gh, rustup and unzip on PATH):
#   rustup toolchain install 1.100.1 --profile minimal
#   gh release download release/0.2026.12.13.c2ee748 -R verus-lang/verus \
#     -p '*x86-linux.zip' -D target/verus
#   (cd target/verus && printf '%s  %s\n' \
#     89abcab3d7c28414c3f6b8a438e67a5d1f45d4432e67a6f565130be60d76e865 \
#     verus-0.2026.12.13.c2ee748-x86-linux.zip | sha256sum -c && \
#     unzip verus-0.2026.12.13.c2ee748-x86-linux.zip)
#   VERUS_BIN=$PWD/target/verus/verus-x86-linux/verus nix develop .#verifier -c scripts/run-verus.sh
# The shell supplies compiler libraries, not Verus. Trust the checked archive
# or an equivalent installation supplied via VERUS_BIN; never run untrusted binaries.
version=0.2026.12.13.c2ee748
verus=${VERUS_BIN:-${XDG_CACHE_HOME:-$HOME/.cache}/irontomb/verus/$version/verus-x86-linux/verus}
if [[ -z ${VERUS_BIN:-} && ! -x $verus ]]; then
  verus=$PWD/target/verus/verus-x86-linux/verus
fi
if [[ ! -x $verus ]]; then
  echo "Set VERUS_BIN to the Verus $version executable" >&2
  exit 1
fi
export RUSTUP_TOOLCHAIN=1.100.1
if [[ $(uname) == Linux ]]; then
  export LD_LIBRARY_PATH="$(rustup which rustc | xargs dirname)/../lib:$(dirname "$(cc -print-file-name=libstdc++.so.6)"):${LD_LIBRARY_PATH:-}"
fi
timeout -k 5 30 "$verus" --version | grep -Fx "  Version: $version"
verify() { timeout -k 5 120 "$verus" --crate-type=lib "$1"; }
report=$(verify verification/verus/board.rs)
printf '%s\n' "$report"
[[ $report == 'verification results:: 4 verified, 0 errors' ]]

# Mutate the same access policy, not an unrelated syntax error.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
sed 's/if allowed && row/if !allowed \&\& row/' verification/verus/board.rs > "$tmp/denied.rs"
status=0
verify "$tmp/denied.rs" > "$tmp/report" 2>&1 || status=$?
if [[ $status != 1 ]] || ! grep -Fq 'postcondition not satisfied' "$tmp/report" ||
   ! grep -Fq 'transition(row, target, old, requested, false) == old' "$tmp/report" ||
   ! grep -Fxq 'verification results:: 2 verified, 2 errors' "$tmp/report"; then
  cat "$tmp/report" >&2
  exit 1
fi
echo 'Detected inverted access control (denied transition and authorized move postconditions failed).'
