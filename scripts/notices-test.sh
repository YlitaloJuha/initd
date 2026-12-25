#!/bin/sh
# A copy of initd to try notifications by hand on a Mac. It has its own data
# folder and identifier, so it can run beside the installed initd and never
# touches its chats, settings or permission. Nothing of this is in a release.
set -eu
cd "$(dirname "$0")/.."

name=initd-notices-test
id=dev.initd.notices-test
dest="$PWD/build/notices-test"
app="$dest/initd Test.app"
data="$HOME/Library/Application Support/dev.initd.$name"

usage() {
    echo 'Usage: sh scripts/notices-test.sh build|start|remove'
    echo 'build   Build the test app from the last commit. Opens nothing.'
    echo 'start   Sign it with your Developer ID and open it.'
    echo 'remove  Delete the test app and its data.'
}

running() { pgrep -f "$app/Contents/MacOS/initd" >/dev/null; }

case "${1:-}" in
  build)
    if running; then echo 'Quit the test app first.' >&2; exit 1; fi
    rm -rf "$app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$dest/project"
    source=$(mktemp -d "$dest/source-XXXXXX")
    trap 'rm -rf "$source"' EXIT
    git archive HEAD | tar -x -C "$source"
    # The name of the data folder is in this one place. Stop if that changes.
    [ "$(grep -rFo '"initd-rust"' "$source/src" | wc -l)" -eq 1 ] || {
        echo 'The data folder is no longer set in one place. Update this script.' >&2
        exit 1
    }
    sed -i '' "s/\"initd-rust\"/\"$name\"/" "$source/src/store.rs"
    # Lets the finished program say which folder it uses, without a window.
    echo 'pub fn data_folder() { println!("{}", store::Store::path().unwrap().display()); }' \
        >> "$source/src/lib.rs"
    sed -i '' 's/^fn main() {$/& if std::env::args().any(|a| a == "--data-folder") { return initd::data_folder(); }/' \
        "$source/src/main.rs"
    grep -q -- --data-folder "$source/src/main.rs"
    target=${CARGO_TARGET_DIR:-"$dest/target"}
    CARGO_TARGET_DIR="$target" cargo build --manifest-path "$source/Cargo.toml" --locked --release
    cp "$target/release/initd" "$app/Contents/MacOS/initd"
    # Fail before anyone opens it, not after.
    if [ "$("$app/Contents/MacOS/initd" --data-folder)" != "$data" ]; then
        rm -rf "$app"
        echo 'The build would use the real data folder.' >&2
        exit 1
    fi
    iconutil -c icns -o "$app/Contents/Resources/initd.icns" assets/initd.iconset
    sed 's/@VERSION@/0.0.1/g' scripts/rust-Info.plist > "$app/Contents/Info.plist"
    plutil -replace CFBundleIdentifier -string "$id" "$app/Contents/Info.plist"
    codesign --force --sign - "$app"
    echo "Built $app"
    ;;
  start)
    [ -d "$app" ] || { echo 'Run it with build first.' >&2; exit 1; }
    codesign --force --options runtime --timestamp=none \
        --sign "${INITD_MAC_IDENTITY:-Developer ID Application}" "$app"
    codesign --verify --strict "$app"
    open "$app" --args "$dest/project"
    ;;
  remove)
    if running; then echo 'Quit the test app first.' >&2; exit 1; fi
    library="$HOME/Library"
    rm -rf "$dest" "$data" \
        "$library/WebKit/$id" "$library/Caches/$id" "$library/HTTPStorages/$id" \
        "$library/Saved Application State/$id.savedState" \
        "$library/Preferences/$id.plist"
    echo 'Removed the test app and its data.'
    ;;
  -h|--help) usage ;;
  *) usage >&2; exit 2 ;;
esac
