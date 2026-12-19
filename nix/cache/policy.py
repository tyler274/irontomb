#!/usr/bin/env python3
"""Decide whether a workflow event may restore or publish dependency caches."""
from __future__ import annotations

import argparse
import json
import os
import sys


def trusted_main(event: dict, ref: str, repository: str) -> bool:
    if ref != 'refs/heads/main':
        return False
    name = event.get('event_name') or event.get('name')
    if name == 'push':
        return True
    if name == 'workflow_dispatch':
        return True
    return False


def fork_pr(event: dict, repository: str) -> bool:
    pull = event.get('pull_request') or {}
    head = ((pull.get('head') or {}).get('repo') or {}).get('full_name')
    base = ((pull.get('base') or {}).get('repo') or {}).get('full_name') or repository
    if not head:
        return False
    return head != base


def decide(event: dict, ref: str, repository: str) -> dict[str, bool]:
    publish = trusted_main(event, ref, repository) and not fork_pr(event, repository)
    # Untrusted forks may restore public caches from main, but never save.
    restore = True
    if fork_pr(event, repository):
        publish = False
    return {'restore': restore, 'publish': publish, 'fork': fork_pr(event, repository)}


def load_event() -> dict:
    path = os.getenv('GITHUB_EVENT_PATH')
    payload = {}
    if path and os.path.exists(path):
        with open(path, encoding='utf-8') as handle:
            payload = json.load(handle)
    payload['event_name'] = os.getenv('GITHUB_EVENT_NAME', payload.get('event_name', ''))
    return payload


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--github-output')
    parser.add_argument('--fixture', help='JSON event fixture; never executed')
    args = parser.parse_args()
    if args.fixture:
        event = json.loads(args.fixture)
        ref = event.pop('ref', '')
        repository = event.pop('repository', '')
    else:
        event = load_event()
        ref = os.getenv('GITHUB_REF', '')
        repository = os.getenv('GITHUB_REPOSITORY', '')
    result = decide(event, ref, repository)
    print(json.dumps(result, sort_keys=True))
    if args.github_output:
        with open(args.github_output, 'a', encoding='utf-8') as output:
            for key, value in result.items():
                print(f'{key}={str(value).lower()}', file=output)
    return 0


if __name__ == '__main__':
    sys.exit(main())
