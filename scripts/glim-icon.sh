#!/bin/zsh
# Renders Glim from the drawings in Sources/Core/GlimArt.swift.
#   scripts/glim-icon.sh                      the app icon PNGs into Sources/Assets.xcassets/AppIcon.appiconset
#   scripts/glim-icon.sh legibility <file>    every state at 16 pt (1x, 2x; dark, light, template), plus a 6x copy
# The app draws Glim itself at run time (Sources/App/Glim.swift); only the app icon is committed as PNGs,
# because macOS reads it from the bundle. Run this again after changing a drawing.
root="$(cd "$(dirname "$0")/.." && pwd)"
bin="${TMPDIR:-/tmp}/initd-glim-$$"
swiftc -O -o "$bin" "$root/scripts/glim/main.swift" "$root/Sources/Core/GlimArt.swift" "$root/Sources/Core/GlimActions.swift" "$root/Sources/Core/Swatch.swift" || exit 1
trap 'rm -f "$bin"' EXIT
case "${1:-icons}" in
  icons)      "$bin" icons "$root/Sources/Assets.xcassets/AppIcon.appiconset" ;;
  legibility) "$bin" legibility "${2:?usage: scripts/glim-icon.sh legibility <file.png>}" ;;
  *) echo "usage: scripts/glim-icon.sh [icons | legibility <file.png>]"; exit 2 ;;
esac
