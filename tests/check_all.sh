#!/usr/bin/env bash
# Reproducible development gate. This cannot certify physical hardware or security.
set -euo pipefail
cd "$(dirname "$0")/.."
unset KERF_TEST_BINARY KERF_TEST_OUTPUT KERF_TEST_XWAYLAND
cargo fmt --check
for features in default native xwayland combined; do
    args=()
    case "$features" in
        native) args=(--features udev) ;;
        xwayland) args=(--features xwayland) ;;
        combined) args=(--all-features) ;;
    esac
    cargo check --locked --all-targets "${args[@]}"
    cargo test --locked "${args[@]}"
    cargo clippy --locked --all-targets "${args[@]}" -- -D warnings
    cargo build --locked "${args[@]}"
done
# Exercise the optional X11 runtime and shared Wayland desktop policy together.
cargo build --locked --features xwayland
python3 tests/xwayland_smoke.py
KERF_TEST_XWAYLAND=1 python3 tests/lock_smoke.py
python3 tests/desktop_smoke.py
# Feature builds share target/debug/kerf: explicitly restore the default binary.
cargo build --locked
python3 tests/nested_smoke.py
python3 tests/desktop_smoke.py
python3 tests/capture_smoke.py
python3 tests/viewport_smoke.py
python3 tests/lock_smoke.py
python3 tests/audit_source.py
python3 tests/check_docs.py
git diff --check
