#!/bin/sh
# Shows whether a test fails on the code of an earlier commit and passes on the current code.
# Both run in a temporary copy, so the working tree and Git stay as they are.
set -eu
cd "$(dirname "$0")/.."

usage() {
    echo 'Usage: sh scripts/prove-test.sh <test filter> [base commit]'
    echo 'The base is HEAD unless given, which suits work that is not committed yet.'
}

case "${1:-}" in
    -h|--help) usage; exit 0 ;;
    ''|-*) usage >&2; exit 2 ;;
esac
[ "$#" -le 2 ] || { usage >&2; exit 2; }
filter=$1
base="$(git rev-parse --verify --quiet "${2:-HEAD}^{commit}")" || {
    echo "Unknown commit: ${2:-HEAD}" >&2
    exit 2
}

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
trap 'exit 130' HUP INT TERM
copy="$tmp/initd"
# Built dependencies are reused. A clone takes no space where the file system supports it.
target="${CARGO_TARGET_DIR:-target}/debug"
if [ -d "$target" ]; then
    mkdir "$tmp/target"
    cp -Rpc "$target" "$tmp/target/" 2>/dev/null || cp -Rp "$target" "$tmp/target/"
fi
export CARGO_TARGET_DIR="$tmp/target"

could_not_run() {
    echo "Could not run · $1"
    grep -E -A 6 '^error' "$tmp/log" | head -n 24 || true
    exit 2
}

# Takes a tar archive of the source. Cargo compares times, so every file has to be newer than
# the last build.
unpack() {
    rm -rf "$copy"
    mkdir "$copy"
    tar -xmf - -C "$copy"
}

# Prints how many tests passed and failed.
run() {
    (cd "$copy" && cargo test --locked --lib -- "$filter") >"$tmp/log" 2>&1 || true
    sed -n 's/^test result: [A-Za-z]*\. \([0-9]*\) passed; \([0-9]*\) failed.*/\1 \2/p' "$tmp/log"
}

names() {
    sed -n "s/^test \(.*\) \.\.\. $1\$/  \1/p" "$tmp/log"
}

# Prints the test-only items of a source file (want=1) or everything else (want=0), each with
# the attributes and comments above it.
items() {
    awk -v want="$1" '
        inside { if (want) print; if (/^(}|[])]+;$)/) inside = 0; next }
        /^(#!?\[|\/\/)/ {
            head = head $0 "\n"
            if (/^#\[(test\]|cfg\((all\()?test[,)])/) test = 1
            next
        }
        { if (test == want) printf "%s%s\n", head, $0; inside = test && !/[;}]$/; head = ""; test = 0 }
        END { if (!want) printf "%s", head }
    ' "$2"
}

sources() {
    git -c core.quotePath=off ls-files -co --exclude-standard -- "$@" | while IFS= read -r file; do
        if [ -f "$file" ]; then echo "$file"; fi
    done
}

echo 'Testing the current code…'
sources | tar -cf - -T - | unpack
result="$(run)"
[ -n "$result" ] || could_not_run 'The current code does not compile or the run broke off.'
passed=${result% *}
failed=${result#* }
if [ "$failed" -gt 0 ]; then
    echo 'Not proved · Fails with the change:'
    names FAILED
    exit 1
fi
[ "$passed" -gt 0 ] || could_not_run "No test ran for “${filter}”."

short="$(git rev-parse --short "$base")"
echo "Testing the code of $short with the current tests…"
git archive "$base" | unpack
sources src scripts/fixtures | while IFS= read -r file; do
    old="$copy/$file"
    if cmp -s "$file" "$old"; then continue; fi
    case "$file" in
        scripts/*|*/tests.rs|*/tests/*|*/recordings.rs) new=1 ;;
        *) if [ -f "$old" ]; then new=; else new=1; fi ;;
    esac
    if [ "$new" ]; then
        mkdir -p "$(dirname "$old")"
        cp "$file" "$old"
    else
        items 0 "$old" >"$tmp/file"
        items 1 "$file" >>"$tmp/file"
        cp "$tmp/file" "$old"
    fi
done
result="$(run)"
[ -n "$result" ] || could_not_run "The tests do not compile on $short or the run broke off."
if [ "${result% *}" -gt 0 ]; then
    echo "Not proved · Passes on $short too:"
    names ok
    if [ "${result#* }" -gt 0 ]; then
        echo 'Only these fail there:'
        names FAILED
    fi
    exit 1
fi
[ "${result#* }" -eq "$passed" ] || could_not_run "Not every test exists on $short."
echo "Proved · Fails on $short and passes with the change:"
names FAILED
# The reason tells whether they fail over the change itself.
sed -n -e '/ panicked at /{s/.* panicked at //;p;n;p;}' -e '/^Error: /p' "$tmp/log" |
    head -n 8 | cut -c 1-160 | sed 's/^/    /'
