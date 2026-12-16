#!/bin/sh
# Local release bundles. Never touches the installed macOS app.
set -eu
cd "$(dirname "$0")/.."
dest="$PWD/build/rust"
mkdir -p "$dest"

case "${1:-mac}" in
  mac)
    cargo build --locked --release
    app="$dest/initd Rust.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$dest/initd.iconset"
    cp target/release/initd "$app/Contents/MacOS/initd"
    icon="$app/Contents/Resources/initd.icns"
    for png in Sources/Assets.xcassets/AppIcon.appiconset/*.png; do
        if [ ! -s "$icon" ] || [ "$png" -nt "$icon" ]; then
            cp Sources/Assets.xcassets/AppIcon.appiconset/*.png "$dest/initd.iconset/"
            iconutil -c icns -o "$icon" "$dest/initd.iconset"
            break
        fi
    done
    cp scripts/rust-Info.plist "$app/Contents/Info.plist"
    codesign --force --sign - "$app"
    codesign --verify --strict "$app"
    ditto -c -k --keepParent "$app" "$dest/initd-macos-$(uname -m).zip"
    ;;
  windows-arm64)
    command -v aarch64-w64-mingw32-clang >/dev/null || {
        echo "Put the LLVM-MinGW bin directory in PATH first." >&2
        exit 1
    }
    export CARGO_TARGET_AARCH64_PC_WINDOWS_GNULLVM_LINKER=aarch64-w64-mingw32-clang
    cargo build --locked --release --target aarch64-pc-windows-gnullvm
    cp target/aarch64-pc-windows-gnullvm/release/initd.exe "$dest/initd.exe"
    file "$dest/initd.exe" | grep -i aarch64
    (cd "$dest" && zip -q initd-windows-arm64.zip initd.exe)
    ;;
  *) echo "usage: sh scripts/package-rust.sh [mac|windows-arm64]" >&2; exit 2 ;;
esac
