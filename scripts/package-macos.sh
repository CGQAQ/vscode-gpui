#!/bin/bash
# Assemble previously built artifacts into an ad hoc signed local macOS app.
set -euo pipefail

fail() { printf '%s\n' "$*" >&2; exit 1; }
usage='Usage: scripts/package-macos.sh [--debug]'
[[ $# -le 1 ]] || fail "$usage"
case "${1:-}" in
    '') profile=release ;;
    --debug) profile=debug ;;
    -h|--help) echo "$usage"; exit 0 ;;
    *) fail "$usage" ;;
esac

cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin ]] || fail "Packaging requires macOS."
binary="${CARGO_TARGET_DIR:-target}/$profile/code-gpui"
[[ -x "$binary" ]] || fail "Build $binary first. See scripts/README.md."
# What extensions search with.
search="${CARGO_TARGET_DIR:-target}/$profile/rg"
[[ -x "$search" ]] || fail "Build $search first. See scripts/README.md."
[[ -f host/dist/host.mjs ]] || fail "Build host/dist/host.mjs first. See scripts/README.md."

node_bin=$(node -p 'process.execPath')
node_license="$(dirname "$node_bin")/../LICENSE"
[[ $(node -p 'process.versions.node.split(".")[0]') == 24 && -f "$node_license" ]] ||
    fail "Put an official Node.js 24 distribution with its LICENSE on PATH."
# Reject Node builds linked to Homebrew or other libraries outside macOS.
if otool -L "$node_bin" | tail -n +2 | grep -Ev '^[[:space:]]+(/usr/lib/|/System/Library/)'; then
    fail "Use a standalone Node.js 24 distribution. External libraries are listed above."
fi
arch=$(uname -m)
for program in "$binary" "$search"; do
    lipo "$program" -verify_arch "$arch" || fail "$program is not for $arch."
done
lipo "$node_bin" -verify_arch "$arch" || fail "$node_bin is not for $arch."

mkdir -p dist
out="$PWD/dist/Code GPUI.app"
if [[ -e "$out" || -L "$out" ]]; then
    [[ ! -L "$out" && $(plutil -extract CFBundleIdentifier raw "$out/Contents/Info.plist") == local.code-gpui.editor ]] ||
        fail "Refusing to replace an unrelated app at $out"
fi
stage=$(mktemp -d "$PWD/dist/.code-gpui.XXXXXXXX")
cleanup() {
    if [[ -d "$stage/previous.app" && ! -e "$out" ]]; then
        mv "$stage/previous.app" "$out" || return
    fi
    rm -rf "$stage"
}
trap cleanup EXIT

app="$stage/Code GPUI.app"
macos="$app/Contents/MacOS"
resources="$app/Contents/Resources"
host="$resources/host"
notices="$resources/Notices"
mkdir -p "$macos"
install -m 755 "$binary" "$macos/code-gpui"
install -m 755 "$node_bin" "$macos/node"
mkdir -p "$resources"
install -m 644 assets/icon/code-gpui.icns "$resources/code-gpui.icns"
"$node_bin" scripts/package-resources.mjs "$resources" "$node_license" "$search"
(
    cd "$host"
    npm ci --omit=dev --ignore-scripts --no-audit --no-fund
)

target=$(rustc -vV | awk '/^host: / { print $2 }')
version=$(cargo metadata --locked --format-version 1 --filter-platform "$target" |
    node scripts/notices.mjs "$notices")
plist="$app/Contents/Info.plist"
cp scripts/Info.plist "$plist"
plutil -replace CFBundleShortVersionString -string "$version" "$plist"
plutil -replace CFBundleVersion -string "$version" "$plist"
plutil -lint "$plist"

codesign --force --sign - --timestamp=none "$macos/node"
find "$host/dist/node_modules/@vscode" -name rg -type f -exec chmod 755 {} + \
    -exec codesign --force --sign - --timestamp=none {} +
codesign --force --sign - --timestamp=none "$app"
codesign --verify --deep --strict "$app"
"$macos/node" --check "$host/dist/host.mjs"
"$macos/node" --check "$host/dist/emmet/extension.cjs"
"$macos/node" --check "$host/dist/markdown/extension.cjs"
"$macos/node" --check "$host/dist/notebooks/ipynb/dist/ipynbMain.node.js"
for source in "$host"/builtin/{*.cjs,*.mjs,*/*.cjs,*/*.mjs}; do
    "$macos/node" --check "$source"
done

if [[ -d "$out" ]]; then mv "$out" "$stage/previous.app"; fi
mv "$app" "$out"
printf 'Built %s (%s)\n' "$out" "$profile"
