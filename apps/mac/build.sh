#!/bin/sh
# Zero for Mac: builds build/mac/Zero.app, signed. Installing it is a separate step, the user's to allow:
#   ditto build/mac/Zero.app /Applications/Zero.app
# ZERO_SIGN: the codesigning identity, as for zerod's installs (scripts/install-zerod.sh).
set -eu
: "${ZERO_SIGN:?ZERO_SIGN: the identity to sign with}"
root=$(cd "$(dirname "$0")/../.." && pwd)
app=$root/build/mac/Zero.app
cd "$root/apps/mac"
lockf /tmp/zero-cargo.lock swift build -c release --scratch-path "$root/build/mac/swift"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$root/build/mac/swift/release/Zero" "$app/Contents/MacOS/Zero"
cp Resources/Info.plist "$app/Contents/Info.plist"
cp "$root/apps/macos/Resources/AppIcon.icns" "$app/Contents/Resources/AppIcon.icns"
codesign --force --options runtime --sign "$ZERO_SIGN" "$app"
codesign --verify --strict "$app"
echo "$app"
