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
lipo -verify_arch "$arch" "$binary"
lipo -verify_arch "$arch" "$node_bin"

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
mkdir -p "$macos" "$host/dist" "$notices"
install -m 755 "$binary" "$macos/code-gpui"
install -m 755 "$node_bin" "$macos/node"
cp host/dist/host.mjs "$host/dist/"
mkdir -p "$host/dist/emmet"
cp host/dist/emmet/{extension.cjs,package.json,package.nls.json} "$host/dist/emmet/"
mkdir -p "$host/builtin/typescript" "$host/src"
cp host/src/{text-encoding.mjs,file-languages.json,webview-uri.mjs} "$host/src/"
cp host/builtin/{language.cjs,worker.mjs} "$host/builtin/"
for language in json css html markdown; do
    mkdir -p "$host/builtin/$language"
    cp host/builtin/"$language"/{extension.cjs,service.mjs,package.json} "$host/builtin/$language/"
done
cp host/builtin/markdown/{preview.mjs,panels.cjs} "$host/builtin/markdown/"
cp host/builtin/css/{settings.cjs,worker.mjs} "$host/builtin/css/"
cp host/builtin/html/{embedded,javascript,regions}.mjs "$host/builtin/html/"
cp host/builtin/typescript/{extension.cjs,package.json} "$host/builtin/typescript/"
mkdir -p "$host/builtin/git"
cp host/builtin/git/{extension.cjs,provider.cjs,package.json} "$host/builtin/git/"
cp host/package.json host/package-lock.json "$host/"
(
    cd "$host"
    npm ci --omit=dev --ignore-scripts --no-audit --no-fund
)

cp "$node_license" "$notices/Node-LICENSE.txt"
cp host/CODE-OSS-LICENSE.txt "$notices/"
cp assets/codicons/LICENSE "$notices/Codicons-LICENSE.txt"
cp assets/codicons/LICENSE-CODE "$notices/Codicons-LICENSE-CODE.txt"
target=$(rustc -vV | awk '/^host: / { print $2 }')
version=$(cargo metadata --locked --offline --format-version 1 --filter-platform "$target" |
    node scripts/notices.mjs "$notices")
plist="$app/Contents/Info.plist"
cp scripts/Info.plist "$plist"
plutil -replace CFBundleShortVersionString -string "$version" "$plist"
plutil -replace CFBundleVersion -string "$version" "$plist"
plutil -lint "$plist"

codesign --force --sign - --timestamp=none "$macos/node"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --deep --strict "$app"
"$macos/node" --check "$host/dist/host.mjs"
"$macos/node" --check "$host/dist/emmet/extension.cjs"
for source in "$host"/builtin/{language.cjs,worker.mjs,*/*.cjs,*/*.mjs}; do
    "$macos/node" --check "$source"
done

if [[ -d "$out" ]]; then mv "$out" "$stage/previous.app"; fi
mv "$app" "$out"
printf 'Built %s (%s)\n' "$out" "$profile"
