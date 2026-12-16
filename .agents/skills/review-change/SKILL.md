---
name: review-change
description: Reviews an Irontomb change against the exact PR head and its acceptance criteria.
---

Review independently from the author. Resolve base and head SHAs with `gh pr view --repo tyler274/irontomb`. Compare the merge-base diff, inspect callers and run the reported checks against that head in a fresh worktree. Reproduce the most likely misleading success, such as a stale save overwriting a newer board, a parser accepting data it cannot preserve, or a proof running zero cases.

Report findings by impact with revision, path, input, expected and observed results. Recheck open threads and required jobs on the same SHA. Reject stale sign-off, unresolved findings, empty evidence or a changed head. State blocked, not verified or no blocking findings. Review is not authorization to merge.
