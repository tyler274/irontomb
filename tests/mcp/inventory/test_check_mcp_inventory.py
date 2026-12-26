import copy
import json
import shutil
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / 'scripts'))
import check_mcp_inventory as inventory


class Inventory(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        shutil.copytree(ROOT / 'tests/mcp/inventory', self.root / 'tests/mcp/inventory')
        (self.root / 'roadmap').mkdir()
        shutil.copy(ROOT / 'roadmap/mcp.toml', self.root / 'roadmap/mcp.toml')
        self.data = tomllib.loads((self.root / 'roadmap/mcp.toml').read_text())
        self.expected = json.loads((self.root / 'tests/mcp/inventory/expected.json').read_text())

    def check(self):
        inventory.validate(self.data, self.expected, self.root)

    def test_checked_in_inventory(self):
        ledger = inventory.load()
        self.assertEqual(ledger['reference']['plane_mcp'], inventory.PIN)
        self.assertEqual(ledger['observed']['tools'], 33)
        self.assertEqual(ledger['observed']['operations'], 233)
        self.assertEqual(ledger['drift']['operations'], 0)
        self.assertIn('No drift', ledger['drift']['explanation'])
        categories = {row['compatibility'] for row in ledger['operation']}
        self.assertEqual(categories, set(inventory.CATEGORIES))

    def test_count_drift_fails(self):
        self.data['observed']['operations'] = 232
        with self.assertRaisesRegex(ValueError, 'observed counts'):
            self.check()
        self.data['observed']['operations'] = 233
        self.data['drift']['operations'] = 1
        with self.assertRaisesRegex(ValueError, 'drift counts'):
            self.check()

    def test_duplicate_operation_fails(self):
        self.data['operation'].append(copy.deepcopy(self.data['operation'][0]))
        with self.assertRaisesRegex(ValueError, 'duplicate or missing operation'):
            self.check()

    def test_missing_operation_fails(self):
        self.data['operation'] = [row for row in self.data['operation'] if row['action'] != 'upload_from_url']
        self.data['observed']['operations'] = len(self.data['operation'])
        self.data['observed']['open_world'] = 0
        self.data['drift']['operations'] = -1
        self.data['drift']['explanation'] = 'Removed 1 operation from the recounted catalog.'
        with self.assertRaisesRegex(ValueError, 'operation count|catalog mismatch'):
            self.check()

    def test_invalid_compatibility_fails(self):
        self.data['operation'][0]['compatibility'] = 'partial'
        with self.assertRaisesRegex(ValueError, 'mapped category'):
            self.check()

    def test_missing_justification_fails(self):
        self.data['operation'][0]['justification'] = ' '
        with self.assertRaisesRegex(ValueError, 'justification'):
            self.check()

    def test_stub_as_passing_fails(self):
        self.data['operation'][0]['justification'] = 'Stub passing implementation.'
        with self.assertRaisesRegex(ValueError, 'stub or passing'):
            self.check()
        self.data['operation'][0]['justification'] = 'Inventory only.'
        self.data['operation'][0]['status'] = 'verified'
        with self.assertRaisesRegex(ValueError, 'stub-as-passing'):
            self.check()

    def test_missing_fixture_fails(self):
        path = self.root / 'tests/mcp/inventory/fixtures/alias.json'
        path.unlink()
        with self.assertRaisesRegex(ValueError, 'unreadable fixture'):
            self.check()

    def test_schema_drift_fails(self):
        self.data['operation'][0]['requires'] = ['invented']
        with self.assertRaisesRegex(ValueError, 'requires drifted'):
            self.check()


if __name__ == '__main__':
    unittest.main()
