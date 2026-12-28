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

names() {
    sed -n "s/^test \(.*\) \.\.\. $1\$/  \1/p" "$tmp/log"
}

# A failed Cargo command only counts when libtest completed and reported failing tests.
# Keep the full names as filters can match different tests in different revisions.
run() {
    status=0
    (cd "$copy" && cargo test --locked --lib -- --format pretty --color never "$filter") >"$tmp/log" 2>&1 || status=$?
    result="$(sed -n 's/^test result: [A-Za-z]*\. \([0-9]*\) passed; \([0-9]*\) failed.*/\1 \2/p' "$tmp/log")"
    [ -n "$result" ] || could_not_run "$1"
    passed=${result% *}
    failed=${result#* }
    if [ "$failed" -gt 0 ]; then
        [ "$status" -eq 101 ] || could_not_run "$1"
    else
        [ "$status" -eq 0 ] || could_not_run "$1"
    fi
    names ok >"$tmp/passed"
    names FAILED >"$tmp/failed"
    [ "$(wc -l <"$tmp/passed")" -eq "$passed" ] &&
        [ "$(wc -l <"$tmp/failed")" -eq "$failed" ] || could_not_run "$1"
    LC_ALL=C sort "$tmp/passed" "$tmp/failed" >"$tmp/names"
}

# Prints the test-only items of a source file (want=1) or everything else (want=0), each with
# the attributes and comments above it.
items() {
    awk -v want="$1" '
        inside { if (want) print; if (/^(}|[])]+;$)/) inside = 0; next }
        /^(#!?\[|\/\/)/ {
            if (/^#\[(test\]|cfg\((all\()?test[,)])/) test = 1
            # A test and its attribute can share a line.
            if (!test || /^\/\// || /\][[:space:]]*(\/\/.*)?$/) {
                head = head $0 "\n"
                next
            }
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

# A top-level #[cfg(test)] mod name; makes the whole file test code, including
# helpers with no attributes of their own. Check each ancestor, since only
# the outermost module needs the attribute. Follow Rust's two module layouts.
test_module() (
    case "$1" in
        src/lib.rs) exit 1 ;;
        */mod.rs) module=${1%/mod.rs} ;;
        *.rs) module=${1%.rs} ;;
        *) exit 1 ;;
    esac
    folder=${module%/*}
    name=${module##*/}
    case "$name" in *[!A-Za-z0-9_]*) exit 1 ;; esac
    if [ "$folder" = src ]; then
        set -- src/lib.rs
    else
        set -- "$folder.rs" "$folder/mod.rs"
    fi
    for parent do
        [ -f "$parent" ] || continue
        if items 1 "$parent" |
            grep -Eq "^(#\[[^]]+\][[:space:]]*)*(pub(\([^)]+\))?[[:space:]]+)?mod[[:space:]]+$name;"; then
            exit 0
        fi
        if test_module "$parent"; then exit 0; fi
    done
    exit 1
)

echo 'Testing the current code…'
sources | tar -cf - -T - | unpack
run 'The current code does not compile or the run broke off.'
if [ "$failed" -gt 0 ]; then
    echo 'Not proved · Fails with the change:'
    names FAILED
    exit 1
fi
[ "$passed" -gt 0 ] || could_not_run "No test ran for “${filter}”."
mv "$tmp/names" "$tmp/current"

short="$(git rev-parse --short "$base")"
echo "Testing the code of $short with the current tests…"
git archive "$base" | unpack
sources src scripts/fixtures | while IFS= read -r file; do
    old="$copy/$file"
    if cmp -s "$file" "$old"; then continue; fi
    case "$file" in
        scripts/*|*/tests.rs|*/tests/*) new=1 ;;
        *) if [ ! -f "$old" ] || test_module "$file"; then new=1; else new=; fi ;;
    esac
    if [ "$new" ]; then
        mkdir -p "$(dirname "$old")"
        cp "$file" "$old"
    else
        items 0 "$old" >"$tmp/file"
        items 0 "$file" >"$tmp/current-code"
        # A test nested inside production code is outside the top-level
        # splitter. Running its old assertion could prove a test-only edit.
        if grep -Eq '#[[:space:]]*\[[[:space:]]*test[[:space:]]*\]' "$tmp/file" "$tmp/current-code"; then
            could_not_run "Cannot separate tests from the code in $file."
        fi
        items 1 "$file" >>"$tmp/file"
        cp "$tmp/file" "$old"
    fi
done
run "The tests do not compile on $short or the run broke off."
cmp -s "$tmp/current" "$tmp/names" || could_not_run "The filter ran different tests on $short."
if [ "$passed" -gt 0 ]; then
    echo "Not proved · Passes on $short too:"
    names ok
    if [ "$failed" -gt 0 ]; then
        echo 'Only these fail there:'
        names FAILED
    fi
    exit 1
fi
echo "Proved · Fails on $short and passes with the change:"
names FAILED
# The reason tells whether they fail over the change itself.
sed -n -e '/ panicked at /{s/.* panicked at //;p;n;p;}' -e '/^Error: /p' "$tmp/log" |
    head -n 8 | cut -c 1-160 | sed 's/^/    /'
