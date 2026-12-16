"""Validate the capability inventory offline. Never execute ledger commands."""
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def text(value):
    return isinstance(value, str) and bool(value.strip()) and value == value.strip()


def relative(value):
    return text(value) and '\\' not in value and not {'', '.', '..'}.intersection(value.split('/'))


def artifact(root, name):
    if not relative(name):
        return False
    path = (root / name).resolve()
    return path.is_relative_to(root.resolve()) and path.is_file() and path.stat().st_size > 0


def validate(data, issues, root=ROOT):
    refs = data.get('references')
    if not isinstance(refs, dict) or not {'plane', 'plane_mcp'} <= refs.keys():
        raise ValueError('missing reference pins')
    for ref, sha in refs.items():
        if not text(sha) or not re.fullmatch('[0-9a-f]{40}', sha) or sha == '0' * 40:
            raise ValueError(f'{ref}: invalid revision')

    rows = data.get('capabilities')
    if not isinstance(rows, dict) or not rows:
        raise ValueError('empty ledger')
    seen = set()
    for key, row in rows.items():
        if not re.fullmatch('[a-z][a-z0-9_]*', key) or not isinstance(row, dict):
            raise ValueError(f'{key}: invalid capability')
        ref = row.get('reference', 'plane')
        source = row.get('source')
        if not text(ref) or ref not in refs or not relative(source):
            raise ValueError(f'{key}: invalid provenance')
        if not text(row.get('owner')) or row['owner'] not in issues:
            raise ValueError(f'{key}: unknown owner')
        members = row.get('members')
        if not isinstance(members, list) or not members or not all(map(text, members)):
            raise ValueError(f'{key}: missing inventory members')
        for member in members:
            identity = (ref, source, member)
            if identity in seen:
                raise ValueError(f'{key}: duplicate member {member}')
            seen.add(identity)
        status = row.get('status')
        if status not in ('missing', 'partial', 'unsupported', 'verified'):
            raise ValueError(f'{key}: unknown status')
        if status == 'unsupported' and not text(row.get('reason')):
            raise ValueError(f'{key}: unsupported without reason')
        # Reviewers replay the command; file presence is not a parity verdict.
        if status == 'verified' and not (
            text(row.get('command')) and artifact(root, row.get('fixture'))
            and artifact(root, row.get('evidence'))
        ):
            raise ValueError(f'{key}: no reproducible evidence')


def load(path=ROOT / 'roadmap/parity.toml'):
    # TOML table names are the stable keys; duplicate declarations fail at parse time.
    ledger = tomllib.loads(path.read_text())
    issues = tomllib.loads((ROOT / 'roadmap/backlog.toml').read_text())['issues']
    validate(ledger, issues)
    return ledger


if __name__ == '__main__':
    try:
        ledger = load()
    except (OSError, ValueError) as error:
        raise SystemExit(f'Invalid parity ledger: {error}') from None
    print(f"Validated {len(ledger['capabilities'])} inventory rows; no parity checks executed.")
