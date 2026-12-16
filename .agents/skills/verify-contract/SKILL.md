---
name: verify-contract
description: Tests changes to Rust contracts, persistence, proof models and differential traces.
---

State the observable contract independently of the implementation. Pin the reference revision from roadmap/parity.toml and use a synthetic fixture in an isolated instance. Never run write traces against hosted user data. Give each adapter identical operations, including a failing write, duplicate or interrupted commit. Compare responses and restored state, not just exit codes. Normalize timestamps and random IDs only where explicitly justified.

Prove the comparator rejects a deliberate mismatch. Record the seed, command, tool versions, counterexample and case count. Retain minimized synthetic regressions. A missing reference, timeout or empty suite is not a pass.

For Verus, name the checked function and trusted assumptions. For Loom, list instrumented synchronization and exploration bounds. Never call a model a production proof. Exercise the real storage implementation separately.
