#!/bin/bash
# Counts how much each way of copying reads from the card, and from the drives afterwards.
# The card and the drives are disk images, and macOS counts the bytes read from each.
# The counts don't depend on how busy the Mac is.
#
#   scripts/card-reads.sh [path to frameharbor] [numbers of drives, 1 2 3 if left out]
#
# Everything is mounted again before each pass, because a real card is too big to stay in
# memory between passes. Results are in card-reads.md.
set -euo pipefail

tool=${1:-frameharbor}
counts=("${@:2}")
if [ ${#counts[@]} = 0 ]; then counts=(1 2 3); fi
desk=$(mktemp -d)
export FRAMEHARBOR_HOME="$desk/home"
drives=(a b c)

unmount() {
  for name in card "${drives[@]}"; do
    if [ -d "$desk/$name" ]; then hdiutil detach -quiet -force "$desk/$name" 2>/dev/null || true; fi
  done
}
trap 'unmount; rm -rf "$desk"' EXIT

mount() {
  hdiutil attach -quiet -nobrowse -readonly -mountpoint "$desk/card" "$desk/card.dmg"
  for name in "${drives[@]}"; do
    hdiutil attach -quiet -nobrowse -mountpoint "$desk/$name" "$desk/$name.sparseimage"
  done
}

# Bytes read so far from the disk image that is mounted at a folder.
bytes_read() {
  local disk bytes try
  disk=$(diskutil info -plist "$1" | plutil -extract ParentWholeDisk raw -)
  # An APFS volume sits on a disk of its own, above the image.
  disk=$(diskutil info -plist "$disk" | plutil -extract APFSPhysicalStores.0.APFSPhysicalStore raw - 2>/dev/null || echo "$disk")
  # ioreg gives up when any disk on the Mac comes or goes while it reads, so try again.
  for try in 1 2 3 4 5 6 7 8 9 10; do
    if bytes=$(ioreg -a -r -l -c IOBlockStorageDriver 2>/dev/null | python3 -c '
import plistlib, sys
def names(node):
    yield node.get("BSD Name")
    for child in node.get("IORegistryEntryChildren", []): yield from names(child)
print(next(d["Statistics"]["Bytes (Read)"] for d in plistlib.loads(sys.stdin.buffer.read()) if sys.argv[1] in names(d)))' "$disk" 2>/dev/null); then
      echo "$bytes"
      return
    fi
    sleep 0.5
  done
  echo "could not count the reads of $disk" >&2
  return 1
}

# 120 photos of 1.25 MB and one video of 150 MB.
mkdir -p "$desk/files/DCIM/100CARDS"
for i in $(seq -w 1 120); do
  head -c 1250000 /dev/urandom >"$desk/files/DCIM/100CARDS/IMG_0$i.JPG"
done
head -c 150000000 /dev/urandom >"$desk/files/DCIM/100CARDS/MVI_0001.MP4"
size=300000000
hdiutil create -quiet -fs ExFAT -volname CARD -srcfolder "$desk/files" -format UDRO "$desk/card.dmg"
rm -rf "$desk/files"

card=0
back=0
# Runs one pass over the card, and adds what it read.
pass() {
  mount
  local before after now name
  before=$(bytes_read "$desk/card")
  local drive=0
  for name in "${drives[@]}"; do
    now=$(bytes_read "$desk/$name")
    drive=$((drive - now))
  done
  "$@" >/dev/null
  after=$(bytes_read "$desk/card")
  for name in "${drives[@]}"; do
    now=$(bytes_read "$desk/$name")
    drive=$((drive + now))
  done
  card=$((card + after - before))
  back=$((back + drive))
  unmount
}

ingest() {
  local to=() name
  for name in "$@"; do to+=(--to "$desk/$name/out"); done
  "$tool" ingest "$desk/card" "${to[@]}" --json
}

echo "| drives | tool | read from the card | read back from each drive |"
echo "| --- | --- | --- | --- |"
for count in "${counts[@]}"; do
  for way in frameharbor cp ditto rsync "cp, then diff" "rsync, then rsync -c"; do
    for name in "${drives[@]}"; do
      rm -f "$desk/$name.sparseimage"
      hdiutil create -quiet -size 1g -type SPARSE -fs APFS -volname "$name" "$desk/$name.sparseimage"
    done
    card=0
    back=0
    to=("${drives[@]:0:count}")
    if [ "$way" = frameharbor ]; then
      pass ingest "${to[@]}"
    else
      for name in "${to[@]}"; do
        out="$desk/$name"
        case $way in
          cp*) pass cp -R "$desk/card/DCIM" "$out/" ;;
          ditto) pass ditto "$desk/card/DCIM" "$out/DCIM" ;;
          rsync*) pass rsync -a "$desk/card/DCIM" "$out/" ;;
        esac
        case $way in
          *diff) pass diff -r "$desk/card/DCIM" "$out/DCIM" ;;
          *-c) pass rsync -acn "$desk/card/DCIM" "$out/" ;;
        esac
      done
    fi
    awk -v n="$count" -v way="$way" -v card="$card" -v back="$back" -v size="$size" \
      'BEGIN { printf "| %d | %s | %.2f times | %.2f times |\n", n, way, card / size, back / size / n }'
  done
done
