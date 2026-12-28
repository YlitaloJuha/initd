#!/bin/sh
# A manual check. Optional steps are explicit and never launch a window.
set -eu
cd "$(dirname "$0")/.."

usage() {
    echo 'Usage: sh scripts/check-rust.sh [--windows] [--previews] [--benchmark] [--providers] [--feeds] [--t3]'
}

for feature in "$@"; do
    case "$feature" in
        --windows|--previews|--benchmark|--providers|--feeds) ;;
        --t3) : "${INITD_T3_SOURCE:?Set INITD_T3_SOURCE to a local T3 source checkout}" ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done

python3 scripts/check-secrets.py
python3 scripts/test-secrets.py
python3 scripts/test-blocklist.py
python3 scripts/test-prove-test.py
if command -v zsh >/dev/null; then
    python3 scripts/test-fixture.py
fi
if [ "$(uname -s)" = Darwin ]; then
    python3 scripts/test-notices.py
fi
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --lib many_small_files_move_quickly -- --ignored --nocapture

for feature in "$@"; do
    case "$feature" in
        --windows)
            cargo clippy --locked --all-targets --target aarch64-pc-windows-msvc -- -D warnings
            ;;
        --previews)
            cargo test --locked --lib previews -- --ignored --nocapture
            ;;
        --t3)
            cargo test --locked --lib provider::recordings -- --ignored --nocapture
            ;;
        --benchmark)
            cargo test --release --locked --lib long_session -- --ignored --nocapture
            ;;
        --providers)
            # Never borrow the developer's sign-in or model preferences.
            mkdir -p build
            home="$(mktemp -d "$PWD/build/cli-smoke-XXXXXX")"
            mkdir "$home/claude" "$home/codex"
            CLAUDE_CONFIG_DIR="$home/claude" CODEX_HOME="$home/codex" \
              CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 \
              cargo test --locked --lib installed_ -- --ignored --nocapture
            ;;
        --feeds)
            # Only the public release metadata, on request. No CLI update.
            mkdir -p build
            fetch_public() {
                curl -q --silent --show-error --fail --location --max-redirs 3 \
                    --proto '=https' --compressed --max-time 30 --max-filesize 8388608 \
                    -o "build/$1" "$2"
            }
            fetch_public claude-notes.xml https://claude.com/changelog/rss.xml
            fetch_public codex-notes.xml https://developers.openai.com/codex/changelog/rss.xml
            fetch_public claude-tags.json 'https://registry.npmjs.org/-/package/@anthropic-ai%2fclaude-code/dist-tags'
            fetch_public codex-tags.json 'https://registry.npmjs.org/-/package/@openai%2fcodex/dist-tags'
            cargo test --locked --lib public_samples -- --ignored --nocapture
            ;;
    esac
done
