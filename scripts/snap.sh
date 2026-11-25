#!/bin/zsh
# Takes a picture of every window and panel of a running app, without bringing it forward.
#   scripts/snap.sh <pid> <output-prefix>     -> <output-prefix>-1.png (largest), <output-prefix>-2.png, …
# Use it after scripts/press.swift on an app started with  KEEP=1 scripts/shot.sh …
root="$(cd "$(dirname "$0")/.." && pwd)"
[ $# -eq 2 ] || { echo "usage: scripts/snap.sh <pid> <output-prefix>"; exit 2; }
pid=$1; out=$2; n=0
swift "$root/scripts/windows.swift" "$pid" | while read id width height; do
  n=$((n + 1))
  screencapture -x -o -l "$id" "$out-$n.png" && sips -Z 1600 "$out-$n.png" >/dev/null && echo "$out-$n.png ${width}x${height}"
done
