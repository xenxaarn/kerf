#!/usr/bin/env python3
"""Check relative Markdown links in first-party documentation."""
from pathlib import Path
import re
import subprocess
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parent.parent
names = subprocess.check_output(
    ['git', 'ls-files', '--cached', '--others', '--exclude-standard'], cwd=ROOT, text=True
).splitlines()
errors = []
checked = 0
for name in sorted(set(names)):
    path = ROOT / name
    if path.suffix != '.md' or not path.is_file() or name.startswith('vendor/smithay/'):
        continue
    checked += 1
    for target in re.findall(r'\[[^\]]*\]\(([^\s)]+)\)', path.read_text()):
        parsed = urlsplit(target)
        if parsed.scheme or parsed.netloc or not parsed.path:
            continue
        destination = (path.parent / unquote(parsed.path)).resolve()
        if not destination.is_relative_to(ROOT) or not destination.exists():
            errors.append(f'{name}: unresolved local link {target}')
if errors:
    raise SystemExit('\n'.join(errors))
print(f'PASS relative links in {checked} documentation files (external URLs and anchors not checked)')
