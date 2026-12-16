#!/usr/bin/env python3
"""Read-only Linear migration. Never publish this output or the source pages.

python3 scripts/linear_import.py --out ~/private/snapshot --issues ~/private/issues*.json \
    --teams ~/private/teams.json --projects ~/private/projects.json \
    --comments TYL-1=~/private/comments.json --dry-run

Repeat without --dry-run to retain pages. Supply additional pages on later runs;
use --out alone to verify and rebuild. Each file is an MCP object (issues,
teams, projects, comments), a row array, or a list of page objects. Pass comment
pages as KEY=PATH or UUID=PATH. --graphql resumes a single export using
LINEAR_API_KEY. Use a separate directory per workspace. No deletion is inferred.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import tempfile
import time
from urllib.error import HTTPError, URLError
import urllib.request

REPO = Path(__file__).resolve().parents[1]
FIELDS = {
    'teams': 'id key name',
    'projects': 'id name description url archivedAt teams { nodes { id name } }',
    'issues': '''uuid: id id: identifier title description url priority createdAt updatedAt archivedAt
        state { name type } team { id } project { id } assignee { id } parent { id }
        cycle { id } labels { nodes { id name } }''',
    'comments': 'id body createdAt updatedAt user { id } issue { id }',
}


def external(path):
    path = Path(path).expanduser().resolve()
    if path == REPO or REPO in path.parents or any((p / '.git').exists() for p in (path, *path.parents)):
        raise ValueError('private files must be outside repositories')
    return path


def encode(obj):
    return (json.dumps(obj, sort_keys=True, ensure_ascii=False, allow_nan=False) + '\n').encode()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def save(path, data):
    if path.is_symlink():
        raise ValueError('refusing output symlink')
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        try:
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
            os.replace(f.name, path)
        finally:
            Path(f.name).unlink(missing_ok=True)


def pages(path, kind):
    value = json.loads(external(path).read_bytes())
    if isinstance(value, list):
        if value and all(isinstance(v, dict) and isinstance(v.get(kind), list) for v in value):
            yield from value
            return
        value = {kind: value}
    if not isinstance(value, dict) or not isinstance(value.get(kind), list) or value.get('errors'):
        raise ValueError('invalid or failed MCP page')
    yield value


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def graphql(kind, cursor):
    token = os.environ.get('LINEAR_API_KEY')
    if not token:
        raise ValueError('set LINEAR_API_KEY')
    query = '''query Snapshot($after: String) {
        %s(first: 50, after: $after, includeArchived: true) {
            nodes { %s } pageInfo { hasNextPage endCursor }
        }
    }''' % (kind, FIELDS[kind])
    req = urllib.request.Request('https://api.linear.app/graphql',
                                 encode({'query': query, 'variables': {'after': cursor}}),
                                 {'Authorization': token, 'Content-Type': 'application/json'})
    opener = urllib.request.build_opener(NoRedirect())
    for attempt in range(5):
        delay = 2 ** attempt
        try:
            with opener.open(req, timeout=45) as response:
                result = json.load(response)
            errors = result.get('errors')
            if not errors:
                connection = result['data'][kind]
                info = connection['pageInfo']
                return {kind: connection['nodes'], 'hasNextPage': info['hasNextPage'],
                        'nextCursor': info['endCursor']}
            if not all(e.get('extensions', {}).get('code') == 'RATELIMITED' for e in errors):
                raise ValueError('GraphQL rejected snapshot query for ' + kind)
        except HTTPError as exc:
            if exc.code not in (429, 500, 502, 503, 504):
                raise ValueError(f'GraphQL HTTP {exc.code} for {kind}') from None
            retry = exc.headers.get('Retry-After', '')
            if retry.isdigit():
                delay = max(delay, int(retry))
        if attempt < 4:
            time.sleep(delay)
    raise ValueError('GraphQL temporarily unavailable; rerun to resume')


def text(value):
    if not isinstance(value, str) or not value.strip():
        raise ValueError('missing required identifier or text')
    return value


def convert(records, ids):
    rows = {kind: {} for kind in FIELDS}
    owners = {}
    pending = {}
    for entry in records:
        kind, owner, page = entry['kind'], entry['owner'], entry['page']
        pending[kind, owner] = bool(page.get('hasNextPage'))
        for row in page[kind]:
            key = text(row.get('uuid') or row.get('id'))
            if kind == 'comments':
                owners[key] = text(owner or row.get('issueId') or (row.get('issue') or {}).get('id'))
            rows[kind][key] = row
    issues = rows['issues']
    aliases = {}
    for uuid, row in issues.items():
        for alias in (uuid, text(row.get('id'))):
            if aliases.setdefault(alias, uuid) != uuid:
                raise ValueError('ambiguous issue key; check source UUIDs')
    comments = {key: [] for key in issues}
    unresolved = 0
    for cid, row in sorted(rows['comments'].items(), key=lambda pair: (pair[1].get('createdAt') or '', pair[0])):
        uuid = aliases.get(owners[cid])
        if uuid is None:
            unresolved += 1
        else:
            comments[uuid].append(text(row.get('body')))
    for uuid in sorted(issues.keys() - ids.keys()):
        ids[uuid] = len(ids) + 1
    board = []
    missing = {'team': 0, 'project': 0, 'parent': 0}
    statuses = {}
    for uuid, number in sorted(ids.items(), key=lambda item: item[1]):
        row = issues[uuid]
        state = row.get('state') or {}
        source = (row.get('statusType') or state.get('type') or row.get('status') or 'unknown').lower()
        statuses[source] = statuses.get(source, 0) + 1
        status = 'todo'
        if source in ('started', 'in progress', 'in_progress'):
            status = 'in_progress'
        elif source in ('completed', 'done', 'canceled', 'cancelled'):
            status = 'done'
        for field, targets in [('team', rows['teams']), ('project', rows['projects']), ('parent', aliases)]:
            nested = row.get(field)
            ref = row.get(field + 'Id') or (nested.get('id') if isinstance(nested, dict) else None)
            if ref and ref not in targets:
                missing[field] += 1
        description = row.get('description')
        if description is not None and not isinstance(description, str):
            raise ValueError('invalid description')
        board.append({'id': number, 'title': f"[{row['id']}] {text(row.get('title'))}",
                      'description': description or '', 'status': status, 'comments': comments[uuid]})
    report = {'counts': {k: len(v) for k, v in rows.items()}, 'missingReferences': missing,
              'unmatchedComments': unresolved, 'openCursors': sum(pending.values()),
              'archivedIssues': sum(bool(r.get('archivedAt')) for r in issues.values()),
              'missingIssueUUIDs': sum(not r.get('uuid') for r in issues.values()), 'statuses': statuses}
    sidecar = {'version': 1, 'ids': ids, 'entities': rows, 'commentOwners': owners, 'report': report}
    return {'version': 1, 'issues': board}, sidecar


def run(args):
    out = external(args.out)
    if out.exists() and (not out.is_dir() or out.stat().st_mode & 0o077 or out.stat().st_uid != os.getuid()):
        raise ValueError('use a dedicated private output directory (mode 0700)')
    if not args.dry_run:
        out.mkdir(mode=0o700, parents=True, exist_ok=True)
    manifest = out / 'snapshot.json'
    if manifest.is_symlink():
        raise ValueError('refusing manifest symlink')
    state = json.loads(manifest.read_bytes()) if manifest.exists() else {'version': 1, 'pages': [], 'ids': {}, 'api': {}}
    if state['version'] != 1 or sorted(state['ids'].values()) != list(range(1, len(state['ids']) + 1)):
        raise ValueError('invalid snapshot version or ID map')
    records = []
    seen = set()
    for checksum in state['pages']:
        if len(checksum) != 64 or not all(c in '0123456789abcdef' for c in checksum):
            raise ValueError('invalid checksum')
        path = out / (checksum + '.json')
        if path.is_symlink():
            raise ValueError('refusing snapshot symlink')
        data = path.read_bytes()
        if digest(data) != checksum:
            raise ValueError('snapshot page checksum mismatch')
        records.append(json.loads(data))
        seen.add(checksum)

    def append(kind, owner, page, api=False):
        record = {'kind': kind, 'owner': owner, 'page': page}
        data = encode(record)
        checksum = digest(data)
        if checksum not in seen:
            convert([*records, record], state['ids'].copy())
            if not args.dry_run:
                save(out / (checksum + '.json'), data)
            state['pages'].append(checksum)
            records.append(record)
            seen.add(checksum)
        if api:
            state['api'][kind] = text(page['nextCursor']) if page['hasNextPage'] else None
        if not args.dry_run:
            save(manifest, encode(state))

    for kind in FIELDS:
        for spec in getattr(args, kind) or []:
            owner, path = None, spec
            if kind == 'comments' and '=' in spec:
                owner, path = spec.split('=', 1)
            for page in pages(path, kind):
                append(kind, owner, page)
    if args.graphql:
        for kind in FIELDS:
            cursors = set()
            while kind not in state['api'] or state['api'][kind] is not None:
                cursor = state['api'].get(kind)
                if cursor in cursors:
                    raise ValueError('GraphQL cursor repeated')
                cursors.add(cursor)
                append(kind, None, graphql(kind, cursor), api=True)
    if not records:
        raise ValueError('no pages supplied or saved')
    board, sidecar = convert(records, state['ids'])
    if not args.dry_run:
        outputs = {'linear.json': encode(sidecar), 'board.json': encode(board)}
        state['sha256'] = {name: digest(data) for name, data in outputs.items()}
        save(manifest, encode(state))
        for name, data in outputs.items():
            save(out / name, data)
    return sidecar['report']


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--out', required=True)
    for kind in FIELDS:
        parser.add_argument('--' + kind, nargs='+', action='extend', metavar='FILE')
    parser.add_argument('--graphql', action='store_true', help='resume read-only API export')
    parser.add_argument('--dry-run', action='store_true', help='report only; no files created or modified')
    try:
        print(json.dumps(run(parser.parse_args(argv)), sort_keys=True))
    except (OSError, URLError, ValueError, KeyError, AttributeError, TypeError) as exc:
        parser.error(str(exc) if type(exc) is ValueError else f'invalid input or I/O failure ({type(exc).__name__})')


if __name__ == '__main__':
    main()
