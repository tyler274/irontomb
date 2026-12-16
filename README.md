# Irontomb

Irontomb is a local-first work board written in Rust. The Leptos app runs in the browser or inside Tauri. Create, edit, search, comment on and move items in list or board view. The browser stores one board in IndexedDB. Desktop and the stdio MCP server share a local SQLite database. They do not sync with the browser. Use **Back up** and **Restore** to transfer boards. Restore replaces the destination after confirmation.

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
