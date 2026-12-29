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
# Outside the repository, or an agent could read and change the code of initd.
project="$HOME/$name"

usage() {
    echo 'Usage: sh scripts/notices-test.sh build|start|remove'
    echo 'build   Build the test app from the last commit. Opens nothing.'
    echo 'start   Sign it with your Developer ID and open it.'
    echo 'remove  Delete the test app, its data and its project folder.'
}

not_running() {
    if pgrep -f "$app/Contents/MacOS/initd" >/dev/null; then
        echo 'Quit the test app first.' >&2
        exit 1
    fi
}

own_identifier() {
    [ "$(plutil -extract CFBundleIdentifier raw "$1/Contents/Info.plist")" = "$id" ] || {
        echo "$1 does not have the identifier $id. Build it again." >&2
        exit 1
    }
}

mark() {
    printf '%s\n' "$id" > "$1/.initd-notices-test"
}

# Whether this script made and marked the folder.
marked() {
    marker="$1/.initd-notices-test"
    [ ! -L "$1" ] && [ ! -L "$marker" ] && [ -f "$marker" ] && [ "$(cat "$marker")" = "$id" ]
}

exists() {
    [ -e "$1" ] || [ -L "$1" ]
}

check_folders() {
    for folder in "$project" "$data"; do
        if exists "$folder" && ! marked "$folder"; then
            echo "This folder was not created by this test. Leaving it alone: $folder" >&2
            exit 1
        fi
    done
}

check_bundle() {
    if [ -L "$dest" ] || [ -L "$app" ]; then
        echo 'The test app or its folder has been replaced by a link.' >&2
        exit 1
    fi
    if [ -e "$app" ]; then own_identifier "$app"; fi
}

case "${1:-}" in
  build)
    not_running
    check_bundle
    rm -rf "$app"
    mkdir -p "$dest"
    # The app gets its place only when all of it is right.
    work=$(mktemp -d "$dest/work-XXXXXX")
    trap 'rm -rf "$work"' EXIT
    mark "$work"
    source="$work/source"
    new="$work/new.app"
    mkdir -p "$source" "$new/Contents/MacOS" "$new/Contents/Resources"
    sed -e 's/@VERSION@/0.0.1/g' -e "s/>dev\.initd\.rust</>$id</" scripts/rust-Info.plist \
        > "$new/Contents/Info.plist"
    own_identifier "$new"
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
    if ! exists "$dest/target" && [ -z "${CARGO_TARGET_DIR:-}" ]; then
        mkdir "$dest/target"
        mark "$dest/target"
    fi
    # Cargo keeps its cache out of backups only when it makes the folder itself.
    target=${CARGO_TARGET_DIR:-"$dest/target/cargo"}
    CARGO_TARGET_DIR="$target" cargo build --manifest-path "$source/Cargo.toml" --locked --release
    cp "$target/release/initd" "$new/Contents/MacOS/initd"
    if [ "$("$new/Contents/MacOS/initd" --data-folder)" != "$data" ]; then
        echo 'The build would use the real data folder.' >&2
        exit 1
    fi
    iconutil -c icns -o "$new/Contents/Resources/initd.icns" assets/initd.iconset
    codesign --force --sign - "$new"
    mv "$new" "$app"
    echo "Built $app"
    ;;
  start)
    [ -d "$app" ] || { echo 'Run it with build first.' >&2; exit 1; }
    not_running
    check_bundle
    check_folders
    # Once is enough, and each time macOS may ask for the certificate.
    codesign -dvv "$app" 2>&1 | grep -q '^Authority=Developer ID Application:' ||
        codesign --force --options runtime --timestamp=none \
            --sign "${INITD_MAC_IDENTITY:-Developer ID Application}" "$app"
    codesign --verify --strict "$app"
    mkdir -p "$(dirname "$data")"
    for folder in "$project" "$data"; do
        if [ ! -d "$folder" ]; then
            mkdir "$folder"
            mark "$folder"
        fi
    done
    open "$app" --args "$project"
    ;;
  remove)
    not_running
    check_bundle
    check_folders
    library="$HOME/Library"
    rm -rf "$app" "$data" "$project" \
        "$library/WebKit/$id" "$library/Caches/$id" "$library/HTTPStorages/$id" \
        "$library/Saved Application State/$id.savedState" \
        "$library/Preferences/$id.plist"
    # What Cargo built is as large as the rest together, and a stopped build leaves its work.
    for folder in "$dest/target" "$dest"/work-??????; do
        if marked "$folder"; then
            rm -rf "$folder"
        elif exists "$folder"; then
            echo "This was not created by this test. Leaving it alone: $folder"
        fi
    done
    rmdir "$dest" 2>/dev/null || :
    echo 'Removed the test app, its data and its project folder.'
    ;;
  -h|--help) usage ;;
  *) usage >&2; exit 2 ;;
esac
