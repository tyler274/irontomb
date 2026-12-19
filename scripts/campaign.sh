#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

# Host interpreters and cargo-fuzz are optional. Re-enter the pinned fuzz shell
# rather than skipping a missing tool.
if ! command -v python3 >/dev/null 2>&1 || ! command -v cargo >/dev/null 2>&1 || ! command -v cargo-fuzz >/dev/null 2>&1; then
  if command -v nix >/dev/null 2>&1; then
    exec nix develop .#fuzz -c "$0" "$@"
  fi
  echo 'campaign requires python3, cargo and cargo-fuzz (or nix develop .#fuzz)' >&2
  exit 2
fi

exec python3 -IB verification/faults/run.py "$@"
