#!/usr/bin/env bash
# Builds synthetic archives and measures listing/extraction time and
# peak memory.  The archives are cached under target/bench, so a second
# run only measures.
#
#   bash ci/bench.sh              # 1k and 10k entries
#   bash ci/bench.sh --all        # 1k, 10k and 100k
#   BENCH_SIZES="5000" bash ci/bench.sh
#
# The numbers are not comparable across machines; record them together
# with the CPU/disk and the 7-Zip version (see docs/benchmarks.md).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

SIZES="${BENCH_SIZES:-1000 10000}"
if [ "${1:-}" = "--all" ]; then
    SIZES="1000 10000 100000"
fi

OUT="${BENCH_OUT:-$ROOT/target/bench}"
mkdir -p "$OUT"

PYTHON="${ZIPBOX_PYTHON:-/usr/bin/python3}"
if ! "$PYTHON" -c 'import zipfile' 2>/dev/null; then
    PYTHON=python3
fi

value() {
    # value "list_ms=12 entries=1000" list_ms
    printf '%s\n' "$1" | tr ' ' '\n' | sed -n "s/^$2=//p"
}

printf '| entries | archive KB | list ms | read | peak RSS MB | extract ms |\n'
printf '|---:|---:|---:|---:|---:|---:|\n'

for count in $SIZES; do
    archive="$OUT/bench-$count.zip"
    if [ ! -f "$archive" ]; then
        echo "==> generating $count entries" >&2
        "$PYTHON" - "$archive" "$count" <<'PY'
import sys
import zipfile

path, count = sys.argv[1], int(sys.argv[2])
with zipfile.ZipFile(path, "w", zipfile.ZIP_STORED) as archive:
    for index in range(count):
        archive.writestr(f"dir{index % 100:02}/file{index:06}.txt", b"x")
PY
    fi

    echo "==> measuring $count entries" >&2
    output="$(cargo run --release --quiet -p zs-engine --example bench -- "$archive" --extract)"
    list_line="$(printf '%s\n' "$output" | grep '^list_ms=')"
    extract_line="$(printf '%s\n' "$output" | grep '^extract_ms=')"

    list_ms="$(value "$list_line" list_ms)"
    read="$(value "$list_line" entries)"
    list_rss="$(value "$list_line" rss_kb)"
    extract_ms="$(value "$extract_line" extract_ms)"
    extract_rss="$(value "$extract_line" rss_kb)"
    peak_rss=$(( list_rss > extract_rss ? list_rss : extract_rss ))
    peak_mb=$(( peak_rss / 1024 ))
    size_kb=$(( $(stat -c %s "$archive") / 1024 ))

    printf '| %s | %s | %s | %s | %s | %s |\n' \
        "$count" "$size_kb" "$list_ms" "$read" "$peak_mb" "$extract_ms"
done
