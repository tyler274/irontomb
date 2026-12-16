#!/usr/bin/env bash
# From the repository root, with Rust, wasm32-unknown-unknown and Node.
set -euo pipefail
cargo run --locked -p irontomb-core --example operations
cargo build --locked -p irontomb-core --example operations --target wasm32-unknown-unknown
node -e '
  const bytes = require("node:fs").readFileSync(process.argv[1]);
  const module = new WebAssembly.Module(bytes);
  const instance = new WebAssembly.Instance(module);
  // Both entry points assert each transition against the same fixed oracle.
  require("node:assert/strict").equal(instance.exports.main(0, 0), 0);
' "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/debug/examples/operations.wasm"
