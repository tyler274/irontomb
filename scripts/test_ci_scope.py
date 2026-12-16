import subprocess
import unittest
from unittest.mock import Mock, mock_open, patch

from ci_scope import check_results, classify, lanes, main, select


class ScopeTests(unittest.TestCase):
    def test_dependencies(self):
        self.assertEqual(classify(['crates/core/src/lib.rs']), 'core mcp store web')
        self.assertEqual(classify(['crates/store/src/lib.rs']), 'mcp store')
        self.assertEqual(classify(['apps/mcp/src/main.rs']), 'mcp')
        self.assertEqual(classify(['apps/web/index.html']), 'web')
        self.assertEqual(lanes('web'), {'host', 'wasm'})
        self.assertEqual(lanes('mcp store'), {'host'})

    def test_only_known_docs_can_skip(self):
        self.assertEqual(classify(['docs/new file.md', 'README.md']), 'docs')
        self.assertEqual(classify([]), 'workspace')
        for path in ['Cargo.lock', 'flake.lock', 'rust-toolchain.toml', 'crates/core/Cargo.toml',
                     '.github/workflows/ci.yml', 'unknown.md', 'apps/desktop/main.rs', 'scripts/run']:
            with self.subTest(path=path):
                self.assertEqual(classify(['README.md', path]), 'workspace')

    def test_merge_base_staged_deleted_untracked(self):
        run = Mock(side_effect=[b'abc\n', b'README.md\0', b'apps/web/old\0docs/new.md\0',
                                b'crates/store/deleted\0', b'apps/mcp/new\nfile\0'])
        self.assertEqual(select('main', run), 'mcp store web')
        self.assertEqual(run.call_args_list[0].args, ('merge-base', '--', 'main', 'HEAD'))
        self.assertIn('abc', run.call_args_list[1].args)
        self.assertIn('--cached', run.call_args_list[2].args)
        for call in run.call_args_list[1:4]:
            self.assertIn('--no-renames', call.args)
        self.assertIn('--others', run.call_args_list[4].args)

    def test_missing_history_or_failed_diff(self):
        for responses in [[b''], [b'abc', b'README.md\0', subprocess.CalledProcessError(1, 'git')]]:
            self.assertEqual(select('main', Mock(side_effect=responses)), 'workspace')

    def test_full_event_outputs(self):
        output = mock_open()
        with patch('sys.argv', ['scope', '--full', '--github-output', 'result']), \
                patch('builtins.open', output), patch('ci_scope.select') as select_pr:
            self.assertEqual(main(), 0)
        select_pr.assert_not_called()
        written = ''.join(call.args[0] for call in output().write.call_args_list)
        self.assertEqual(written, 'scope=workspace\nhost=true\nwasm=true\n')

    def test_required_result(self):
        self.assertTrue(check_results('docs', {'host': 'skipped', 'wasm': 'skipped'}))
        self.assertTrue(check_results('workspace', {'host': 'success', 'wasm': 'success'}))
        self.assertFalse(check_results('workspace', {'host': 'success'}))
        for result in ['cancelled', 'failure', 'skipped', '']:
            self.assertFalse(check_results('web', {'host': 'success', 'wasm': result}))
        with self.assertRaises(ValueError):
            check_results('', {})
