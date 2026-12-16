"""Integration checks: run python3 -B verification/differential/test_replay.py from root."""
import json
from pathlib import Path
import subprocess
import unittest

from run import compare, observe


def replay(*args):
    result = subprocess.run(['scripts/differential.sh', '--seed', '42', *args],
                            text=True, stdout=subprocess.PIPE, timeout=600)
    if result.returncode != 1:
        raise AssertionError(f'expected discrepancy, got {result.returncode}: {result.stdout}')
    return json.loads(Path(result.stdout.splitlines()[-1]).read_text())


class Replay(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.report = replay('--reverse')

    def test_unsupported_does_not_edit_or_decide(self):
        events = list(observe(self.report['candidate']))
        for event in events[2:]:
            self.assertEqual(event['status'], 'unsupported')
            self.assertIsNone(event['permitted'])
            self.assertEqual(event['effects'], {})
            self.assertEqual(event['state'], events[1]['state'])
            self.assertEqual(event['order'], events[1]['order'])
        unsupported = self.report['candidate'][2:]
        self.assertTrue(compare(self.report['operations'][2:], unsupported, unsupported, unsupported))

    def test_saved_replays(self):
        diffs = self.report['differences']
        self.assertIn({'step': 4, 'runner': 'model', 'fields': ['order']}, diffs)
        self.assertIn({'step': 1, 'runner': 'candidate', 'fields': ['effects', 'state']}, diffs)
        self.assertIn('reproducers', self.report)
        saved = self.report['reproducers']
        self.assertEqual([item['difference'] for item in saved], diffs)
        for item in saved:
            diff = item['difference']
            step = diff['step']
            args = ['--steps', str(step)] + (['--reverse'] if step == 4 else [])
            self.assertEqual(item['argv'], ['scripts/differential.sh', '--seed', '42', *args])
            self.assertEqual(item['operations'], self.report['operations'][:step])
            rerun = replay(*item['argv'][3:])
            self.assertEqual(rerun['operations'], item['operations'])
            self.assertIn(diff, rerun['differences'])


if __name__ == '__main__':
    unittest.main()
