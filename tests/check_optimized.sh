#!/usr/bin/env bash
# Optimized host regressions, not a release or physical GPU acceptance.
set -euo pipefail
cd "$(dirname "$0")/.."
unset KERF_TEST_XWAYLAND KERF_TEST_OUTPUT
export KERF_TEST_BINARY="$PWD/target/release/kerf"
cargo test --release --locked
cargo build --release --locked
python3 tests/nested_smoke.py --binary "$KERF_TEST_BINARY" --output test-results/optimized-nested
for suite in desktop capture lock viewport; do
    KERF_TEST_OUTPUT="$PWD/test-results/optimized-$suite" python3 "tests/${suite}_smoke.py"
done
cargo test --release --locked --features xwayland
cargo build --release --locked --features xwayland
KERF_TEST_OUTPUT="$PWD/test-results/optimized-xwayland" python3 tests/xwayland_smoke.py
KERF_TEST_XWAYLAND=1 KERF_TEST_OUTPUT="$PWD/test-results/optimized-x11-lock" python3 tests/lock_smoke.py
KERF_TEST_OUTPUT="$PWD/test-results/optimized-x11-desktop" python3 tests/desktop_smoke.py
# Restore the default optimized binary after optional-feature validation.
cargo build --release --locked
