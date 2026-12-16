import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

if __package__:
    from . import linear_import as importer
else:
    import linear_import as importer


class Migration(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.out = self.root / 'snapshot'
        self.issue = {'id': 'EX-2', 'uuid': 'b', 'title': 'Example', 'description': 'Body',
                      'teamId': 't', 'projectId': 'p', 'labels': ['bug'], 'statusType': 'started'}
        self.source = self.fixture('issues', {'issues': [self.issue], 'hasNextPage': True})

    def fixture(self, name, value):
        path = self.root / (name + '.json')
        path.write_text(json.dumps(value))
        return str(path)

    def invoke(self, *args):
        stdout = io.StringIO()
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(io.StringIO()):
            importer.main(['--out', str(self.out), *args])
        return json.loads(stdout.getvalue())

    def read(self, name):
        return json.loads((self.out / (name + '.json')).read_bytes())

    def test_replay_and_resume(self):
        self.assertEqual(self.invoke('--issues', self.source, '--dry-run')['openCursors'], 1)
        self.assertFalse(self.out.exists())
        self.invoke('--issues', self.source)
        next_issue = {'id': 'EX-1', 'uuid': 'a', 'title': 'Earlier', 'archivedAt': '2024',
                      'statusType': 'completed', 'parentId': 'b', 'team': 'Example'}
        args = ['--issues', self.source, self.fixture('more', [next_issue]),
                '--teams', self.fixture('teams', {'teams': [{'id': 't'}]}),
                '--projects', self.fixture('projects', [{'id': 'p', 'teams': ['t', 'u']}]),
                '--comments', 'EX-2=' + self.fixture('comments', {'comments': [{'id': 'c', 'body': 'test'}]})]
        report = self.invoke(*args)
        self.assertEqual(report['openCursors'], 0)
        self.assertEqual(report['archivedIssues'], 1)
        self.assertFalse(any(report['missingReferences'].values()))
        self.assertEqual(self.read('board'), {'version': 1, 'issues': [
            {'id': 1, 'title': '[EX-2] Example', 'description': 'Body', 'status': 'in_progress', 'comments': ['test']},
            {'id': 2, 'title': '[EX-1] Earlier', 'description': '', 'status': 'done', 'comments': []}]})
        self.assertEqual(self.read('linear')['entities']['issues']['b'], self.issue)
        before = self.read('snapshot')
        (self.out / 'board.json').unlink()
        self.invoke(*args)
        self.assertEqual(before, self.read('snapshot'))
        for name, sha in before['sha256'].items():
            self.assertEqual(importer.digest((self.out / name).read_bytes()), sha)
        self.assertEqual(self.out.stat().st_mode & 0o077, 0)
        self.assertTrue(all(not p.stat().st_mode & 0o077 for p in self.out.iterdir()))

    def test_checksum_and_path_guards(self):
        with self.assertRaises(ValueError):
            importer.external(importer.REPO / 'private')
        self.invoke('--issues', self.source)
        page = self.out / (self.read('snapshot')['pages'][0] + '.json')
        page.write_text('{}')
        with self.assertRaises(SystemExit):
            self.invoke()

    def test_graphql_checkpoint(self):
        with patch.object(importer, 'graphql', side_effect=[
                {'teams': [], 'hasNextPage': True, 'nextCursor': 'more'}, OSError()]):
            with self.assertRaises(SystemExit):
                self.invoke('--graphql')
        calls = []

        def finish(kind, cursor):
            calls.append((kind, cursor))
            return {kind: [], 'hasNextPage': False}

        with patch.object(importer, 'graphql', side_effect=finish):
            self.invoke('--graphql')
            self.invoke('--graphql')
        self.assertEqual(calls, [('teams', 'more'), ('projects', None), ('issues', None), ('comments', None)])

    def test_malformed_page_does_not_poison_saved_snapshot(self):
        self.invoke('--issues', self.source)
        with self.assertRaises(SystemExit):
            self.invoke('--issues', self.fixture('broken', [{'id': 'EX-4'}]))
        self.assertEqual(self.invoke()['counts']['issues'], 1)


if __name__ == '__main__':
    unittest.main()
