from pathlib import Path
import unittest

from check_public import check


class PublicInputs(unittest.TestCase):
    def test_renamed_private_data(self):
        for blob in (b'SQLite format 3\0', b'{"issues":[],"version":1}',
                     b'{"teams":[],"hasNextPage":false}', b'{"entities":{},"ids":{}}',
                     b'{"owner":null,"kind":"issues","page":{}}'):
            with self.subTest(blob=blob), self.assertRaises(ValueError):
                check(Path('renamed.txt'), blob)

    def test_application_configuration(self):
        check(Path('apps/desktop/tauri.conf.json'), b'{"productName":"Irontomb"}')
