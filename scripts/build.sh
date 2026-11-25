#!/bin/zsh
# Build, test or install the app.
#   scripts/build.sh            Debug build  -> build/Build/Products/Debug/initd.app
#   scripts/build.sh test       unit tests
#   scripts/build.sh release    Release build
#   scripts/build.sh install    Release build copied to /Applications (quit and reopen initd afterwards)
cd "$(dirname "$0")/.." || exit 1
command -v xcodegen >/dev/null || { echo "xcodegen is missing: brew install xcodegen"; exit 1; }
xcodegen generate --quiet || exit 1

# Prints only what matters (errors, test totals, the verdict) and returns xcodebuild's own status.
run() {
  xcodebuild -project initd.xcodeproj -scheme initd -derivedDataPath build "$@" 2>&1 \
    | grep -E "error:|error :|Executed .* tests|\*\* (BUILD|TEST)"
  return ${pipestatus[1]}
}

case "${1:-debug}" in
  debug)   run -configuration Debug build ;;
  test)    run -configuration Debug test ;;
  release) run -configuration Release build ;;
  install) run -configuration Release build \
             && ditto build/Build/Products/Release/initd.app /Applications/initd.app \
             && echo "Installed to /Applications/initd.app" ;;
  *) echo "usage: scripts/build.sh [debug|test|release|install]"; exit 2 ;;
esac
