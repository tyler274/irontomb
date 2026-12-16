#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

tier=touched
lane=all
while (($#)); do
  case $1 in
    --tier) tier=${2:?missing tier}; shift 2 ;;
    --tier=*) tier=${1#*=}; shift ;;
    --lane) lane=${2:?missing lane}; shift 2 ;;
    *) echo 'Usage: scripts/dev-check.sh [--tier touched|pre-commit|full] [--lane host|wasm|all]' >&2; exit 2 ;;
  esac
done
case $tier in touched|pre-commit|full) ;; *) exit 2 ;; esac
case $lane in host|wasm|all) ;; *) exit 2 ;; esac

if [[ $tier == full ]]; then
  scope=workspace
elif [[ -n ${CI_SCOPE:-} ]]; then
  scope=$CI_SCOPE
else
  scope=$(python3 scripts/ci_scope.py)
fi
printf 'tier=%s lane=%s scope=%s\n' "$tier" "$lane" "$scope"
if [[ $lane == all ]]; then
  python3 -B -m unittest discover -s scripts -p 'test_*.py'
  if [[ $scope == docs ]]; then exit 0; fi
fi
packages=()
if [[ $scope == workspace ]]; then
  packages=(--workspace)
else
  read -ra names <<< "$scope"
  for name in "${names[@]}"; do
    case $name in core|store|mcp|web) packages+=(-p "irontomb-$name") ;; *) exit 2 ;; esac
  done
  ((${#packages[@]})) || exit 2
fi

# The default path belongs to this worktree, never a sibling checkout.
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}
export CARGO_INCREMENTAL=${CARGO_INCREMENTAL:-1}
if [[ -z ${CI:-} && -z ${RUSTFLAGS:-} && $(uname) == Linux ]] && command -v mold >/dev/null; then
  host=$(rustc -vV | awk '/^host:/ {print $2}')
  flag="CARGO_TARGET_${host^^}_RUSTFLAGS"
  flag=${flag//-/_}
  export "$flag=${!flag:--C link-arg=-fuse-ld=mold}"
fi

if [[ $lane != wasm ]]; then
  if [[ $tier != touched ]]; then cargo fmt --all -- --check; fi
  cargo clippy --locked "${packages[@]}" --all-targets -- -D warnings
  if command -v cargo-nextest >/dev/null; then
    cargo nextest run --locked "${packages[@]}" --no-tests=pass
    # Cargo rejects --doc when the whole selection is binary-only.
    if [[ $scope == workspace || " $scope " == *' core '* || " $scope " == *' store '* ]]; then
      cargo test --locked "${packages[@]}" --doc
    fi
  else
    cargo test --locked "${packages[@]}"
  fi
fi
if [[ $lane == wasm || ( $lane == all && ( $scope == workspace || " $scope " == *' web '* ) ) ]]; then
  wasm=(--locked --target wasm32-unknown-unknown -p irontomb-core -p irontomb-web)
  cargo clippy "${wasm[@]}" -- -D warnings
  cargo build "${wasm[@]}"
fi
