---
name: implement-issue
description: Scopes, implements and hands off one Irontomb GitHub issue.
---

Read AGENTS.md. Check the actual issue, current comments, assignees, linked PRs and blockers against `roadmap/backlog.toml`. Split independent outcomes before coding. New tickets need a unique ID, owned paths, non-goals, observable success and failure cases, and replayable checks. Never claim an already assigned issue.

Reproduce the failure on the base revision with a disposable board. Record the exact command and result. Fix the owning layer, then check persisted effects through at least one client. Run `nix develop .#agent -c scripts/dev-check.sh --tier touched` and the full tier before handoff. Test desktop separately if affected.

Open the PR with the user goal. Include the issue link, base and head revisions, one observation per acceptance criterion, commands, skips and blockers. A PR is not closure.
