#!/bin/sh
# Local release bundles. Never touches the installed macOS app.
set -eu
cd "$(dirname "$0")/.."
dest="$PWD/build/rust"
mkdir -p "$dest"

case "${1:-mac}" in
  mac|mac-universal)
    export MACOSX_DEPLOYMENT_TARGET=12.0
    package=$(cargo pkgid --locked)
    version="${package##*#}"
    version="${version##*@}"
    printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || {
        echo "Expected a numeric major.minor.patch version, got $version" >&2
        exit 1
    }
    app="$dest/initd Rust.app"
    setup="$dest/initd Setup.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$dest/initd.iconset" \
        "$setup/Contents/MacOS" "$setup/Contents/Resources"
    app_bin="$app/Contents/MacOS/initd"
    setup_bin="$setup/Contents/MacOS/setup"
    target_dir="${CARGO_TARGET_DIR:-target}"
    if [ "${1:-mac}" = mac-universal ]; then
        arch=universal
        for cpu in aarch64 x86_64; do
            target="$cpu-apple-darwin"
            cargo build --locked --release --target "$target"
            INITD_VERSION="$version" rustc --edition 2024 -O -C strip=symbols --target "$target" \
                scripts/installer/macos.rs -o "$dest/setup-$cpu"
        done
        lipo -create "$target_dir/aarch64-apple-darwin/release/initd" \
            "$target_dir/x86_64-apple-darwin/release/initd" -output "$app_bin"
        lipo -create "$dest/setup-aarch64" "$dest/setup-x86_64" -output "$setup_bin"
        lipo "$app_bin" -verify_arch arm64 x86_64
        lipo "$setup_bin" -verify_arch arm64 x86_64
    else
        arch=$(uname -m)
        cargo build --locked --release
        cp "$target_dir/release/initd" "$app_bin"
        INITD_VERSION="$version" rustc --edition 2024 -O -C strip=symbols \
            scripts/installer/macos.rs -o "$setup_bin"
    fi
    icon="$app/Contents/Resources/initd.icns"
    for png in assets/initd.iconset/*.png; do
        if [ ! -s "$icon" ] || [ "$png" -nt "$icon" ]; then
            cp assets/initd.iconset/*.png "$dest/initd.iconset/"
            iconutil -c icns -o "$icon" "$dest/initd.iconset"
            break
        fi
    done
    sed "s/@VERSION@/$version/g" scripts/rust-Info.plist > "$app/Contents/Info.plist"
    codesign --force --sign - "$app"
    codesign --verify --strict "$app"
    archive="$dest/initd-macos-$arch.zip"
    ditto -c -k --keepParent "$app" "$archive"

    cp "$archive" "$setup/Contents/Resources/initd.zip"
    cp "$icon" "$setup/Contents/Resources/initd.icns"
    info="$setup/Contents/Info.plist"
    cp "$app/Contents/Info.plist" "$info"
    plutil -replace CFBundleName -string 'initd Setup' "$info"
    plutil -replace CFBundleDisplayName -string 'initd Setup' "$info"
    plutil -replace CFBundleIdentifier -string dev.initd.rust.setup "$info"
    plutil -replace CFBundleExecutable -string setup "$info"
    plutil -insert LSUIElement -bool YES "$info"
    codesign --force --sign - "$setup"
    codesign --verify --strict "$setup"
    ditto -c -k --keepParent "$setup" "$dest/initd-$version-macos-$arch-setup.zip"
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
    # The GNU target links the DLL import library. MSVC embeds the loader.
    # Resolve the locked crate rather than copying a stale build output.
    loader=$(cargo metadata --locked --format-version 1 --filter-platform aarch64-pc-windows-gnullvm |
        python3 -c 'import json, pathlib, sys
pkg, = (p for p in json.load(sys.stdin)["packages"] if p["name"] == "webview2-com-sys")
print(pathlib.Path(pkg["manifest_path"]).parent / "arm64" / "WebView2Loader.dll")')
    cp "$loader" "$dest/WebView2Loader.dll"
    (cd "$dest" && zip -q initd-windows-arm64.zip initd.exe WebView2Loader.dll)
    ;;
  *) echo "usage: sh scripts/package-rust.sh [mac|mac-universal|windows-arm64]" >&2; exit 2 ;;
esac
