#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if (( $# > 1 )) || [[ $# == 1 && $1 != --self-test ]]; then
  echo 'usage: scripts/run-loom.sh [--self-test]' >&2
  exit 2
fi
ulimit -c 0
if [[ ${1:-} == --self-test ]]; then
  timeout -k 5 30 python3 verification/loom/test_runner.py
fi
# The host need not have a C linker. Bound shell setup and compilation too.
timeout -k 5 300 nix develop .#agent -c python3 verification/loom/run.py "$@"
