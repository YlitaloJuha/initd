#!/bin/sh
# Cargo succeeds even when some or all of its filters select nothing.
# Exact names plus a completed run of the same size require every requested test.
set -eu
profile=
if [ "${1:-}" = --release ]; then
    profile=--release
    shift
fi
[ "$#" -gt 0 ] || { echo 'Give at least one full test name.' >&2; exit 2; }

echo "Checking $*"
status=0
report="$(cargo test --locked --lib $profile -- --ignored --exact --test-threads=1 \
    --color never --format pretty --show-output "$@")" || status=$?
printf '%s\n' "$report"
[ "$status" -eq 0 ] || exit "$status"
if ! printf '%s\n' "$report" | grep -q "^test result: ok\\. $# passed; 0 failed;"; then
    echo "Expected $# ignored tests to pass. Check their names and platform conditions." >&2
    exit 1
fi
