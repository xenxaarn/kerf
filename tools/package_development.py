#!/usr/bin/env python3
"""Build a local binary checkpoint; never install, tag, or publish it."""
import argparse
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parent.parent
FEATURES = {"default": [], "native": ["--features", "udev"],
            "xwayland": ["--features", "xwayland"], "combined": ["--all-features"]}


def capture(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def package(output, features, profile):
    # A package must describe committed source, not silently include local edits.
    if capture("git", "status", "--porcelain"):
        raise ValueError("commit the development checkpoint first; tree must be clean")
    if os.path.lexists(output):
        raise ValueError("output already exists; refusing to overwrite")
    if not output.parent.is_dir():
        raise ValueError("output parent must already exist")
    if os.environ.get("CARGO_BUILD_TARGET") or os.environ.get("RUSTFLAGS") or os.environ.get("CARGO_ENCODED_RUSTFLAGS"):
        raise ValueError("custom build targets/flags are not supported by this host package tool")
    commit = capture("git", "rev-parse", "HEAD")
    epoch = int(capture("git", "show", "-s", "--format=%ct", "HEAD"))
    command = ["cargo", "build", "--locked", "--bin", "kerf",
               "--profile", profile, "--message-format=json", *FEATURES[features]]
    result = subprocess.run(command, cwd=ROOT, text=True, stdout=subprocess.PIPE, check=True)
    artifacts = [json.loads(line) for line in result.stdout.splitlines() if line.startswith("{")]
    binaries = [Path(a["executable"]) for a in artifacts
                if a.get("reason") == "compiler-artifact" and a.get("executable")
                and a.get("target", {}).get("name") == "kerf"]
    if len(binaries) != 1:
        raise ValueError("expected exactly one Kerf executable from Cargo")
    binary = binaries[0]
    # Validate host executability and shipped configuration without opening a seat/display.
    subprocess.run([str(binary), "--help"], check=True, stdout=subprocess.DEVNULL)
    subprocess.run([str(binary), "--config", str(ROOT / "config/example.toml"),
                    "--check-config"], check=True, stdout=subprocess.DEVNULL)
    files = {"bin/kerf": binary.read_bytes()}
    documents = ["README.md", "ROADMAP.md", "SECURITY.md", "CONTRIBUTING.md", "LICENSE",
                 "vendor/README.md", "security/REVIEW-2026-11-28.md",
                 "performance/README.md", "performance/baseline-2026-11-28.json",
                 "config/example.toml"]
    documents.extend(path.relative_to(ROOT).as_posix() for path in sorted((ROOT / "docs").glob("*.md")))
    for name in documents:
        files[f"share/doc/kerf/{name}"] = (ROOT / name).read_bytes()
    files["share/licenses/kerf/LICENSE"] = (ROOT / "LICENSE").read_bytes()
    files["share/licenses/smithay/LICENSE.txt"] = (ROOT / "vendor/smithay/LICENSE.txt").read_bytes()
    files["share/kerf/example.toml"] = (ROOT / "config/example.toml").read_bytes()
    metadata = json.loads(capture("cargo", "metadata", "--locked", "--format-version", "1", *FEATURES[features]))
    packages = [{key: p.get(key) for key in ("name", "version", "license", "source")}
                for p in metadata["packages"]]
    files["share/doc/kerf/dependencies.json"] = (json.dumps(packages, indent=2, sort_keys=True) + "\n").encode()
    manifest = {"kind": "unreleased development checkpoint", "commit": commit,
                "features": features, "profile": profile,
                "compiler": capture("rustc", "-vV"),
                "cargo_lock_sha256": hashlib.sha256((ROOT / "Cargo.lock").read_bytes()).hexdigest(),
                "limitations": "Host-specific dynamic binary; not a distribution package or security certification."}
    files["BUILD.json"] = (json.dumps(manifest, indent=2, sort_keys=True) + "\n").encode()
    files["SHA256SUMS"] = "".join(f"{hashlib.sha256(data).hexdigest()}  {name}\n"
                                  for name, data in sorted(files.items())).encode()
    # Stable archive headers, no absolute host paths, no user config, no session registration.
    # Link publication is atomic and refuses existing files, including dangling symlinks.
    with tempfile.NamedTemporaryFile(dir=output.parent, prefix=".kerf-package-") as tmp:
        with gzip.GzipFile(fileobj=tmp, mode="wb", filename="", mtime=epoch) as compressed:
            with tarfile.open(fileobj=compressed, mode="w", format=tarfile.PAX_FORMAT) as archive:
                for name, data in sorted(files.items()):
                    info = tarfile.TarInfo("kerf-development/" + name)
                    info.size = len(data)
                    info.mtime = epoch
                    info.mode = 0o755 if name == "bin/kerf" else 0o644
                    archive.addfile(info, io.BytesIO(data))
        tmp.flush()
        os.fsync(tmp.fileno())
        if capture("git", "status", "--porcelain") or capture("git", "rev-parse", "HEAD") != commit:
            raise ValueError("source changed during packaging; refusing publication")
        os.link(tmp.name, output)
    print(f"Development binary checkpoint {commit[:7]}: {output}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new .tar.gz file; never overwritten")
    parser.add_argument("--features", choices=FEATURES, default="default")
    parser.add_argument("--profile", choices=("dev", "release"), default="release")
    args = parser.parse_args()
    try:
        package(args.output.absolute(), args.features, args.profile)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Package failed: {error}\n")


if __name__ == "__main__":
    main()
