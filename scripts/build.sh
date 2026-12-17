#!/bin/sh
# Build the shared Rust desktop app.
# For the legacy AppKit editor, run zsh scripts/build-swift-legacy.sh.
set -eu
cd "$(dirname "$0")/.."

usage() {
    echo 'Usage: sh scripts/build.sh [debug|test|release|install]'
    echo 'Debug is the default. On macOS, release builds the app, portable ZIP and setup in build/rust/.'
    echo 'Only install opens the macOS installer for installation, repair, update or removal.'
}

[ "$#" -le 1 ] || { usage >&2; exit 2; }
case "${1:-debug}" in
    debug) exec cargo build --locked ;;
    test) exec cargo test --locked ;;
    release|install)
        if [ "$(uname -s)" != Darwin ]; then
            if [ "$1" = install ]; then
                echo 'The install command requires macOS.' >&2
                exit 2
            fi
            exec cargo build --locked --release
        fi
        sh scripts/package-rust.sh mac
        if [ "$1" = install ]; then
            exec "build/rust/initd Setup.app/Contents/MacOS/setup"
        fi
        ;;
    -h|--help) usage ;;
    *) usage >&2; exit 2 ;;
esac
