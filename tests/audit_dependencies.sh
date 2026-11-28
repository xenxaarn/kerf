#!/usr/bin/env bash
# Separate network-dependent release gate: fail for vulnerabilities AND warnings.
set -euo pipefail
cd "$(dirname "$0")/.."
checker="${CARGO_AUDIT:-cargo-audit}"
if ! command -v "$checker" >/dev/null 2>&1; then
    echo 'Install cargo-audit first, or set CARGO_AUDIT to its executable path.' >&2
    exit 127
fi
"$checker" audit --deny warnings
