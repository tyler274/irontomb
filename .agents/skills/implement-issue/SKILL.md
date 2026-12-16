---
name: implement-issue
description: Scopes, implements and hands off one Irontomb GitHub issue.
---

Read AGENTS.md. Check the actual issue, current comments, assignees, linked PRs and blockers against `roadmap/backlog.toml`. Split independent outcomes before coding. New tickets need a unique ID, owned paths, non-goals, observable success and failure cases, and replayable checks. Never claim an already assigned issue.

For issue number `$n`, check `gh issue view "$n" -R tyler274/irontomb --json state,assignees,comments` and the coordinator's worker assignments (agents may share a login). Only for open, unassigned, unblocked work, use `gh issue edit "$n" -R tyler274/irontomb --add-assignee @me`, then immediately re-read. Reuse a coordinator claim only if explicitly delegated. Stop on any other claimant or ambiguous ownership; never remove another assignment. Recheck before pushing.

From the primary checkout, run `git fetch origin main` and `git worktree list`, then `git worktree add -b swarm/iNN ../irontomb-iNN origin/main` with the stable ID substituted. Record issue, worker, branch, path and `git rev-parse HEAD` in the coordinator roster. One implementation worktree per claim; never reuse another worker's path, target directory or branch. Validate the issue's complete roster on stdin with `python3 scripts/check_skills.py --claim`, for example `{"claimants":["worker-a"],"worktrees":["irontomb-iNN"]}`. Stop on conflicts. Reserve shared contracts (schema, lockfile, IPC) with the owner before editing; wait for the previous PR to land, refresh main and rerun dependent checks before proceeding.

Reproduce the failure on the base revision with a disposable board when applicable. Record the exact command and result. Fix the owning layer, then check persisted effects through at least one client. Run `nix develop .#agent -c scripts/dev-check.sh --tier touched` and the full tier before handoff. Test desktop separately if affected.

Run the issue checks, inspect `git diff --cached` and run `python3 scripts/check_public.py` before committing scoped files. Verify `git remote -v` and `gh api user -q .login` before authorized writes to tyler274/irontomb only. Push just the issue branch. Use `gh pr create --repo tyler274/irontomb --base main --head "$branch"` and request independent review of the full head SHA. Include the issue link, base and head revisions, one observation per acceptance criterion, commands, skips and blockers. A PR is not closure.
