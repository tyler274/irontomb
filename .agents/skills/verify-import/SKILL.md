---
name: verify-import
description: Reconciles private Linear exports and reviews proposed public board projections.
---

Run `python3 scripts/linear_import.py --help` and dry-run first. Keep source pages and derived backups in a private directory outside Git. Use an isolated database. Compare counts, UUIDs, shared project membership, unresolved references, cursors, archived states, comments, documents and asset hashes. Prove repeated input keeps IDs stable. Run the Rust check_backup example on the result, then restore to a disposable native store. A projected board alone is not a full migration.

Do not publish the snapshot, logs, signed URLs, attachments or free text. A public projection needs an explicit allowlist, review of the exact rendered export and owner approval of its digest. Fail closed on unknown fields. Report aggregate counts and exceptions only. Keep Linear unchanged through the final delta and rollback drill.
