#!/usr/bin/env bash
# Source-only checkpoint, NOT a release. Does not create tags, versions or remotes.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -n "$(git status --porcelain)" ]]; then
    echo 'Commit the development checkpoint first; the source tree must be clean.' >&2
    exit 1
fi
output="${1:-../kerf-development-checkpoint.zip}"
git archive --format=zip --prefix=kerf-development/ --output="$output" HEAD
printf 'Development source checkpoint %s saved to %s\n' "$(git rev-parse --short HEAD)" "$output"
