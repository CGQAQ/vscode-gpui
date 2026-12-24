#!/bin/bash
# Put the app of scripts/package-macos.sh into a disk image, and try the image.
set -euo pipefail

fail() { printf '%s\n' "$*" >&2; exit 1; }
[[ $# -eq 0 ]] || fail 'Usage: scripts/package-dmg.sh'
cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin ]] || fail "Packaging requires macOS."
app="dist/Code GPUI.app"
[[ -d "$app" ]] || fail "Run scripts/package-macos.sh first."
codesign --verify --deep --strict "$app"
version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
out="dist/CodeGPUI-$version-macos-$(uname -m).dmg"

stage=$(mktemp -d "$PWD/dist/.dmg.XXXXXXXX")
mounted=
# The system can still look at a program that has just run.
unmount() {
    for pause in 1 2 4 8; do
        if hdiutil detach "$stage/mounted" -quiet; then return; fi
        sleep $pause
    done
    hdiutil detach "$stage/mounted" -force -quiet
}
cleanup() {
    [[ -z "$mounted" ]] || hdiutil detach "$stage/mounted" -force -quiet || true
    rm -rf "$stage"
}
trap cleanup EXIT
mkdir "$stage/image" "$stage/mounted"
ditto "$app" "$stage/image/Code GPUI.app"
ln -s /Applications "$stage/image/Applications"

# Other programs, such as Spotlight, can hold the new volume for a moment.
for try in 1 2 3 4 5; do
    if hdiutil create -volname "Code GPUI" -srcfolder "$stage/image" -fs HFS+ \
        -format UDZO -ov "$stage/image.dmg"; then
        break
    fi
    [[ $try -lt 5 ]] || fail "hdiutil cannot make the image."
    sleep $((try * 5))
done

hdiutil attach "$stage/image.dmg" -nobrowse -readonly -mountpoint "$stage/mounted" -quiet
mounted=1
copy="$stage/mounted/Code GPUI.app"
codesign --verify --deep --strict "$copy"
[[ $("$copy/Contents/MacOS/code-gpui" --version) == "Code GPUI $version" ]] ||
    fail "The app in the image does not start."
unmount
mounted=

mv -f "$stage/image.dmg" "$out"
printf 'Built %s\n' "$out"
