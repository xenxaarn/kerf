# Packaging

Build a host-specific binary archive from a clean committed tree:

```sh
python3 tools/package_development.py ../kerf-local.tar.gz
python3 tools/package_development.py ../kerf-x11.tar.gz --features xwayland
```

Feature choices are `default`, `native`, `xwayland`, and `combined`. The default
Cargo profile is `release`; `--profile dev` is available for tests. This is build
optimization, not release status. Existing output files/symlinks are never replaced.
The tool does not install files, register sessions or change user configuration.

Archives contain `bin/kerf`, an example configuration, documentation/license,
resolved dependency license metadata, `BUILD.json` and `SHA256SUMS` under
`kerf-development/`. After extracting a trusted archive into a new directory:

```sh
cd kerf-development
sha256sum -c SHA256SUMS
./bin/kerf --config share/kerf/example.toml --check-config
```

Hashes verify integrity, not authenticity. Archive headers are deterministic for
identical inputs; reproducible compilation across hosts is not established.
The binary links host libraries and is not portable across arbitrary systems.
Cross builds and custom environment Rust flags are not supported by this tool.

Kerf is MIT licensed; dependencies retain their own licenses. Resolved license
metadata is not a complete redistribution notice bundle. Production packaging
still needs target-system dependency/installation/upgrade/removal validation,
third-party license review and session integration after native acceptance.

Run `python3 tests/package_smoke.py` from a clean tree for collision, symlink,
checksum, same-build reproducibility and extracted-executable tests.
