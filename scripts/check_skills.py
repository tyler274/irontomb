"""Validate local skill discovery. This does not assess instruction safety."""
from pathlib import Path
import re

root = Path(__file__).resolve().parents[1]
index = (root / 'AGENTS.md').read_text()
paths = sorted(root.glob('.agents/skills/*/SKILL.md'))
if not paths:
    raise SystemExit('No skills found')
for path in paths:
    name = path.parent.name
    if path.is_symlink() or not path.resolve().is_relative_to(root):
        raise SystemExit(f'External skill: {name}')
    if f'({path.relative_to(root)})' not in index:
        raise SystemExit(f'Unindexed skill: {name}')
    if not re.match(rf'^---\nname: {re.escape(name)}\ndescription: [^\n]+\n---\n', path.read_text()):
        raise SystemExit(f'Invalid metadata: {name}')
print(f'Indexed skills: {len(paths)}')
