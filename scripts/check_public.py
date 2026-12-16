"""Reject known private export and database formats before public handoff."""
import json
from pathlib import Path
import subprocess


def check(path, data):
    if path.name in {'linear.json', 'snapshot.json', 'board.json'} or path.suffix in {'.db', '.sqlite', '.sqlite3'}:
        raise ValueError('private filename')
    if data.startswith(b'SQLite format 3\0'):
        raise ValueError('database')
    if data.lstrip().startswith((b'{', b'[')):
        try:
            content = json.loads(data)
        except (ValueError, UnicodeError):
            return
        for record in content if isinstance(content, list) else [content]:
            if not isinstance(record, dict):
                continue
            if {'entities', 'ids'} <= record.keys() or {'pages', 'sha256'} <= record.keys() or {'kind', 'page', 'owner'} <= record.keys():
                raise ValueError('snapshot metadata')
            if 'hasNextPage' in record and any(k in record for k in ('issues', 'teams', 'projects', 'comments')):
                raise ValueError('connector page')
            if 'issues' in record and 'version' in record and path != Path('fuzz/seeds/backup.json'):
                raise ValueError('board backup')


def main():
    names = subprocess.check_output(['git', 'ls-files', '--cached', '-z']).split(b'\0')
    for name in filter(None, names):
        path = Path(name.decode())
        try:
            check(path, subprocess.check_output(['git', 'show', ':' + str(path)]))
        except ValueError as error:
            raise SystemExit(f'Refusing tracked {error}: {path}') from None


if __name__ == '__main__':
    main()
