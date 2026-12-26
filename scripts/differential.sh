#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ ${1:-} == --suite ]]; then
  suite=${2:?missing suite}
  shift 2
  case $suite in
    work_items) exec python3 -IB tests/parity/work_items/run.py "$@" ;;
    *) echo "unknown suite: $suite" >&2; exit 2 ;;
  esac
fi
exec python3 -IB verification/differential/run.py "$@"
