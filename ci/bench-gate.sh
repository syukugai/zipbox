#!/usr/bin/env bash
# Fails when the 100k-entry benchmark regresses past the M5 limits.
#
#   bash ci/bench-gate.sh
#   LIMIT_MS=1500 LIMIT_MB=200 bash ci/bench-gate.sh
#
# The archive is generated once under target/bench, so later runs only
# measure.  The gate is meant for a quiet machine or a nightly job; the
# normal CI does not run it.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

LIMIT_MS="${LIMIT_MS:-2000}"
LIMIT_MB="${LIMIT_MB:-300}"
SIZE="${BENCH_SIZE:-100000}"

echo "==> measuring $SIZE entries (limits: ${LIMIT_MS} ms, ${LIMIT_MB} MB)"
output="$(BENCH_SIZES="$SIZE" bash ci/bench.sh)"
row="$(printf '%s\n' "$output" | grep -E "^\| *$SIZE *\|" | tail -1)"
if [ -z "$row" ]; then
    echo "bench-gate: no result row for $SIZE" >&2
    exit 2
fi

IFS='|' read -r -a fields <<< "$row"
list_ms="$(printf '%s' "${fields[3]}" | tr -d ' ')"
rss_mb="$(printf '%s' "${fields[5]}" | tr -d ' ')"

printf 'list: %s ms, peak RSS: %s MB\n' "$list_ms" "$rss_mb"

status=0
if [ -n "$list_ms" ] && [ "$list_ms" -gt "$LIMIT_MS" ]; then
    echo "bench-gate: list took ${list_ms} ms (> ${LIMIT_MS})" >&2
    status=1
fi
if [ -n "$rss_mb" ] && [ "$rss_mb" -gt "$LIMIT_MB" ]; then
    echo "bench-gate: peak RSS ${rss_mb} MB (> ${LIMIT_MB})" >&2
    status=1
fi

if [ "$status" -ne 0 ]; then
    exit "$status"
fi
echo "bench-gate: PASS"
