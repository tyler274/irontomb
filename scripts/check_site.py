"""Check the static release file allowlist and project-relative URLs."""
import re
import sys
from pathlib import Path


def check(root):
    files = list(root.iterdir())
    if any(p.is_symlink() or not p.is_file() for p in files):
        raise ValueError('Unexpected symlink or directory')
    names = {p.name for p in files}
    required = {'index.html', 'storage.js', 'sw.js'}
    html = (root / 'index.html').read_text()
    for pattern in (r'irontomb-web-[a-f0-9]+_bg\.wasm', r'irontomb-web-[a-f0-9]+\.js', r'style-[a-f0-9]+\.css'):
        matches = [name for name in names if re.fullmatch(pattern, name)]
        if len(matches) != 1 or f'/irontomb/{matches[0]}' not in html:
            raise ValueError('Missing fingerprinted Pages asset or wrong site prefix')
        required.update(matches)
    if names != required:
        raise ValueError('Unexpected or missing deployment files')


if __name__ == '__main__':
    check(Path(sys.argv[1]))
