#!/bin/bash
# Zero for Chrome's beta build (build-dev/web/remote-browser.md): apps/chrome as it is, with this folder's files in
# place of its manifest and flavour, and web/noise's wasm. Out: build-beta/chrome, loaded unpacked, and
# build-beta/chrome.zip beside it, which zero-beta builds in and hands to a paired page (`make beta` runs this first).
# It never names the native host nor ~/.zero: checked below, so this build can't reach the work Zero.
set -euo pipefail
cd "$(dirname "$0")/../.."
OUT=${1:-build-beta/chrome}
WASM=web/noise/out/zero_noise.wasm
[ -f "$WASM" ] || { echo "No $WASM: run web/noise/build.sh first" >&2; exit 1; }
rm -rf "$OUT" && mkdir -p "$OUT"
cp -R apps/chrome/. "$OUT/"
rm -f "$OUT/manifest.firefox.json"
cp apps/chrome-beta/{manifest.json,flavour.js,link.js,pairing.js,pair.html,pair.js} "$OUT/"
cp "$WASM" "$OUT/zero_noise.wasm"
if grep -rIl -e 'dev\.zero\.browser' -e 'connectNative' -e '\.zero/' "$OUT"; then
  echo "The beta build names the work Zero's host or folder (files above)" >&2
  exit 1
fi
rm -f "$OUT.zip"
(cd "$OUT" && zip -qrX "../$(basename "$OUT").zip" .)
echo "built $OUT and $OUT.zip"
