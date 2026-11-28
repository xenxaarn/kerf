#!/usr/bin/env bash
# Pinned upstream unit tests, including local renderer-math regressions.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test --manifest-path vendor/smithay/Cargo.toml --locked \
    --no-default-features \
    --features backend_winit,renderer_gl,wayland_frontend,desktop --lib
