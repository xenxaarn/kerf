#!/usr/bin/env python3
"""Narrow source-policy guard, not a security audit or proof of memory safety."""
import re
from pathlib import Path
root=Path(__file__).resolve().parent.parent
allowed={'src/backend/udev/graphics.rs','src/protocols/screencopy/shm.rs'}
errors=[]
for path in (root/'src').rglob('*.rs'):
    text=path.read_text();name=path.relative_to(root).as_posix()
    for pattern in [r'\b(?:todo|unimplemented)!\s*\(',r'\.(?:unwrap|expect)\s*\(']:
        if re.search(pattern,text):errors.append(f'{name}: prohibited placeholder or unchecked unwrap')
    if re.search(r'\bunsafe\s*\{',text):
        if name not in allowed:errors.append(f'{name}: unsafe outside audited boundary')
        if 'SAFETY:' not in text:errors.append(f'{name}: missing safety justification')
assert not errors,'\n'.join(errors)
print('PASS source-policy audit (not security certification)')
