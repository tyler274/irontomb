#!/usr/bin/env python3
"""Compute the same conservative scope for local worktrees and PR merge commits."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

# dev-check.sh accepts only these package suffixes. Other members (including
# linear-export) must use --workspace until the driver supports them.
PACKAGES = {'core', 'store', 'mcp', 'web'}
JOBS = ('policy', 'host', 'wasm', 'ui', 'mcp', 'proof')


def metadata():
    return json.loads(subprocess.check_output([
        'cargo', 'metadata', '--locked', '--format-version', '1', '--no-deps',
    ]))


def affected(roots, data):
    # --no-deps includes optional, build, dev and target-specific path edges
    # without fetching registries or resolving a particular feature set.
    workspace = Path(data['workspace_root'])
    members = {Path(p['manifest_path']).parent: p for p in data['packages']}
    if {p['id'] for p in members.values()} != set(data['workspace_members']):
        return 'workspace'
    selected = {workspace / root for root in roots}
    if not selected <= members.keys():
        return 'workspace'
    reverse = {root: set() for root in members}
    for root, package in members.items():
        for dep in package['dependencies']:
            if dep.get('path'):
                source = Path(dep['path'])
                if source not in members:
                    return 'workspace'
                reverse[source].add(root)
    pending = list(selected)
    while pending:
        for dependent in reverse[pending.pop()] - selected:
            selected.add(dependent)
            pending.append(dependent)
    names = {members[root]['name'] for root in selected}
    if not names <= {f'irontomb-{name}' for name in PACKAGES}:
        return 'workspace'
    return ' '.join(sorted(name.removeprefix('irontomb-') for name in names))


def classify(paths):
    if not paths:
        return 'workspace'
    roots = set()
    for path in paths:
        if path in ('README.md', 'AGENTS.md', 'LICENSE') or (
            path.startswith('docs/') and path.endswith('.md')
        ):
            continue
        parts = path.split('/')
        if (len(parts) < 3 or parts[0] not in ('apps', 'crates') or
                path.endswith(('.toml', '.lock', '.nix', '.yml', '.yaml'))):
            return 'workspace'
        roots.add('/'.join(parts[:2]))
    if not roots:
        return 'docs'
    try:
        return affected(roots, metadata())
    except (OSError, subprocess.CalledProcessError, ValueError, KeyError, TypeError) as error:
        print(f'Invalid Cargo metadata; running full checks: {error}', file=sys.stderr)
        return 'workspace'


def git(*args):
    return subprocess.check_output(['git', *args])


def select(base, run=git):
    try:
        if run('rev-parse', '--is-shallow-repository').strip() != b'false':
            return 'workspace'
        ancestor = run('merge-base', '--', base, 'HEAD').strip().decode('ascii')
        if not ancestor:
            return 'workspace'
        # --no-renames includes both endpoints. Keep staged paths even if an
        # unstaged edit restores the original contents in the worktree.
        diff = ('diff', '--no-renames', '--name-only', '-z')
        changes = [run(*diff, ancestor, 'HEAD', '--'), run(*diff, '--cached', '--'),
                   run(*diff, '--'), run('ls-files', '--others', '--exclude-standard', '-z')]
        paths = [os.fsdecode(p) for output in changes for p in output.split(b'\0') if p]
        return classify(paths)
    except (OSError, subprocess.CalledProcessError, UnicodeError) as error:
        print(f'Missing change history; running full checks: {error}', file=sys.stderr)
        return 'workspace'


def lanes(scope):
    if scope == 'workspace':
        return set(JOBS)
    if scope == 'docs':
        return {'policy'}
    packages = set(scope.split())
    if not packages or not packages <= PACKAGES or scope != ' '.join(sorted(packages)):
        raise ValueError('invalid scope')
    expected = {'host', 'policy'}
    if 'web' in packages:
        expected.update(('wasm', 'ui'))
    if 'mcp' in packages:
        expected.add('mcp')
    if 'core' in packages:
        expected.add('proof')
    return expected


def check_results(scope, results):
    expected = lanes(scope)
    return results == {job: 'success' if job in expected else 'skipped' for job in JOBS}


def event_scope(event, base):
    if event and (event != 'pull_request' or not base):
        return 'workspace'
    return select(base or 'origin/main')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--base', default=os.getenv('CI_BASE'))
    parser.add_argument('--full', action='store_true')
    parser.add_argument('--github-output')
    parser.add_argument('--verify', help='JSON from toJSON(needs)')
    args = parser.parse_args()
    if args.verify is not None:
        needs = json.loads(args.verify)
        selection = needs.pop('scope')
        scope = selection['outputs']['scope']
        results = {job: value['result'] for job, value in needs.items()}
        print(f'selection={selection["result"]} scope={scope} results={results}')
        return 0 if selection['result'] == 'success' and check_results(scope, results) else 1
    scope = 'workspace' if args.full else event_scope(os.getenv('GITHUB_EVENT_NAME'), args.base)
    print(scope)
    if args.github_output:
        with open(args.github_output, 'a', encoding='utf-8') as output:
            print(f'scope={scope}', file=output)
            for job in JOBS:
                print(f'{job}={str(job in lanes(scope)).lower()}', file=output)
    return 0


if __name__ == '__main__':
    sys.exit(main())
