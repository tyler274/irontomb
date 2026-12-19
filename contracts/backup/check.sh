#!/usr/bin/env bash
# From the repository root. Validates the portable archive contract with synthetic data.
set -euo pipefail
cargo test --locked --manifest-path crates/backup/Cargo.toml
cargo test --locked --manifest-path crates/store/Cargo.toml
