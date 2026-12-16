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

# Pin local artifacts and intermediates before even the scope selector runs Cargo.
# CI owns its cache paths and incremental policy.
if [[ -z ${CI:-} ]]; then
  export CARGO_TARGET_DIR="$PWD/target"
  export CARGO_BUILD_BUILD_DIR="$CARGO_TARGET_DIR"
  export CARGO_INCREMENTAL=${CARGO_INCREMENTAL:-1}
fi

if [[ $tier == full ]]; then
  scope=workspace
elif [[ -n ${CI_SCOPE:-} ]]; then
  scope=$CI_SCOPE
else
  scope=$(python3 scripts/ci_scope.py)
fi
printf 'tier=%s lane=%s scope=%s\n' "$tier" "$lane" "$scope"
run() {
  printf '==> %s\n' "$1"
  shift
  "$@"
}
if [[ $lane == all ]]; then
  run selector env PYTHONPATH=scripts python3 -B -m unittest test_ci_scope
  run skills python3 scripts/check_skills.py
  run privacy python3 scripts/check_public.py
  if [[ $tier != touched ]]; then
    run scripts python3 -B -m unittest discover -s scripts -p 'test_*.py'
  fi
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

if [[ -z ${CI:-} && -z ${RUSTFLAGS:-} && $(uname) == Linux ]] && command -v mold >/dev/null; then
  host=$(rustc -vV | awk '/^host:/ {print $2}')
  flag="CARGO_TARGET_${host^^}_RUSTFLAGS"
  flag=${flag//-/_}
  export "$flag=${!flag:--C link-arg=-fuse-ld=mold}"
fi

if [[ $lane != wasm ]]; then
  if [[ $tier != touched ]]; then run format cargo fmt --all -- --check; fi
  run core-safety cargo clippy --locked -p irontomb-core --all-targets -- -F unsafe-code
  run host-lint cargo clippy --locked "${packages[@]}" --all-targets -- -D warnings
  # The standalone web binary has no native tests. Exercise its core dependency.
  if [[ $scope == web ]]; then packages+=(-p irontomb-core); fi
  if [[ -n ${CI:-} ]] && ! command -v cargo-nextest >/dev/null; then
    # The rustup-only CI lane has no nextest installation.
    run host-test cargo test --locked "${packages[@]}"
  else
    run host-test cargo nextest run --locked "${packages[@]}" --no-tests=fail
    if [[ $scope == workspace || " $scope " == *' core '* || " $scope " == *' store '* ]]; then
      run doctest cargo test --locked "${packages[@]}" --doc
    fi
  fi
fi
if [[ $lane == wasm || ( $lane == all && ( $scope == workspace || " $scope " == *' web '* ) ) ]]; then
  wasm=(--locked --target wasm32-unknown-unknown -p irontomb-core -p irontomb-web)
  run wasm-lint cargo clippy "${wasm[@]}" -- -D warnings -F unsafe-code
  run wasm-build cargo build "${wasm[@]}"
fi
