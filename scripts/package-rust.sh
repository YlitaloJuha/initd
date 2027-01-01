#!/bin/sh
# Local release bundles. Never touches the installed macOS app.
set -eu
cd "$(dirname "$0")/.."
dest="$PWD/build/rust"
mkdir -p "$dest"

if ! shasum -a 256 -c licenses/release.sha256 >/dev/null; then
    echo "Refresh and review installer notices with python3 scripts/release-notices.py" >&2
    exit 1
fi
rust_notice="$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html"
test -s "$rust_notice" || { echo "Missing Rust standard library notices" >&2; exit 1; }

# Panic messages name source files. Keep the account name out of their paths.
paths="target.'cfg(all())'.rustflags=['--remap-path-prefix=$HOME=~']"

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
    # Never build into a previous bundle. Keep completed artifacts intact on failure.
    output=$dest
    dest=$(mktemp -d "$output/.pack-XXXXXXXX")
    trap 'rm -rf "$dest"' EXIT
    identity=${INITD_MAC_IDENTITY:-}
    profile=${INITD_NOTARY_PROFILE:-}
    if [ -n "$profile" ] && [ -z "$identity" ]; then
        echo 'A Developer ID Application identity is required for notarization.' >&2
        exit 1
    fi
    bundle_zip() {
        if [ -n "$identity" ]; then
            codesign --force --timestamp --options runtime --sign "$identity" "$1"
            codesign -dvvv "$1" 2>&1 | grep -q '^Authority=Developer ID Application:' || {
                echo "Expected a Developer ID Application signature on $1" >&2
                exit 1
            }
        else
            codesign --force --sign - "$1"
        fi
        codesign --verify --strict --deep "$1"
        if [ -n "$profile" ]; then
            ditto -c -k --keepParent "$1" "$2.submit.zip"
            xcrun notarytool submit "$2.submit.zip" --keychain-profile "$profile" --wait
            xcrun stapler staple "$1"
            xcrun stapler validate "$1"
            spctl --assess --type execute "$1"
        fi
        ditto -c -k --keepParent "$1" "$2"
    }
    app="$dest/initd Rust.app"
    setup="$dest/initd Setup.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" \
        "$setup/Contents/MacOS" "$setup/Contents/Resources"
    app_bin="$app/Contents/MacOS/initd"
    setup_bin="$setup/Contents/MacOS/setup"
    target_dir="${CARGO_TARGET_DIR:-target}"
    if [ "${1:-mac}" = mac-universal ]; then
        arch=universal
        for cpu in aarch64 x86_64; do
            target="$cpu-apple-darwin"
            cargo build --config "$paths" --locked --release --target "$target"
            INITD_VERSION="$version" rustc --edition 2024 -C opt-level=s -C lto -C strip=symbols --target "$target" \
                scripts/installer/macos.rs -o "$dest/setup-$cpu"
        done
        lipo -create "$target_dir/aarch64-apple-darwin/release/initd" \
            "$target_dir/x86_64-apple-darwin/release/initd" -output "$app_bin"
        lipo -create "$dest/setup-aarch64" "$dest/setup-x86_64" -output "$setup_bin"
        for slice in arm64 x86_64; do
            lipo "$app_bin" -verify_arch "$slice"
            lipo "$setup_bin" -verify_arch "$slice"
        done
    else
        arch=$(uname -m)
        cargo build --config "$paths" --locked --release
        cp "$target_dir/release/initd" "$app_bin"
        INITD_VERSION="$version" rustc --edition 2024 -C opt-level=s -C lto -C strip=symbols \
            scripts/installer/macos.rs -o "$setup_bin"
    fi
    for bundle in "$app" "$setup"; do
        cp LICENSE "$bundle/Contents/Resources/LICENSE.txt"
        cp licenses/THIRD-PARTY.txt "$rust_notice" "$bundle/Contents/Resources/"
    done
    cp scripts/Credits.html "$app/Contents/Resources/"
    icon="$app/Contents/Resources/initd.icns"
    iconutil -c icns -o "$icon" assets/initd.iconset
    python3 scripts/pack-icon.py "$icon"
    sed "s/@VERSION@/$version/g" scripts/rust-Info.plist > "$app/Contents/Info.plist"
    archive="$dest/initd-macos-$arch.zip"
    bundle_zip "$app" "$archive"

    # Far smaller than a ZIP. macOS can read it since version 11.
    aa archive -D "$app" -a lzma -b 64m -exclude-field uid,gid -o "$setup/Contents/Resources/initd.aar"
    cp "$icon" "$setup/Contents/Resources/initd.icns"
    info="$setup/Contents/Info.plist"
    cp "$app/Contents/Info.plist" "$info"
    plutil -replace CFBundleName -string 'initd Setup' "$info"
    plutil -replace CFBundleDisplayName -string 'initd Setup' "$info"
    plutil -replace CFBundleIdentifier -string dev.initd.rust.setup "$info"
    plutil -replace CFBundleExecutable -string setup "$info"
    plutil -insert LSUIElement -bool YES "$info"
    installer="$dest/initd-$version-macos-$arch-setup.zip"
    bundle_zip "$setup" "$installer"
    python3 scripts/installer/test-packaging.py "$installer"
    for artifact in "$app" "$setup" "$archive" "$installer"; do
        name=$(basename "$artifact")
        if [ -d "$output/$name" ]; then
            mv "$output/$name" "$dest/old-$name"
        fi
        mv "$artifact" "$output/$name"
    done
    (cd "$output" && shasum -a 256 "initd-macos-$arch.zip" "initd-$version-macos-$arch-setup.zip" > "initd-$version-macos-$arch.sha256")
    ;;
  windows-arm64)
    command -v aarch64-w64-mingw32-clang >/dev/null || {
        echo "Put the LLVM-MinGW bin directory in PATH first." >&2
        exit 1
    }
    export CARGO_TARGET_AARCH64_PC_WINDOWS_GNULLVM_LINKER=aarch64-w64-mingw32-clang
    python3 scripts/installer/windows-gnu.py "$dest" "$rust_notice" "$paths"
    ;;
  *) echo "usage: sh scripts/package-rust.sh [mac|mac-universal|windows-arm64]" >&2; exit 2 ;;
esac
