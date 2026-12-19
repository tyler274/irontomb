#!/usr/bin/env python3
"""Partition dependency-cache keys by toolchain, flake, target, profile and job."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
REQUIRED = ('toolchain', 'flake', 'target', 'profile', 'job')
JOBS = {
    'policy': {'target': 'none', 'profile': 'none'},
    'host': {'target': 'x86_64-unknown-linux-gnu', 'profile': 'dev'},
    'wasm': {'target': 'wasm32-unknown-unknown', 'profile': 'dev'},
    'ui': {'target': 'none', 'profile': 'none'},
    'mcp': {'target': 'x86_64-unknown-linux-gnu', 'profile': 'dev'},
    'proof': {'target': 'x86_64-unknown-linux-gnu', 'profile': 'dev'},
    'bench-local': {'target': 'x86_64-unknown-linux-gnu', 'profile': 'dev'},
    'bench-docs': {'target': 'none', 'profile': 'none'},
    'bench-rust-pr': {'target': 'x86_64-unknown-linux-gnu', 'profile': 'dev'},
}


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def partitions(root: Path = ROOT) -> dict[str, str]:
    return {
        'toolchain': digest(root / 'rust-toolchain.toml'),
        'flake': digest(root / 'flake.lock'),
        'lock': digest(root / 'Cargo.lock'),
    }


def key(job: str, *, root: Path = ROOT, target: str | None = None, profile: str | None = None) -> str:
    if job not in JOBS:
        raise ValueError(f'unknown job: {job}')
    parts = partitions(root)
    spec = JOBS[job]
    target = target or spec['target']
    profile = profile or spec['profile']
    fields = {
        'toolchain': parts['toolchain'],
        'flake': parts['flake'],
        'target': target,
        'profile': profile,
        'job': job,
        'lock': parts['lock'],
    }
    missing = [name for name in REQUIRED if not fields.get(name)]
    if missing:
        raise ValueError('missing partition: ' + ','.join(missing))
    return 'irontomb-v1-' + '-'.join(f'{name}={fields[name]}' for name in (*REQUIRED, 'lock'))


def restore_keys(job: str, **kwargs) -> list[str]:
    primary = key(job, **kwargs)
    # Cold fallback drops only the lock digest. Job, target and profile stay partitioned.
    prefix = primary.rsplit('-lock=', 1)[0]
    return [primary, prefix]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--job', required=True)
    parser.add_argument('--target')
    parser.add_argument('--profile')
    parser.add_argument('--github-output')
    args = parser.parse_args()
    primary = key(args.job, target=args.target, profile=args.profile)
    fallback = restore_keys(args.job, target=args.target, profile=args.profile)
    print(primary)
    if args.github_output:
        with open(args.github_output, 'a', encoding='utf-8') as output:
            print(f'key={primary}', file=output)
            print('restore-keys<<EOF', file=output)
            print('\n'.join(fallback[1:]), file=output)
            print('EOF', file=output)
            print('partitions=' + json.dumps({name: True for name in REQUIRED}), file=output)
    return 0


if __name__ == '__main__':
    sys.exit(main())
