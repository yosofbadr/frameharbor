#!/bin/bash
# Checks our ASC MHL histories with the reference tool of the ASC.
#
#   scripts/check-mhl.sh [path to frameharbor]
#
# Needs uv (https://docs.astral.sh/uv), which downloads the tool on first use.
# Works in a temporary folder and leaves nothing behind but uv's cache.
set -euo pipefail

binary=${1:-target/debug/frameharbor}
binary=$(cd "$(dirname "$binary")" && pwd)/$(basename "$binary")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
export FRAMEHARBOR_HOME=$work/home

ingest() { "$binary" ingest card --to "$@" >/dev/null; }
ascmhl() { uvx --quiet --from ascmhl==1.2 ascmhl "$@"; }

# The release tool cannot verify without adding to the history. The debug tool can.
verify() { uvx --quiet --from ascmhl==1.2 ascmhl-debug verify "$1"; }

accepted() {
    ascmhl diff "$1"
    verify "$1"
    echo "ok: $2"
}

add_photo() { head -c 100000 /dev/urandom >"card/DCIM/100CANON/$1"; }

mkdir -p card/DCIM/100CANON card/PRIVATE
for number in 1 2 3; do add_photo "IMG_000$number.JPG"; done
echo clip >"card/PRIVATE/R&D <é>.XML"
touch card/PRIVATE/EMPTY.TXT

for layout in mirror '{date}' '{name}/{date}'; do
    drive="ours $layout"
    drive=${drive//\//-}
    ingest "$drive" --layout "$layout"
    add_photo "SECOND-${layout//[^a-z]/}.JPG"
    ingest "$drive" --layout "$layout"
    ingest "$drive" --layout "$layout" --rehash-existing
    history=$(dirname "$(find "$drive" -type d -name ascmhl)")
    accepted "$history" "three ingests with the layout $layout"
done

# The reference tool adds to our history, and we add to that.
ascmhl create -h xxh64 "$history" >/dev/null
add_photo THIRD.JPG
ingest "$drive" --layout '{name}/{date}'
accepted "$history" "taking turns in a history that we started"

# A history the reference tool started in a format we do not write by ourselves.
mkdir theirs
cp -Rp card theirs/card
ascmhl create -h md5 theirs/card >/dev/null
add_photo FOURTH.JPG
ingest theirs --layout mirror --rehash-existing
manifests=(theirs/card/ascmhl/*.mhl)
[ "${#manifests[@]}" = 2 ] || { echo "FAILED: a second history was started" >&2; exit 1; }
accepted theirs/card "adding to a history in MD5"

# The checks above only mean something if damage is noticed.
photo=$(find "$history" -name IMG_0001.JPG)
printf 'damaged' | dd of="$photo" conv=notrunc status=none
if verify "$history" >/dev/null 2>&1; then
    echo "FAILED: the reference tool did not notice a damaged photo" >&2
    exit 1
fi
echo "ok: a damaged photo is noticed"
