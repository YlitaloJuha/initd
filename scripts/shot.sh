#!/bin/zsh
# Launches this checkout's Debug build in the background on the fixture workspace, takes a picture of its
# windows, then quits it. Only ever touches the process it started: an installed copy keeps running.
#
#   scripts/shot.sh <output-prefix> <seconds-to-wait> [app arguments…]
#   -> <output-prefix>-1.png (largest window), <output-prefix>-2.png, …
#
# Useful app arguments (see applyLaunchOptions in Sources/App/MainWindowController.swift):
#   -repo demo  -sidebar files  -appearance light  -open file:README.md  -open diff:README.md
#   -open palette  -open prs  -open screen:home  -open settings  -open permission  -open steps
#   -initialPrompt "…"  (starts a real Claude turn: add  -model haiku -ownPermissionPrompts YES)
# Environment: INITD_WS=<folder> to use another workspace; KEEP=1 to leave the app running.
root="$(cd "$(dirname "$0")/.." && pwd)"
app="$root/build/Build/Products/Debug/initd.app"
[ -d "$app" ] || { echo "No Debug build yet: run scripts/build.sh"; exit 1; }
[ $# -ge 2 ] || { echo "usage: scripts/shot.sh <output-prefix> <seconds-to-wait> [app arguments…]"; exit 2; }
out=$1; wait=$2; shift 2

ws="${INITD_WS:-${TMPDIR:-/tmp}/initd-fixture-$(print -n "$root" | md5 | cut -c1-8)}"
[ -d "$ws/demo" ] || "$root/scripts/fixture.sh" "$ws" >/dev/null || exit 1

binary="$app/Contents/MacOS/initd"
pkill -f "$binary" 2>/dev/null && sleep 0.4
open -g -n "$app" --args -background YES -workspaceRoot "$ws" "$@"
sleep "$wait"
pid=$(pgrep -n -f "$binary")
[ -n "$pid" ] || { echo "The app is not running (crashed on launch?)"; exit 1; }

n=0
swift "$root/scripts/windows.swift" "$pid" | while read id width height; do
  n=$((n + 1))
  screencapture -x -o -l "$id" "$out-$n.png" && sips -Z 1600 "$out-$n.png" >/dev/null && echo "$out-$n.png ${width}x${height}"
done
[ -n "$KEEP" ] || kill "$pid" 2>/dev/null
