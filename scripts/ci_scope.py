#!/usr/bin/env python3
"""Compute the same conservative scope for local worktrees and PR merge commits."""

import argparse
import os
import subprocess
import sys

# Reverse dependency closure, including each changed package. Manifest edits
# always select the workspace (including newly introduced packages).
DEPENDENTS = {
    'crates/core': {'core', 'store', 'mcp', 'web'},
    'crates/store': {'store', 'mcp'},
    'apps/mcp': {'mcp'},
    'apps/web': {'web'},
}


def classify(paths):
    selected = set()
    if not paths:
        return 'workspace'
    for path in paths:
        if path in ('README.md', 'AGENTS.md', 'LICENSE') or (
            path.startswith('docs/') and path.endswith('.md')
        ):
            continue
        root = '/'.join(path.split('/')[:2])
        if root not in DEPENDENTS or path.endswith(('.toml', '.lock', '.nix', '.yml', '.yaml')):
            return 'workspace'
        selected.update(DEPENDENTS[root])
    return ' '.join(sorted(selected)) or 'docs'


def git(*args):
    return subprocess.check_output(['git', *args])


def select(base, run=git):
    try:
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
    packages = scope.split()
    if scope == 'workspace':
        return {'host', 'wasm'}
    if scope == 'docs':
        return set()
    if not packages or not set(packages) <= DEPENDENTS['crates/core']:
        raise ValueError('invalid scope')
    return {'host', 'wasm'} if 'web' in packages else {'host'}


def check_results(scope, results):
    expected = lanes(scope)
    return all(results.get(job) == ('success' if job in expected else 'skipped')
               for job in ('host', 'wasm'))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--base', default=os.getenv('CI_BASE') or 'origin/main')
    parser.add_argument('--full', action='store_true')
    parser.add_argument('--github-output')
    parser.add_argument('--verify', nargs=3, metavar=('SCOPE', 'HOST', 'WASM'))
    args = parser.parse_args()
    if args.verify:
        scope, host, wasm = args.verify
        return 0 if check_results(scope, {'host': host, 'wasm': wasm}) else 1
    scope = 'workspace' if args.full else select(args.base)
    print(scope)
    if args.github_output:
        with open(args.github_output, 'a', encoding='utf-8') as output:
            print(f'scope={scope}', file=output)
            for job in ('host', 'wasm'):
                print(f'{job}={str(job in lanes(scope)).lower()}', file=output)
    return 0


if __name__ == '__main__':
    sys.exit(main())
