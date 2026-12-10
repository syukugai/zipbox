#!/usr/bin/env bash
# M2 spike: the cost of materializing one small inner archive out of a
# very large outer one, and what a cancelled run leaves behind.
#
#   bash ci/spike-nested.sh            # 10 GiB outer, cleaned up after
#   GIB=4 bash ci/spike-nested.sh      # smaller run
#   KEEP=1 bash ci/spike-nested.sh     # keep the fixtures
#
# Needs ~2x GIB of free disk while it runs and GNU time.
set -euo pipefail

GIB="${GIB:-10}"
SEVEN="${SEVEN:-$(command -v 7zz || command -v 7z)}"
BASE="${SPIKE_DIR:-/tmp/opencode/spike-nested}"
GNU_TIME="$(command -v /usr/bin/time || true)"

if [ -z "$SEVEN" ]; then
    echo "spike-nested: 7zz or 7z is required" >&2
    exit 2
fi
if [ -z "$GNU_TIME" ]; then
    echo "spike-nested: /usr/bin/time (GNU time) is required" >&2
    exit 2
fi

rm -rf "$BASE"
mkdir -p "$BASE/src/data" "$BASE/inner-src"

# The inner archive is the one the user opens: 1 MiB of random bytes.
head -c 1048576 /dev/urandom > "$BASE/inner-src/blob.bin"
(cd "$BASE/inner-src" && "$SEVEN" a -bso0 -bsp0 -mx=9 inner.7z blob.bin >/dev/null)
cp "$BASE/inner-src/inner.7z" "$BASE/src/inner.7z"

# The outer payload.  Sparse files read as zeros, so 7-Zip sees a real
# stream without the source costing the disk.
for i in $(seq -w 1 "$GIB"); do
    truncate -s 1G "$BASE/src/data/part$i.bin"
done

echo "== fixtures =="
echo "inner.7z: $(stat -c %s "$BASE/src/inner.7z") bytes"

# Non-solid: the inner archive sits at a known offset, so 7-Zip seeks to
# it.  This is the best case.
(cd "$BASE/src" && "$SEVEN" a -bso0 -bsp0 -t7z -mx=0 -ms=off "$BASE/outer-flat.7z" data inner.7z >/dev/null)
echo "outer-flat.7z: $(stat -c %s "$BASE/outer-flat.7z") bytes, $("$SEVEN" l -slt "$BASE/outer-flat.7z" | grep -c '^Block = ' ) block lines"

# Solid: one block covering the whole payload, the inner archive last.
# A plain `-ms=on` is not enough: 7-Zip splits solid blocks at about
# 1 GiB, so the inner archive would get a block of its own.  The limit
# has to be larger than the payload, or a payload of exactly the limit
# spills over into a second block.
(cd "$BASE/src" && "$SEVEN" a -bso0 -bsp0 -t7z -m0=lzma2 -mx=1 -ms="$((GIB + 1))g" "$BASE/outer-solid.7z" data inner.7z >/dev/null)
echo "outer-solid.7z: $(stat -c %s "$BASE/outer-solid.7z") bytes, $("$SEVEN" l -slt "$BASE/outer-solid.7z" | grep -E '^Solid =|^Blocks =' | tr '\n' ' ')"

measure() {
    local label="$1" archive="$2" out="$BASE/out-$1"
    rm -rf "$out"
    echo "== $label =="
    "$GNU_TIME" -v "$SEVEN" x -bso0 -bsp0 "-o$out" "$archive" inner.7z 2>&1 |
        grep -E "Elapsed|User time|Maximum resident|File system outputs"
    echo "output: $(du -sh "$out" | cut -f1), $(find "$out" -type f | wc -l) file(s)"
}

measure flat "$BASE/outer-flat.7z"
measure solid "$BASE/outer-solid.7z"

if [ "${KEEP:-0}" = "1" ]; then
    echo "fixtures kept in $BASE"
else
    rm -rf "$BASE"
fi
