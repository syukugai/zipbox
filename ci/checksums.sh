#!/usr/bin/env bash
# Writes dist/SHA256SUMS for the release assets.
#
#   bash ci/checksums.sh            # dist/
#   bash ci/checksums.sh /path/dir
#
# Upload SHA256SUMS together with the packages: the updater downloads
# it from the release and refuses a package whose hash does not match.
set -euo pipefail

DIR="${1:-dist}"
cd "$DIR"

files=()
while IFS= read -r -d '' file; do
    files+=("$file")
done < <(find . -maxdepth 1 -type f \
    \( -name 'zipbox_*.deb' -o -name 'zipbox_*.snap' -o -name 'zipbox-*.AppImage' -o -name 'zipbox-*.flatpak' \) \
    -printf '%P\0' | sort -z)

if [ "${#files[@]}" -eq 0 ]; then
    echo "checksums: no zipbox packages in $DIR" >&2
    exit 1
fi

sha256sum "${files[@]}" > SHA256SUMS
printf 'Wrote %s\n' "$(pwd)/SHA256SUMS"
cat SHA256SUMS
