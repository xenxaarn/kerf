#!/usr/bin/env python3
"""Local package safety and extracted-artifact checks; run from a clean commit."""
import hashlib
import io
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parent.parent
TOOL = ROOT / "tools/package_development.py"


def run(output, success=True):
    result = subprocess.run([sys.executable, str(TOOL), str(output), "--profile", "dev"],
                            cwd=ROOT, capture_output=True, text=True)
    assert (result.returncode == 0) == success, result.stdout + result.stderr
    return result


def main():
    with tempfile.TemporaryDirectory(prefix="kerf-package-test-") as directory:
        root = Path(directory)
        first, second = root / "first.tar.gz", root / "second.tar.gz"
        run(first)
        original = first.read_bytes()
        run(first, False)
        assert first.read_bytes() == original
        dangling = root / "dangling.tar.gz"
        dangling.symlink_to(root / "missing")
        run(dangling, False)
        assert dangling.is_symlink() and not (root / "missing").exists()
        print("PASS existing outputs and dangling symlinks preserved")
        run(second)
        assert original == second.read_bytes(), "same-build archive headers/content changed"
        print("PASS repeated same-build archives are byte-identical")
        with tarfile.open(fileobj=io.BytesIO(original), mode="r:gz") as archive:
            entries = {}
            for member in archive:
                name = Path(member.name)
                assert not name.is_absolute() and ".." not in name.parts
                assert member.isfile() and name.parts[0] == "kerf-development"
                assert member.uid == member.gid == 0
                assert member.mode == (0o755 if name.name == "kerf" and name.parent.name == "bin" else 0o644)
                stream = archive.extractfile(member)
                assert stream is not None
                entries["/".join(name.parts[1:])] = stream.read()
            # Manual extraction avoids accepting symlinks or special files even on older Python.
            for name, content in entries.items():
                path = root / "extracted" / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(content)
        listed = set()
        for line in entries["SHA256SUMS"].decode().splitlines():
            digest, name = line.split("  ", 1)
            assert name not in listed
            listed.add(name)
            assert hashlib.sha256(entries[name]).hexdigest() == digest
        assert listed == set(entries) - {"SHA256SUMS"}
        assert entries["share/licenses/kerf/LICENSE"] == (ROOT / "LICENSE").read_bytes()
        assert "share/doc/kerf/docs/packaging.md" in entries
        manifest = json.loads(entries["BUILD.json"])
        assert manifest["features"] == "default" and manifest["profile"] == "dev"
        assert len(manifest["commit"]) == 40
        assert not any("wayland-sessions" in name or name.startswith("etc/") for name in entries)
        for name, content in entries.items():
            if name.startswith("share/doc/kerf/") and name.endswith(".md"):
                for target in re.findall(r'\[[^\]]*\]\(([^\s)]+)\)', content.decode()):
                    parsed = urlsplit(target)
                    if parsed.scheme or parsed.netloc or not parsed.path:
                        continue
                    linked = (root / "extracted" / Path(name).parent / unquote(parsed.path)).resolve()
                    assert linked.is_relative_to(root / "extracted") and linked.exists(), (name, target)
        binary = root / "extracted/bin/kerf"
        binary.chmod(0o755)
        environment = dict(os.environ)
        for name in ("DISPLAY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR"):
            environment.pop(name, None)
        subprocess.run([str(binary), "--config", str(root / "extracted/share/kerf/example.toml"),
                        "--check-config"], check=True, env=environment)
        print("PASS extracted host executable, example config, checksums and package manifest")
        print("PASS package registers no native session and overwrites no user configuration")


if __name__ == "__main__":
    main()
