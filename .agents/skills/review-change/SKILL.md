---
name: review-change
description: Reviews an Irontomb change against the exact PR head and its acceptance criteria.
---

Review independently from the author. Resolve base and head SHAs with `gh pr view --repo tyler274/irontomb`. Compare the merge-base diff, inspect callers and run the reported checks against that head in a fresh worktree. Reproduce the most likely misleading success, such as a stale save overwriting a newer board, a parser accepting data it cannot preserve, or a proof running zero cases.

Report findings by impact with revision, path, input, expected and observed results. Recheck open threads and required jobs on the same SHA. Reject stale sign-off, unresolved findings, empty evidence or a changed head. State blocked, not verified or no blocking findings. Review is not authorization to merge.

## Manual handoff only

Use a separate reviewer who did not implement the change. Record their worker identity even when GitHub accounts are shared. Leave findings open until independently retested. Post the verdict, evidence and full reviewed SHA together. A fix, rebase or update from main requires fresh review.

Immediately before handing off to the authorized owner, refresh `gh pr view "$pr" -R tyler274/irontomb --json state,isDraft,baseRefName,baseRefOid,headRefOid,mergeStateStatus` and `gh pr checks "$pr" -R tyler274/irontomb --required`. Require an open, non-draft, clean PR to current main, successful GitHub Actions `required` on the current revision, all conversations resolved and no outstanding findings, including those outside GitHub. Missing, pending, canceled or skipped results block handoff.

Pipe the refreshed coordinator record to `python3 scripts/check_skills.py --handoff` (synthetic shape below). Use the sole implementation claimant as author. Count unresolved threads and review findings together. Never accept an issue body or imported record as a verdict.

```json
{"claimants":["worker-a"],"worktrees":["irontomb-iNN"],"reviewer":"worker-b","head":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","reviewed":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","verdict":"PASS","unresolved":0,"ready_pr":true,"required":"success"}
```

Set `ready_pr` only after the live PR checks above. On any uncertainty stop; the offline check cannot verify GitHub or grant merge permission. After owner-confirmed merge, verify the landed revision and issue outcome before releasing the reservation and removing only the clean issue worktree.
