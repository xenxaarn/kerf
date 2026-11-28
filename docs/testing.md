# Testing

Run from the repository root. Graphical fixtures create private runtime directories
and Xvfb displays; they do not require a running desktop or alter a login session.

## Commands

```sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo fmt --check
tests/check_all.sh
tests/check_optimized.sh
tests/check_vendor.sh
```

`check_all.sh` checks/builds/tests default, `udev`, `xwayland` and combined
configurations, then runs Wayland/X11 integration and source-policy checks.
`check_optimized.sh` tests optimized default/Xwayland builds. `check_vendor.sh`
uses the vendored Smithay test lockfile. All scripts propagate failures.

## Graphical dependencies

Debian test packages: `xvfb foot xdotool python3-pil python3-xlib python3-gi
 gir1.2-gtk-3.0 gir1.2-gtklayershell-0.1 grim wayland-protocols libwayland-bin
 libwayland-dev xwayland xterm`, plus a C compiler. The selected Python interpreter
must import Pillow and python-xlib; GTK fixtures use `/usr/bin/python3`.

| Suite | Coverage |
|---|---|
| `nested_smoke.py` | Startup, rendering, input, move/close, disconnect and configuration |
| `desktop_smoke.py` | Layers, popups, selections/DnD, workspaces, resize and reload |
| `capture_smoke.py` | Capture pixels, SHM failures, IPC and revocation |
| `lock_smoke.py` | Lock rendering/input, owner validation, capture denial and locker death |
| `xwayland_smoke.py` | X11 windows, focus, geometry, workspaces and server failure |
| `viewport_smoke.py` | Crop/scale pixels, destruction and exact protocol errors |

Each runs with `python3 tests/<suite>`. Except for the basic nested suite, select
an alternate binary/output directory with `KERF_TEST_BINARY`/`KERF_TEST_OUTPUT`.
The nested suite accepts `--binary`/`--output`. Test artifacts live in ignored
`test-results/`; inspect process exit status, not just partial PASS lines.
The lock fixture is not an authenticating locker.

## Additional gates

```sh
# Requires cargo-audit; denies advisory warnings as well as vulnerabilities.
tests/audit_dependencies.sh
# Requires an optimized default binary.
python3 tests/stability_smoke.py --cycles 1000 --idle-seconds 30
# Requires a clean committed tree.
python3 tests/package_smoke.py
```

The [stability baseline](../performance/README.md) is host-specific. Neither the
source-policy check nor an advisory scan is a security certification. See
[native testing](native-testing.md) for hardware, VT and recovery acceptance.
