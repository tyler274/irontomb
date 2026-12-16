import re
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def validate(data, issues):
    if not data['capabilities']:
        raise ValueError('empty ledger')
    for key, row in data['capabilities'].items():
        ref = row.get('reference', 'plane')
        if not re.fullmatch('[0-9a-f]{40}', data['references'][ref]):
            raise ValueError(f'{key}: missing pinned reference')
        if not row['source'] or row['owner'] not in issues:
            raise ValueError(f'{key}: missing source or owner')
        if row['status'] not in ('missing', 'partial', 'verified'):
            raise ValueError(f'{key}: unknown status')
        if row['status'] == 'verified' and not all(row.get(k) for k in ('fixture', 'command', 'evidence')):
            raise ValueError(f'{key}: no reproducible evidence')


class Ledger(unittest.TestCase):
    def test_ledger(self):
        ledger = tomllib.loads((ROOT / 'roadmap/parity.toml').read_text())
        issues = tomllib.loads((ROOT / 'roadmap/backlog.toml').read_text())['issues']
        validate(ledger, issues)
        ledger['capabilities']['unsupported'] = dict(source='alias', owner='I08', status='verified')
        with self.assertRaisesRegex(ValueError, 'no reproducible evidence'):
            validate(ledger, issues)

    def test_duplicate_key_is_rejected(self):
        with self.assertRaises(tomllib.TOMLDecodeError):
            tomllib.loads('[capabilities.alias]\n[capabilities.alias]')
