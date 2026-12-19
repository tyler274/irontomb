import json
from pathlib import Path
import unittest

from keys import JOBS, REQUIRED, key, restore_keys
from measure import summarize
from policy import decide

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = Path(__file__).resolve().parent / 'fixtures'


def fixture(name):
    data = json.loads((FIXTURES / name).read_text())
    ref = data.pop('ref')
    repository = data.pop('repository')
    data.pop('name', None)
    data.pop('paths', None)
    return data, ref, repository


class CachePolicy(unittest.TestCase):
    def test_keys_partition_required_fields(self):
        seen = set()
        for job in JOBS:
            value = key(job)
            for field in REQUIRED:
                self.assertIn(f'{field}=', value)
            self.assertNotIn(value, seen)
            seen.add(value)
            fallback = restore_keys(job)
            self.assertEqual(fallback[0], value)
            self.assertTrue(fallback[1].startswith('irontomb-v1-'))
            self.assertNotIn('lock=', fallback[1])
            self.assertIn(f'job={job}', fallback[1])
            self.assertEqual(len(fallback), 2)

    def test_jobs_do_not_share_primary_keys(self):
        self.assertNotEqual(key('host'), key('wasm'))
        self.assertNotEqual(key('host'), key('bench-docs'))

    def test_only_trusted_main_publishes(self):
        event, ref, repo = fixture('main-push.json')
        self.assertEqual(decide(event, ref, repo), {'restore': True, 'publish': True, 'fork': False})
        for name in ('empty-cache.json', 'docs-pr.json'):
            event, ref, repo = fixture(name)
            result = decide(event, ref, repo)
            self.assertTrue(result['restore'])
            self.assertFalse(result['publish'])
            self.assertFalse(result['fork'])

    def test_untrusted_fork_cannot_publish(self):
        event, ref, repo = fixture('fork-pr.json')
        result = decide(event, ref, repo)
        self.assertTrue(result['restore'])
        self.assertFalse(result['publish'])
        self.assertTrue(result['fork'])

    def test_vendor_matches_lock(self):
        import hashlib
        lock = hashlib.sha256((ROOT / 'Cargo.lock').read_bytes()).hexdigest()
        recorded = (ROOT / 'nix/cache/Cargo.lock.sha256').read_text().split()[0]
        self.assertEqual(lock, recorded)
        crates = [path for path in (ROOT / 'nix/cache/vendor').iterdir() if path.is_dir()]
        self.assertGreater(len(crates), 0)
        self.assertTrue((ROOT / 'nix/cache/vendor/serde-1.0.230/.cargo-checksum.json').is_file())

    def test_missing_samples_skips_and_timeouts_are_gaps(self):
        empty = summarize([], 0, 0, None, 30)
        self.assertEqual(empty['samples'], 0)
        self.assertEqual(empty['median_vs_target'], 'gap')
        self.assertEqual(empty['first_failure'], 'empty suite')
        short = summarize([1.2, 1.3], 1, 0, None, 30)
        self.assertEqual(short['median_vs_target'], 'gap')
        self.assertEqual(short['first_failure'], 'missing samples')
        skipped = summarize([1.2, 1.3, 1.4], 1, 0, 'skip', 30)
        self.assertEqual(skipped['median_vs_target'], 'gap')
        self.assertEqual(skipped['first_failure'], 'skip')
        timed = summarize([1.2, 1.3, 1.4], 0, 1, 'timeout', 30)
        self.assertEqual(timed['median_vs_target'], 'gap')
        self.assertEqual(timed['first_failure'], 'timeout')
        self.assertEqual(timed['samples'], 3)

    def test_images_are_digest_pinned(self):
        pins = json.loads((ROOT / 'ci/images/pins.json').read_text())
        docker = (ROOT / 'ci/images/Dockerfile').read_text()
        for name, pin in pins.items():
            self.assertTrue(pin['digest'].startswith('sha256:'))
            self.assertIn('@sha256:', pin['image'])
            self.assertNotIn(':latest', pin['image'])
        self.assertIn(pins['rust']['image'], docker)
        self.assertRegex(docker, r'(?m)^FROM \S+@sha256:[0-9a-f]{64}$')
        self.assertNotRegex(docker, r'(?m)^FROM [^@\n]+:[^@\n]+$')


if __name__ == '__main__':
    unittest.main()
