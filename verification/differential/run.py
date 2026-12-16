"""Seeded, fail-closed differential replay. Run via scripts/differential.sh."""
import argparse
import json
import os
from pathlib import Path
import random
import copy
import subprocess
import sys
import tempfile
import tomllib

ROOT = Path.cwd()
HERE = ROOT / 'verification/differential'
PIN = tomllib.loads((ROOT / 'roadmap/parity.toml').read_text())['references']['plane']


def command(*args, **kwargs):
    return subprocess.run(args, check=True, timeout=240, stdout=subprocess.PIPE, **kwargs).stdout


def reference(directory, ops, source):
    git = ('git', '--no-replace-objects', '-C', source)
    if command(*git, 'cat-file', '-t', PIN).strip() != b'commit':
        raise ValueError('missing Plane commit')
    command('tar', '-x', '-C', directory, input=command(*git, 'archive', PIN, 'apps/api'))
    api = directory / 'apps/api'
    command('uv', 'sync', '--locked', '--quiet', cwd=api,
            env={**os.environ, 'UV_PROJECT_ENVIRONMENT': str(api / '.venv')})
    (directory / 'ops').write_text(json.dumps(ops))
    db = directory / 'db'
    env = dict(PATH=os.environ['PATH'], HOME=str(directory), LANG='C.UTF-8',
               POSTGRES_HOST=str(directory), POSTGRES_DB='postgres', POSTGRES_USER='fixture',
               TRACE_DIR=str(directory), WEB_URL='https://example.invalid', DJANGO_SETTINGS_MODULE='plane.settings.test',
               REDIS_URL='unix://' + str(directory / 'unused.sock'))
    command('initdb', '-D', db, '-U', 'fixture', '-A', 'trust', '--no-locale', '-E', 'UTF8', env=env)
    # No TCP listener, no inherited PG/Django configuration or existing cluster.
    ctl = ('pg_ctl', '-D', db, '-w')
    try:
        command(*ctl, '-l', directory / 'postgres.log', '-o', f"-h '' -k {directory}", 'start', env=env)
        try:
            command(api / '.venv/bin/python', '-B', '-m', 'pytest', '-p', 'no:cacheprovider',
                    '-o', 'addopts=--nomigrations', '-q', HERE / 'reference.py', cwd=api, env=env)
        except subprocess.CalledProcessError as error:
            print(error.stdout.decode(errors='replace')[-2000:], file=sys.stderr)
            raise
        return json.loads((directory / 'observations').read_text())
    finally:
        if (db / 'postmaster.pid').exists():
            command(*ctl, '-m', 'immediate', 'stop', env=env)


def trace(seed):
    token = random.Random(seed).getrandbits(32)
    return [['create', 1, f'alpha-{token}'], ['create', 2, f'beta-{token}'],
            ['guest_edit', 1, f'changed-{token}'], ['rank', 2, 65535]]


def model(ops):
    state, events = {}, []
    for action, key, value in ops:
        if action == 'create':
            state[str(key)] = [value, 'Todo', 65535 + 10000 * len(state)]
            status = 201
        elif action == 'guest_edit':
            status = 403
        else:
            state[str(key)][2] = value
            status = 204
        order = sorted(map(int, state), key=lambda i: (state[str(i)][2], -i))
        events.append([status, order, copy.deepcopy(state)])
    return events


def candidate(directory, ops):
    target = ROOT / 'target'
    command('cargo', 'build', '--locked', '-p', 'irontomb-store', '--target-dir', target)
    debug = target / 'debug'
    binary = directory / 'candidate'
    command('rustc', '--edition=2024', HERE / 'candidate.rs', '-o', binary,
            '-L', f'dependency={debug}/deps', '--extern', f'irontomb_store={debug}/libirontomb_store.rlib')
    raw = command(binary, directory / 'fixture.sqlite',
                  input=''.join(f'{op} {key} {value}\n' for op, key, value in ops).encode())
    events = []
    for line in raw.decode().splitlines():
        status, backup = line.split('\t')
        items = json.loads(backup)['issues']
        state = {str(i['id']): [i['title'], 'Todo' if i['status'] == 'todo' else i['status'],
                                i.get('sort_order')] for i in items}
        events.append([int(status) if status.isdigit() else status, [i['id'] for i in items], state])
    return events


def observe(events):
    before = {}
    for status, order, state in events:
        effects = {key: state.get(key) for key in state.keys() | before.keys()
                   if before.get(key) != state.get(key)}
        permitted = {200: True, 201: True, 204: True, 403: False}.get(status)
        yield dict(status=status, permitted=permitted, order=order,
                   effects=effects, state=state)
        before = state


def compare(ops, reference_events, model_events, candidate_events):
    if not ops or any(len(stream) != len(ops) for stream in (reference_events, model_events, candidate_events)):
        raise ValueError('empty or incomplete replay')
    differences = []
    for label, stream in [('model', model_events), ('candidate', candidate_events)]:
        for step, (expected, actual) in enumerate(zip(observe(reference_events), observe(stream)), 1):
            fields = [field for field in expected if expected[field] != actual[field]]
            if 'unsupported' in (expected['status'], actual['status']):
                fields.append('unsupported')
            if fields:
                differences.append(dict(step=step, runner=label, fields=fields))
    return differences


def self_test():
    ops = trace(42)
    baseline = model(ops)
    if compare(ops, baseline, baseline, baseline):
        raise AssertionError('identity')
    for case in [([], [], [], []), (ops, [], baseline, baseline), (ops, baseline, baseline, [])]:
        try:
            compare(*case)
        except ValueError:
            continue
        raise AssertionError('missing runner or zero cases accepted')
    for index, value, field in [(0, 500, 'status'), (1, [1, 2], 'order'), (2, {}, 'effects')]:
        broken = copy.deepcopy(baseline)
        broken[-1][index] = value
        if field not in compare(ops, baseline, baseline, broken)[0]['fields']:
            raise AssertionError(field)
    print('7 comparator controls passed (synthetic only; not reference evidence)')


def main():
    parser = argparse.ArgumentParser(description=__doc__, epilog='Requires uv per Plane lock, PostgreSQL binaries, Cargo and rustc. Supply a local Plane clone via PLANE_REPO (default ../plane).')
    parser.add_argument('--seed', type=int, default=42)
    parser.add_argument('--steps', type=int, choices=range(1, 5), default=4)
    parser.add_argument('--self-test', action='store_true')
    parser.add_argument('--reverse', action='store_true', help='negative control: reverse final reference order')
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return 0
    ops = trace(args.seed)[:args.steps]
    report = dict(seed=args.seed, count=0, plane=PIN, head=command('git', 'rev-parse', 'HEAD').decode().strip(),
                  operations=ops, reverse=args.reverse, python=sys.version.split()[0])
    destination = ROOT / 'target/differential'
    destination.mkdir(parents=True, exist_ok=True)
    try:
        with tempfile.TemporaryDirectory(prefix='i08-', dir='/tmp') as temp:
            directory = Path(temp)
            report['model'] = model(ops)
            report['reference'] = reference(directory, ops, os.environ.get('PLANE_REPO', '../plane'))
            report['candidate'] = candidate(directory, ops)
            for tool in ['uv', 'pg_ctl', 'rustc', 'cargo']:
                report[tool] = command(tool, '--version').decode().strip()
            expected = copy.deepcopy(report['reference'])
            if args.reverse:
                if len(expected[-1][1]) < 2:
                    raise ValueError('cannot reverse singleton')
                expected[-1][1].reverse()
            diffs = compare(ops, expected, report['model'], report['candidate'])
            report.update(count=len(ops), differences=diffs)
            report['candidate_observations'] = list(observe(report['candidate']))
            report['reproducers'] = []
            for diff in diffs:
                # Shortest prefix reaching this runner's specific failing step.
                # Never move a final-step injection onto an earlier operation.
                step = diff['step']
                argv = ['scripts/differential.sh', '--seed', str(args.seed), '--steps', str(step)]
                if args.reverse and step == len(ops):
                    argv.append('--reverse')
                report['reproducers'].append(dict(difference=diff, operations=ops[:step], argv=argv))
            print(f'{len(ops)} operations; differences: {diffs}')
            return int(bool(diffs))
    except (OSError, subprocess.SubprocessError, ValueError) as exc:
        report['failure'] = type(exc).__name__
        print(f'replay failed: {exc}', file=sys.stderr)
        return 2
    finally:
        with tempfile.NamedTemporaryFile(mode='w', prefix=f'seed-{args.seed}-', suffix='.json',
                                         dir=destination, delete=False) as out:
            json.dump(report, out, indent=2, sort_keys=True)
            print(out.name)


if __name__ == '__main__':
    sys.exit(main())
