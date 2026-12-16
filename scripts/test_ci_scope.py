import json
import subprocess
import unittest
from unittest.mock import Mock, mock_open, patch

from ci_scope import JOBS, check_results, classify, event_scope, lanes, main, select


def workspace():
    # No direct core -> MCP edge: only transitive traversal can select it.
    edges = {'crates/core': [], 'crates/store': ['crates/core'],
             'apps/mcp': ['crates/store'], 'apps/web': ['crates/core'],
             'crates/linear-export': []}
    return {'workspace_root': '/repo', 'workspace_members': list(edges), 'packages': [
        {'id': root, 'name': 'irontomb-' + root.split('/')[1],
         'manifest_path': f'/repo/{root}/Cargo.toml',
         'dependencies': [{'path': f'/repo/{dep}'} for dep in deps]}
        for root, deps in edges.items()
    ]}


class ScopeTests(unittest.TestCase):
    def setUp(self):
        # The Nix selector sandbox has only Python and these two scripts.
        mock = patch('ci_scope.metadata', return_value=workspace())
        self.metadata = mock.start()
        self.addCleanup(mock.stop)

    def test_dependencies(self):
        self.assertEqual(classify(['crates/core/src/lib.rs']), 'core mcp store web')
        self.assertEqual(classify(['crates/store/src/lib.rs']), 'mcp store')
        self.assertEqual(classify(['apps/mcp/src/main.rs']), 'mcp')
        self.assertEqual(classify(['apps/web/index.html']), 'web')
        self.metadata.return_value['packages'][3]['dependencies'].append({'path': '/repo/crates/store'})
        self.assertEqual(classify(['crates/store/new.rs']), 'mcp store web')

    def test_lanes(self):
        self.assertEqual(lanes('web'), {'host', 'wasm', 'ui', 'policy'})
        self.assertEqual(lanes('mcp store'), {'host', 'mcp', 'policy'})
        self.assertEqual(lanes('docs'), {'policy'})
        self.assertEqual(lanes('core mcp store web'), set(JOBS))
        self.assertEqual(lanes('workspace'), set(JOBS))

    def test_only_known_docs_can_skip(self):
        self.assertEqual(classify(['docs/new file.md', 'README.md']), 'docs')
        self.assertEqual(classify([]), 'workspace')
        for path in ['Cargo.lock', 'flake.lock', 'rust-toolchain.toml', 'crates/core/Cargo.toml',
                     '.github/workflows/ci.yml', 'unknown.md', 'apps/desktop/main.rs', 'scripts/run',
                     'crates/linear-export/src/main.rs', 'verification/verus/board.rs']:
            with self.subTest(path=path):
                self.assertEqual(classify(['README.md', path]), 'workspace')

    def test_deleted_member_or_missing_metadata(self):
        data = self.metadata.return_value
        data['packages'].pop(2)
        data['workspace_members'].remove('apps/mcp')
        self.assertEqual(classify(['apps/mcp/src/main.rs']), 'workspace')
        self.metadata.side_effect = subprocess.CalledProcessError(1, 'cargo')
        self.assertEqual(classify(['apps/web/src/main.rs']), 'workspace')

    def test_merge_base_staged_rename_deleted_untracked(self):
        run = Mock(side_effect=[b'false', b'abc\n', b'README.md\0',
                                b'apps/web/old\0docs/new.md\0', b'crates/store/deleted\0',
                                b'apps/mcp/new\nfile.rs\0'])
        self.assertEqual(select('main', run), 'mcp store web')
        self.assertEqual(run.call_args_list[1].args, ('merge-base', '--', 'main', 'HEAD'))
        self.assertIn('abc', run.call_args_list[2].args)
        self.assertIn('--cached', run.call_args_list[3].args)
        for call in run.call_args_list[2:5]:
            self.assertIn('--no-renames', call.args)
        self.assertIn('--others', run.call_args_list[5].args)
        untracked = Mock(side_effect=[b'false', b'abc', b'', b'', b'', b'apps/web/new.rs\0'])
        self.assertEqual(select('main', untracked), 'web')

    def test_missing_history_or_failed_diff(self):
        for responses in [[b'true'], [b'false', b''],
                          [b'false', b'abc', b'README.md\0', subprocess.CalledProcessError(1, 'git')]]:
            self.assertEqual(select('main', Mock(side_effect=responses)), 'workspace')

    @patch('ci_scope.select', return_value='docs')
    def test_events(self, select_pr):
        for event in ('push', 'merge_group', 'workflow_dispatch', 'unknown'):
            self.assertEqual(event_scope(event, 'abc'), 'workspace')
        self.assertEqual(event_scope('pull_request', ''), 'workspace')
        select_pr.assert_not_called()
        self.assertEqual(event_scope('pull_request', 'abc'), 'docs')
        select_pr.assert_called_once_with('abc')
        self.assertEqual(event_scope(None, None), 'docs')
        select_pr.assert_called_with('origin/main')

    def test_full_event_outputs(self):
        output = mock_open()
        with patch('sys.argv', ['scope', '--full', '--github-output', 'result']), \
                patch('builtins.open', output), patch('ci_scope.select') as select_pr:
            self.assertEqual(main(), 0)
        select_pr.assert_not_called()
        written = ''.join(call.args[0] for call in output().write.call_args_list)
        self.assertEqual(written, 'scope=workspace\n' + ''.join(f'{job}=true\n' for job in JOBS))

    def test_required_result(self):
        for scope in ('docs', 'workspace', 'web', 'mcp store'):
            expected = {job: 'success' if job in lanes(scope) else 'skipped' for job in JOBS}
            self.assertTrue(check_results(scope, expected))
            for job in JOBS:
                partial = expected.copy()
                del partial[job]
                self.assertFalse(check_results(scope, partial))
                for result in {'cancelled', 'failure', 'skipped', 'success', ''} - {expected[job]}:
                    self.assertFalse(check_results(scope, {**partial, job: result}))
        for scope in ('', 'workspace ', 'web web', 'unknown'):
            with self.assertRaises(ValueError):
                check_results(scope, {})

    def test_guard_checks_selector_itself(self):
        needs = {job: {'result': 'success'} for job in JOBS}
        for status in ('success', 'skipped', 'cancelled', 'failure'):
            needs['scope'] = {'result': status, 'outputs': {'scope': 'workspace'}}
            with patch('sys.argv', ['scope', '--verify', json.dumps(needs)]):
                self.assertEqual(main(), 0 if status == 'success' else 1)
