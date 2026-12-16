from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from check_site import check


class Release(unittest.TestCase):
    def test_only_static_assets_under_the_project_path(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            assets = ['style-aa.css', 'irontomb-web-aa.js', 'irontomb-web-aa_bg.wasm']
            for name in [*assets, 'storage.js', 'sw.js']:
                (root / name).touch()
            html = root / 'index.html'
            html.write_text(' '.join('/irontomb/' + name for name in assets))
            check(root)
            private = root / 'board.json'
            private.touch()
            with self.assertRaises(ValueError):
                check(root)
            private.unlink()
            html.write_text(' '.join('/' + name for name in assets))
            with self.assertRaises(ValueError):
                check(root)
