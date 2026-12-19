#!/usr/bin/env bash
# Measure cold and warm CI timings. Report observations; do not treat targets as promises.
set -euo pipefail
cd "$(dirname "$0")/.."

mode=
while (($#)); do
  case $1 in
    --cold) mode=cold; shift ;;
    --warm) mode=warm; shift ;;
    *) echo 'Usage: scripts/bench-ci.sh --cold|--warm' >&2; exit 2 ;;
  esac
done
[[ $mode == cold || $mode == warm ]] || { echo 'Usage: scripts/bench-ci.sh --cold|--warm' >&2; exit 2; }

need() {
  if ! command -v "$1" >/dev/null; then
    echo "gap: missing tool $1" >&2
    exit 1
  fi
}
need python3
need cargo
need git
need timeout
need bash

work=${IRONTOMB_BENCH_DIR:-$PWD/target/bench-ci}
export work
cache=$work/cache
report=$work/$mode.json
if [[ $mode == cold ]]; then
  # Drop stamps and build artifacts so the first sample is actually cold.
  rm -rf "$work"
  mkdir -p "$cache"
elif [[ ! -d $cache ]]; then
  echo 'gap: warm run requires a prior cold cache directory' >&2
  exit 1
fi

python3 nix/cache/keys.py --job host >/dev/null
PYTHONPATH=nix/cache python3 -B - <<'PY'
import unittest
suite = unittest.defaultTestLoader.loadTestsFromName('test_cache')
result = unittest.TextTestRunner(verbosity=1).run(suite)
if result.testsRun == 0 or result.skipped or not result.wasSuccessful():
    raise SystemExit('gap: cache tests skipped, empty, or failed')
PY

# Fixture: empty cache, repeated Rust edit, docs-only PR, untrusted fork.
python3 - <<'PY'
import json
from pathlib import Path
import sys
sys.path.insert(0, 'nix/cache')
from policy import decide

def load(name):
    data = json.loads(Path('nix/cache/fixtures', name).read_text())
    ref = data.pop('ref')
    repo = data.pop('repository')
    data.pop('name', None)
    data.pop('paths', None)
    return decide(data, ref, repo)

fork = load('fork-pr.json')
if fork['publish'] or not fork['fork']:
    raise SystemExit('untrusted fork fixture published or was not detected')
main = load('main-push.json')
if not main['publish']:
    raise SystemExit('trusted main fixture did not publish')
for name in ('empty-cache.json', 'docs-pr.json'):
    result = load(name)
    if result['publish']:
        raise SystemExit(f'{name} published a cache')
print('fixtures: empty-cache, docs-pr, fork-pr, main-push policy checks recorded')
PY

# Cold fallback: vendored crates must satisfy --offline even with an empty Actions cache.
if [[ ! -d nix/cache/vendor ]] || [[ -z $(ls -A nix/cache/vendor) ]]; then
  echo 'gap: empty vendor tree' >&2
  exit 1
fi
CARGO_NET_OFFLINE=true cargo metadata --locked --offline --format-version 1 --no-deps \
  --config nix/cache/config.toml >/dev/null

# A hung sample is a gap. 600s is above the 180s warm Rust PR comparison point.
sample_timeout=${IRONTOMB_BENCH_TIMEOUT:-600}
export work sample_timeout

time_cmd() {
  local start end log status=0
  log=$(mktemp "$work/sample.XXXXXX")
  start=$(python3 -c 'import time; print(time.perf_counter())')
  # timeout cannot exec a shell function. Export the function and work dir so
  # the child measures this bench tree and still fails closed.
  export -f "$1"
  timeout --kill-after=10 "$sample_timeout" bash -c "set -euo pipefail; $1" >"$log" 2>&1 || status=$?
  if [[ $status -eq 124 || $status -eq 137 ]]; then
    echo "gap: timeout $1" >&2
    cat "$log" >&2
    rm -f "$log"
    return 1
  fi
  if [[ $status -ne 0 ]]; then
    echo "fail:$1" >&2
    cat "$log" >&2
    rm -f "$log"
    return 1
  fi
  end=$(python3 -c 'import time; print(time.perf_counter())')
  rm -f "$log"
  python3 -c "print(round($end - $start, 3))"
}

hits=0
misses=0
first_failure=
samples_local=()
samples_docs=()
samples_rust=()

stamp_for() {
  python3 -c 'import hashlib,sys; print(hashlib.sha256(sys.argv[1].encode()).hexdigest())' "$1"
}

restore_or_miss() {
  local key=$1
  if [[ -f $cache/$(stamp_for "$key").stamp ]]; then
    hits=$((hits + 1))
    return 0
  fi
  misses=$((misses + 1))
  return 1
}

save_if_main_sim() {
  # Local benches never publish to GitHub; they only record a stamp for the warm pass.
  local key=$1
  if [[ $mode == cold || $mode == warm ]]; then
    date -u +%s > "$cache/$(stamp_for "$key").stamp"
  fi
}

run_local() {
  # dev-check.sh pins CARGO_TARGET_DIR to ./target when CI is unset. Keep this
  # measurement's artifacts out of that shared directory without editing it.
  CI=1 CARGO_TARGET_DIR="$work/local" CARGO_BUILD_BUILD_DIR="$work/local" \
    scripts/dev-check.sh --tier touched --lane host
}

run_docs() {
  python3 scripts/ci_scope.py --full >/dev/null
  python3 scripts/check_public.py
  python3 -B - <<'PY'
import unittest
suite = unittest.defaultTestLoader.discover('scripts', pattern='test_ci_scope.py')
result = unittest.TextTestRunner(verbosity=1).run(suite)
if result.testsRun == 0 or result.skipped or not result.wasSuccessful():
    raise SystemExit('gap: docs tests skipped, empty, or failed')
PY
}

# Repeated Rust edit: touch a source file, rebuild the nonempty integration
# suite offline from the vendor tree, then restore the file.
run_rust_edit() {
  local source=crates/core/tests/board.rs
  local backup=$work/board.rs.bak
  local log=$work/rust-edit.log
  cp "$source" "$backup"
  trap "if [[ -f '$backup' ]]; then mv -f '$backup' '$source'; fi" EXIT
  trap 'exit 143' TERM INT
  printf '\n// bench-ci synthetic edit\n' >> "$source"
  local status=0
  CARGO_TARGET_DIR="$work/rust" CARGO_BUILD_BUILD_DIR="$work/rust" CARGO_NET_OFFLINE=true \
    timeout --kill-after=10 "$sample_timeout" \
    cargo test --locked --offline --config nix/cache/config.toml -p irontomb-core --test board \
    >"$log" 2>&1 || status=$?
  if [[ -f $backup ]]; then
    mv -f "$backup" "$source"
  fi
  trap - EXIT TERM INT
  if [[ $status -eq 124 || $status -eq 137 ]]; then
    echo 'gap: timeout rust edit' >&2
    cat "$log" >&2
    return 1
  fi
  if [[ $status -ne 0 ]]; then
    cat "$log" >&2
    return "$status"
  fi
  if ! grep -q 'test result: ok\.' "$log"; then
    echo 'gap: rust edit produced no passing test result' >&2
    cat "$log" >&2
    return 1
  fi
  if grep -q '0 passed' "$log"; then
    echo 'gap: rust edit suite was empty' >&2
    cat "$log" >&2
    return 1
  fi
}

# Three samples keep p50/p95 defined without claiming hosted CI times.
for i in 1 2 3; do
  key=$(python3 nix/cache/keys.py --job bench-local)
  restore_or_miss "$key" || true
  if sample=$(time_cmd run_local); then
    samples_local+=("$sample")
    save_if_main_sim "$key"
  else
    first_failure=${first_failure:-local}
  fi

  key=$(python3 nix/cache/keys.py --job bench-docs)
  restore_or_miss "$key" || true
  if sample=$(time_cmd run_docs); then
    samples_docs+=("$sample")
    save_if_main_sim "$key"
  else
    first_failure=${first_failure:-docs}
  fi

  key=$(python3 nix/cache/keys.py --job bench-rust-pr)
  restore_or_miss "$key" || true
  if sample=$(time_cmd run_rust_edit); then
    samples_rust+=("$sample")
    save_if_main_sim "$key"
  else
    first_failure=${first_failure:-rust-pr}
  fi
done

if ((${#samples_local[@]} < 3 || ${#samples_docs[@]} < 3 || ${#samples_rust[@]} < 3)); then
  echo 'gap: missing samples' >&2
  exit 1
fi

csv() {
  local IFS=,
  printf '%s' "$*"
}
local_csv=$(csv "${samples_local[@]}")
docs_csv=$(csv "${samples_docs[@]}")
rust_csv=$(csv "${samples_rust[@]}")

python3 - <<PY
import json, subprocess, sys
from pathlib import Path

def summarize(samples, target, failure):
    cmd = [sys.executable, 'nix/cache/measure.py', '--target', str(target),
           '--hits', '$hits', '--misses', '$misses']
    if failure:
        cmd += ['--first-failure', failure]
    cmd += [str(s) for s in samples]
    proc = subprocess.run(cmd, capture_output=True, text=True)
    print(proc.stdout.strip())
    if proc.returncode not in (0, 1):
        raise SystemExit(proc.stderr or proc.stdout)
    return json.loads(proc.stdout)

def samples(text):
    return [float(part) for part in text.split(',') if part]

report = {
    'mode': '$mode',
    'local': summarize(samples('$local_csv'), 30, '$first_failure' if '$first_failure' == 'local' else ''),
    'docs': summarize(samples('$docs_csv'), 60, '$first_failure' if '$first_failure' == 'docs' else ''),
    'warm_rust_pr': summarize(samples('$rust_csv'), 180, '$first_failure' if '$first_failure' == 'rust-pr' else ''),
    'samples_s': {
        'local': samples('$local_csv'),
        'docs': samples('$docs_csv'),
        'warm_rust_pr': samples('$rust_csv'),
    },
    'note': 'Targets are comparison points, not promised speedups. Hosted GitHub cache timings were not measured here.',
}
Path('$report').write_text(json.dumps(report, indent=2) + '\n')
print(json.dumps(report, indent=2))
if '$first_failure':
    raise SystemExit('first failure: $first_failure')
PY
