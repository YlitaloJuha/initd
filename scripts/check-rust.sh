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
sh scripts/run-ignored.sh workspace::loose::tests::many_small_files_move_quickly

for feature in "$@"; do
    case "$feature" in
        --windows)
            cargo clippy --locked --all-targets --target aarch64-pc-windows-msvc -- -D warnings
            ;;
        --previews)
            sh scripts/run-ignored.sh ui::tests::previews
            ;;
        --t3)
            sh scripts/run-ignored.sh provider::recordings::claude_recordings \
                provider::recordings::codex_recordings
            if rustc --print cfg | grep -qx unix; then
                sh scripts/run-ignored.sh provider::recordings::claude_background_recordings \
                    provider::recordings::codex_children_with_an_earlier_parent_completion
            fi
            ;;
        --benchmark)
            sh scripts/run-ignored.sh --release ui::tests::long_session
            ;;
        --providers)
            # Never borrow the developer's sign-in or model preferences.
            mkdir -p build
            home="$(mktemp -d "$PWD/build/cli-smoke-XXXXXX")"
            mkdir "$home/claude" "$home/codex"
            (
                export CLAUDE_CONFIG_DIR="$home/claude" CODEX_HOME="$home/codex"
                export CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1
                sh scripts/run-ignored.sh provider::tests::installed_catalogues
                if rustc --print cfg | grep -qx unix; then
                    sh scripts/run-ignored.sh plugins::tests::installed_clis_list_their_plugins
                fi
            )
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
            sh scripts/run-ignored.sh news::tests::public_samples
            ;;
    esac
done
