import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path

import parity


class Ledger(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.row = dict(source='routes.ts', owner='I14', status='missing', members=['board', 'tickets'])
        self.data = {
            'references': {'plane': 'a' * 40, 'plane_mcp': 'b' * 40},
            'capabilities': {'board': self.row},
        }

    def check(self):
        parity.validate(self.data, {'I14'}, self.root)

    def test_checked_in_inventory(self):
        ledger = parity.load()
        self.assertEqual(ledger['references'], {
            'plane': '64bcbdff3e02164be9a35b89485cd66eb83614fe',
            'plane_mcp': '44112ce6e2110fb9fa0e81f1ed9125877db77737',
        })
        rows = ledger['capabilities']
        for key, member in [('sign_in', 'login'), ('work_items', ':workspaceSlug/projects/:projectId/issues'),
                            ('api', 'api/public/'), ('app_api', 'issue'), ('external_api', 'work_item'),
                            ('contracts', 'api/test_*.py'), ('contracts', 'app/test_*.py'), ('admin', 'general'),
                            ('spaces', 'issues/:anchor'), ('live', 'WS /collaboration/'), ('tools', 'tool registry')]:
            self.assertIn(member, rows[key]['members'])

    def test_aliases_and_unsupported_endpoint(self):
        self.data['capabilities']['legacy'] = dict(source='urls.py', owner='I14', status='unsupported',
                                                  members=['GET /legacy'], reason='Removed upstream')
        self.check()
        del self.data['capabilities']['legacy']['reason']
        with self.assertRaisesRegex(ValueError, 'unsupported without reason'):
            self.check()

    def test_alias_cannot_be_counted_twice(self):
        self.data['capabilities']['other'] = dict(self.row, members=['tickets'])
        with self.assertRaisesRegex(ValueError, 'duplicate member'):
            self.check()

    def test_duplicate_key_is_rejected(self):
        path = self.root / 'duplicate.toml'
        path.write_text('[capabilities.board]\n[capabilities.board]\n')
        with self.assertRaises(tomllib.TOMLDecodeError):
            parity.load(path)

    def test_bad_metadata(self):
        for field, value in [('source', ' '), ('source', '../outside'), ('reference', 'unknown'),
                             ('owner', 'I99'), ('status', 'done'), ('members', []), ('members', [' '])]:
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.data['capabilities']['board'] = dict(self.row, **{field: value})
                self.check()

    def test_required_fields(self):
        for field in self.row:
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.data['capabilities']['board'] = {k: v for k, v in self.row.items() if k != field}
                self.check()

    def test_invalid_key_and_empty_inventory(self):
        for rows in [{}, {'Board alias': self.row}, {'': self.row}]:
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                self.data['capabilities'] = rows
                self.check()

    def test_unpinned_reference(self):
        for value in ['main', 'abcdef0', '0' * 40, None]:
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, 'invalid revision'):
                self.data['references']['plane'] = value
                self.check()

    def test_web_fallback_is_separate_from_core(self):
        rows = parity.load()['capabilities'].values()
        core = [m for r in rows if r['source'] == 'apps/web/app/routes/core.ts' for m in r['members']]
        self.assertEqual(len(core), 68)
        self.assertNotIn('*', core)
        self.assertEqual([r['members'] for r in rows if r['source'] == 'apps/web/app/routes.ts'], [['*']])

    def prepare_replay(self):
        def git(*args):
            subprocess.run(['git', '-C', str(self.root), *args], check=True, capture_output=True)

        git('init', '-q')
        self.row.update(status='verified', command='replay board.trace', fixture='board.trace', evidence='result.txt')
        (self.root / 'board.trace').write_text('open tickets')
        (self.root / 'result.txt').write_text('board opened')
        (self.root / 'roadmap').mkdir()
        (self.root / 'roadmap/parity.toml').write_text('[references]')
        (self.root / 'copy').write_text('open tickets')
        (self.root / 'link').symlink_to('result.txt')
        git('add', '.')
        git('-c', 'user.name=Test', '-c', 'user.email=test@example.invalid', 'commit', '-qm', 'fixture')
        (self.root / 'untracked').write_text('local only')

    def test_reject_repository_metadata_and_aliases(self):
        self.prepare_replay()
        for name in ['.git/config', 'roadmap/parity.toml', 'board.trace', 'copy', 'link', 'untracked',
                     './result.txt', 'roadmap/../result.txt', '/etc/hosts']:
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, 'no reproducible evidence'):
                self.row['evidence'] = name
                self.check()
        self.row['evidence'] = 'result.txt'
        (self.root / 'result.txt').write_text('uncommitted changes')
        with self.assertRaisesRegex(ValueError, 'no reproducible evidence'):
            self.check()

    def test_linked_worktree_git_file(self):
        self.prepare_replay()
        worktree = self.root / 'linked'
        subprocess.run(['git', '-C', str(self.root), 'worktree', 'add', '--detach', str(worktree)],
                       check=True, capture_output=True)
        self.root = worktree
        self.check()
        self.row.update(fixture='.git', evidence='.git')
        with self.assertRaisesRegex(ValueError, 'no reproducible evidence'):
            self.check()

    def test_verified_requires_replay_material(self):
        self.prepare_replay()
        self.check()
        for field, value in [('command', '  '), ('command', True), ('fixture', '../board.trace'),
                             ('fixture', 'absent'), ('evidence', 'absent'), ('evidence', None)]:
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, 'no reproducible evidence'):
                self.data['capabilities']['board'] = dict(self.row, **{field: value})
                self.check()
        self.data['capabilities']['board'] = self.row
        (self.root / 'result.txt').write_text('')
        with self.assertRaisesRegex(ValueError, 'no reproducible evidence'):
            self.check()
        del self.row['evidence']
        with self.assertRaisesRegex(ValueError, 'no reproducible evidence'):
            self.check()
