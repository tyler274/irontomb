#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
profile=pr
seed=42
while (($#)); do
  case $1 in
    --profile) profile=$2; shift 2 ;;
    --seed) seed=$2; shift 2 ;;
    *) exit 2 ;;
  esac
done
case $profile in
  pr) runs=1000 ;;
  nightly) runs=1000000 ;;
  *) exit 2 ;;
esac
[[ $seed =~ ^[1-9][0-9]*$ ]] || exit 2
mkdir -p fuzz/corpus/backup
cargo fuzz run backup fuzz/corpus/backup fuzz/seeds -- -runs="$runs" -seed="$seed"
