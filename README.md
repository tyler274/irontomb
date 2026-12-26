# Irontomb

Irontomb is a local-first work board written in Rust. The Leptos app runs in the browser or inside Tauri. Create, edit, search, comment on and move items in list or board view. The browser stores one board in IndexedDB. Desktop and the stdio MCP server share a local SQLite database. They do not sync with the browser. Use **Back up** and **Restore** to transfer boards. Restore replaces the destination after confirmation.

## Status (Waves 61-67)

Recent merged milestones on `main`:

- **PR, diff, review, and merge-gate engine (`#69`, `DAB-1015`):** Added `crates/core/src/pr.rs`, 5 additive SQLite tables (`pull_requests`, `diff_hunks`, `inline_review_comments`, `ci_check_runs`, `merge_queue_entries`), 6 new stdio MCP tools (`pr_list`, `pr_create`, `pr_diff`, `pr_review_comment`, `pr_checks`, `pr_continuation_prompt`; `5 -> 11` tools total), a Pull Requests tab in the Leptos UI, and Verus/Kani/Loom proofs.
- **Typed continuation prompts & Linear migration (`#70`, `DAB-1021`):** Added typed continuation prompt parsing and idempotent migration for `P-DAB-14..27`.
- **Dual-run shadow parity & cutover gate (`#71`, `DAB-1022`):** Added read-only shadow parity auditing (`crates/core/src/shadow.rs`), 7-day cutover gate (`archive_linear_allowed = false`), and staging rollback drill (`<900s` SLA).
- **Performance optimizations (`#73`, `DAB-1153`):** Streamed `sha256_hex` (`0` heap bytes vs 4 MiB copy, **`-13.4%`** p50 on `sha256_4mib_ms`), removed 12 redundant DDL calls/op (**`seed_1k_prs_ms`: `368.54 ms -> 152.67 ms` (`2.41x`, `-58.6%`)** best quieter run; `224.85 ms` final shared-host run), and added covering indexes + `prepare_cached`. Digest verified identical across runs.
- **Purple-Team `PT-4` security fixes (`#74`, `DAB-1163`; `#75`, `DAB-1165`):** Scoped `evaluate_merge_gate` approvals/checks strictly to `pull_request_id == pr.id` (`CWE-863`), required valid 64-char lowercase hex SHA-256 digests and consistent audit metadata in `shadow.rs` (`CWE-345`), moved `authorize_admin` ahead of invite existence checks in `Service::invite` (`CWE-200`), enforced `hunk_id` ownership in `add_inline_review_comment`, upgraded `hash_secret` to salted PBKDF2-HMAC-SHA256 (`4_096` rounds, per-user 32-byte CSPRNG salt, constant-time `secrets_equal`, domain-separated `hash_token`, timing-equalized unknown-email dummy KDF), and added fail-closed owner-author-list authorization in `pr.rs`.

## Run from the repository root

- Web: `nix develop .#web -c bash -c 'cd apps/web && env -u NO_COLOR trunk serve --public-url /'`.
- Static build: `nix develop .#web -c bash -c 'cd apps/web && env -u NO_COLOR trunk build --release --locked true'`. Serve `apps/web/dist` at `/irontomb/` over HTTPS or localhost. No credentials or snapshot are required.
- Desktop: `nix develop .#desktop -c bash -c 'cd apps/web && env -u NO_COLOR trunk build --release --locked true --public-url / --dist ../desktop/dist && cd ../desktop && cargo run --locked'`.
- MCP: `nix develop .#agent -c cargo build --locked -p irontomb-mcp`. Configure the client to launch the absolute path to `target/debug/irontomb-mcp` over stdio. Tools are `search`, `create`, `edit`, `move`, `comment`. Only give trusted local clients access. Set `IRONTOMB_DB` to the same absolute database path in both processes. The default on Linux is `$XDG_DATA_HOME/irontomb/board.sqlite3` or `~/.local/share/irontomb/board.sqlite3`. Reload after another client writes.

## Import privately

Run `python3 scripts/linear_import.py --help`. Supply read-only Linear pages from outside Git and use `--dry-run` first. Keep a separate protected directory per snapshot. `linear.json` retains source fields, `snapshot.json` tracks hashes and IDs, and `board.json` is the portable three-column projection. Backlog and unstarted become To do. Completed and canceled become Done. Project memberships and original states remain in the sidecar, not editable board fields. Missing comments, assets, views and history require separate reconciliation. Never publish the import folder.

Validate with `cargo run -p irontomb-core --example check_backup -- /private/board.json`. Restore into a **new** database with `cargo run -p irontomb-store --example restore -- /private/board.json /private/board.sqlite3`. Keep the source unchanged until a full reconciliation and recovery drill succeed.

## Development

Use `nix develop .#agent -c scripts/dev-check.sh --tier touched` for iteration and `--tier full` before handoff. Run `node --test apps/web/storage.test.cjs` separately. The standalone desktop package has its own lockfile. `VERUS_BIN=/absolute/path/to/verus nix develop .#verifier -c scripts/run-verus.sh` expects Verus 0.2026.12.13.c2ee748 and rustup toolchain 1.100.1. The proofs cover allocation and conditional replacement models. Loom models a serialized writer around the production replacement rule, not SQLite internals.

See [the milestones](https://github.com/tyler274/irontomb/milestones), [agent workflow](AGENTS.md) and [parity ledger](roadmap/parity.toml). This is an independent implementation. Plane and Plane MCP are behavioral references, not bundled dependencies. No full parity, hosted collaboration, public data mirror or production migration is claimed.

## Source and publishing

No open-source license has been granted for Irontomb yet. Public visibility does not change the rights in this code. Plane is AGPL-3.0-only. Keep its code and assets out of this independent implementation. The repository owner reviews new dependencies and shared contract changes.

Run `python3 scripts/check_public.py` on the Git index before pushing. It rejects known snapshot formats, not arbitrary personal information. The manual Static web release workflow defaults to a build without deployment. Run `nix develop .#fuzz -c scripts/campaign.sh --profile pr --seed 42` for a backup parser smoke test.

## Stack Status, Unsafe-Code Ratchet & Roadmap (`M23`-`M27`)

Live snapshot synced across all 8 ElyOS stack repositories (`DAB-1453`, baseline `elysian-realm/formal/unsafe-ratchet.json` at `a31c3fe2`):

| Repository | Release / Pin | Subcrate READMEs | `#![forbid(unsafe_code)]` | Unsafe Lines | Missing `SAFETY:` |
| --- | --- | ---: | ---: | ---: | ---: |
| [`Elysia`](https://github.com/tyler274/Elysia) | `master` | `134/134` | `120/134` | `11,242` | `844` |
| [`elysian-realm`](https://github.com/tyler274/elysian-realm) | `main` | `77/77` | `71/77` | `4,371` | `230` |
| [`PhiLia093`](https://github.com/tyler274/PhiLia093) | `v0.1.0-alpha.4` | `17/17` | `13/17` | `466` | `8` |
| [`ElyLD`](https://github.com/tyler274/ElyLD) | `v1.1.3` | `22/22` | `13/22` | `283` | `80` |
| [`ElyMalloc`](https://github.com/tyler274/ElyMalloc) | `v3.8.3` | `13/13` | `1/12` | `16,676` | `1,307` |

*(Companion repos: [`nixos`](https://github.com/tyler274/nixos), [`agent-skills`](https://github.com/tyler274/agent-skills), and [`irontomb`](https://github.com/tyler274/irontomb). Note `ElyMalloc`'s `unsafe-ratchet.json` baseline covers `12` audited crates; all `13` workspace subcrate `Cargo.toml` manifests carry a `README.md`.)*

### 4-Filesystem Matrix (`Elysia`)

| Filesystem | License | Status |
| --- | --- | --- |
| `elysia-zfs` | `MIT OR Apache-2.0` | Primary RW root/data filesystem |
| `fs-xfs` | `MIT OR Apache-2.0` | Active (RW v5 promotion tracked in Wave 76A) |
| `fs-f2fs` | `MIT OR Apache-2.0` | Staged in Wave 77A (`Elysia#175`) |
| `fs-bcachefs` | `MIT OR Apache-2.0` (clean-room; `bcachefs-tools` standalone `GPL-2.0-only`) | Planned in Wave 78A (`DAB-1393`) |

### Milestones (`M23`-`M27`)

- Tracked on the [Elysian Realm Public Roadmap (Project #1)](https://github.com/users/tyler274/projects/1):
  - **`M23`**: Self-hosting fixpoint & multi-host zero-touch redeploy
  - **`M24`**: Cross-vendor CUDA-over-Vulkan AI & GPU conformance
  - **`M25`**: 4-filesystem parity, `xfstests`, and cross-pollination (`elysia-zfs`, `fs-xfs`, `fs-f2fs`, `fs-bcachefs`)
  - **`M26`**: Stack-wide unsafe-code burn-down (`elysia-ostd` hoisting) & continuous ratchets
  - **`M27`**: Pure-Rust forge (`irontomb`/`elygit`), desktop agents (`Skydive`/`Zed`/`ungate`), and Living Book / Whispersync narration
