#!/usr/bin/env python3
"""Offline by default. Use --publish to create missing records; --check to audit."""

import argparse
import json
import re
import subprocess
import sys
import tomllib
from graphlib import TopologicalSorter
from pathlib import Path

REPO = "tyler274/irontomb"
MANIFEST = Path(__file__).resolve().parents[1] / "roadmap/backlog.toml"


def load(path=MANIFEST):
    with path.open("rb") as stream:
        data = tomllib.load(stream)
    milestones, issues = data["milestones"], data["issues"]
    if data["version"] != 1 or not milestones or not issues:
        raise ValueError("Expected a nonempty version 1 backlog")
    for key, name in milestones.items():
        if not re.fullmatch(r"M\d+", key) or not isinstance(name, str) or not name.strip():
            raise ValueError(f"Invalid milestone {key}")
    for key, entry in issues.items():
        if not re.fullmatch(r"I\d{2,}", key) or entry["milestone"] not in milestones:
            raise ValueError(f"Invalid issue or milestone for {key}")
        for field in ("title", "scope", "reference", "fixture", "acceptance", "paths", "checks", "depends"):
            items = entry[field] if field in ("paths", "checks", "depends") else [entry[field]]
            if not isinstance(items, list) or (not items and field != "depends") or not all(
                isinstance(item, str) and item.strip() for item in items
            ):
                raise ValueError(f"Invalid {key}.{field}")
        deps = entry["depends"]
        if len(set(deps)) != len(deps) or set(deps) - issues.keys():
            raise ValueError(f"Unknown or repeated dependency for {key}")
    order = TopologicalSorter({key: row["depends"] for key, row in issues.items()})
    return milestones, {key: issues[key] for key in order.static_order()}


def blockers(entry, existing):
    return ", ".join(f"{dep} #{existing[dep]['number']}" for dep in entry["depends"]) or "None"


def body(key, entry, existing):
    paths = ", ".join(f"`{p}`" for p in entry["paths"])
    commands = "\n".join(entry["checks"])
    return f"""<!-- irontomb:{key} -->
**Milestone:** {entry['milestone']} · **Blocked by:** {blockers(entry, existing)}

## Scope and non-goals
{entry['scope']}

**Owned paths:** {paths}

**Reference behavior:** {entry['reference']}

## Acceptance
{entry['acceptance']}

**Synthetic fixture:** {entry['fixture']}

## Checks
Implement any missing checks as part of this work. Run from the repository root:

```sh
{commands}
```

## Evidence and handoff
Attach the exact head SHA, check results, fixture outcomes for success and failure, and relevant ledger or trace references. Use only sanitized evidence. Split work larger than one PR before claiming it; use one claimant and worktree, coordinate shared paths, and request independent review of that SHA.
"""


def gh(endpoint, payload=None):
    args = ["gh", "api", "--hostname", "github.com", endpoint]
    if payload is not None:
        args.extend(["--method", "POST", "--input", "-"])
    result = subprocess.run(args, input=json.dumps(payload) if payload else None,
                            text=True, stdout=subprocess.PIPE, check=True)
    return json.loads(result.stdout)


def records(api, resource):
    page = 1
    while True:
        rows = api(f"repos/{REPO}/{resource}?state=all&per_page=100&page={page}")
        if not isinstance(rows, list):
            raise ValueError(f"Invalid {resource} response")
        yield from rows
        if len(rows) < 100:
            return
        page += 1


def index(rows, prefix):
    result = {}
    for row in rows:
        if "pull_request" in row:
            continue
        text = row.get("body" if prefix == "I" else "description") or ""
        keys = set(re.findall(rf"^<!-- irontomb:({prefix}\d+) -->\s*$", text, re.M))
        title = re.match(rf"^\[?({prefix}\d+)\b", row["title"])
        if title:
            keys.add(title[1])
        if len(keys) > 1 or keys.intersection(result):
            raise ValueError(f"Conflicting or duplicate GitHub IDs: {sorted(keys)}")
        if keys:
            result[keys.pop()] = row
    return result


def reconcile(milestones, issues, mode, api=gh):
    if mode == "dry-run":
        for key, row in issues.items():
            print(key, row["milestone"], row["title"], "<-", ", ".join(row["depends"]) or "unblocked")
        print(f"Offline: {len(milestones)} milestones, {len(issues)} issues")
        return 0
    if mode not in ("publish", "check", "ready"):
        raise ValueError("Unknown mode")
    if api("user")["login"] != REPO.split("/")[0]:
        raise ValueError(f"Expected GitHub owner of {REPO}")
    base = f"repos/{REPO}"
    if api(base)["full_name"] != REPO:
        raise ValueError(f"Repository mismatch: expected {REPO}")
    known = index(records(api, "milestones"), "M")
    existing = index(records(api, "issues"), "I")
    created = 0
    # Create in dependency order so the initial POST already includes resolved
    # issue links. No PATCH, comment scans, or speculative issue numbers.
    if mode == "publish":
        for key, name in milestones.items():
            if key not in known:
                known[key] = api(f"{base}/milestones", {
                    "title": f"{key} — {name}", "description": f"<!-- irontomb:{key} -->"
                })
                created += 1
                print("Created", key, flush=True)
        for key, row in issues.items():
            if key not in existing:
                existing[key] = api(f"{base}/issues", {
                    "title": f"[{key}] {row['title']}", "body": body(key, row, existing),
                    "milestone": known[row["milestone"]]["number"],
                })
                created += 1
                print(f"Created {key} #{existing[key]['number']}", flush=True)
    problems = []
    for key in milestones.keys() - known.keys():
        problems.append(f"Missing milestone {key}")
    for key, row in issues.items():
        if key not in existing:
            problems.append(f"Missing issue {key}")
            continue
        issue = existing[key]
        milestone = known.get(row["milestone"])
        if not milestone or (issue.get("milestone") or {}).get("number") != milestone["number"]:
            problems.append(f"{key}: inspect milestone assignment")
        if any(dep not in existing for dep in row["depends"]):
            continue
        if row["depends"] and blockers(row, existing) not in (issue.get("body") or ""):
            problems.append(f"{key}: review blocker links manually: {blockers(row, existing)}")
            continue
        if mode == "ready" and issue["state"] == "open" and not issue.get("assignees") and all(
            existing[d]["state"] == "closed" and existing[d].get("state_reason") != "not_planned"
            for d in row["depends"]
        ):
            print(f"{key} #{issue['number']} {issue['title']}")
    for problem in problems:
        print(problem, file=sys.stderr)
    if mode != "ready":
        print(f"{REPO}: {created} created, {len(problems)} discrepancies")
    return int(bool(problems))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group()
    for mode, help_text in [("dry-run", "validate and print offline plan (default)"),
                            ("check", "audit GitHub without writes"),
                            ("ready", "list unassigned open GitHub candidates with completed blockers"),
                            ("publish", f"create missing milestones and issues in {REPO}")]:
        group.add_argument("--" + mode, dest="mode", action="store_const", const=mode, help=help_text)
    args = parser.parse_args()
    try:
        return reconcile(*load(), args.mode or "dry-run")
    except (KeyError, ValueError, OSError, subprocess.CalledProcessError) as error:
        print(f"Backlog error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
