#!/bin/bash
# The gallery: every page and state of Zero Dev drawn to images for design review (DevGallery.swift), in
# build-dev/gallery/<area>-<state>[-narrow]-<light|dark>.png with index.md. Run as e2e.sh runs the checks (built,
# off every display, stopped at the end), from an empty state: Zero Dev's own (~/.zero-dev and its defaults) is set
# aside in ~/.zero-dev-kept first and put back after, also when the run fails.
cd "$(dirname "$0")/../../.."
S=apps/macos/scripts
DEV="$HOME/.zero-dev"
KEPT="$HOME/.zero-dev-kept"
DOMAIN=com.arsen.zero.dev
OUT="$PWD/build-dev/gallery"

restore() {
  "$S/dev-run.sh" stop
  if [ -d "$KEPT/zero-dev" ]; then rm -rf "$DEV" && mv "$KEPT/zero-dev" "$DEV"; fi
  if [ -f "$KEPT/defaults.plist" ]; then defaults delete $DOMAIN 2>/dev/null; defaults import $DOMAIN "$KEPT/defaults.plist" && rm "$KEPT/defaults.plist"; fi
  rmdir "$KEPT" 2>/dev/null
  return 0
}
# A run stopped before it could put the state back: put back first.
[ -d "$KEPT" ] && restore
# The tree must build before anything is drawn: a broken build is no design regression, and says so. Built before
# anything is set aside, so a failed build leaves the state as it was.
broken() { echo "tree does not build (not a design regression)" >&2; exit 1; }
swift build --package-path apps/macos 2>&1 | grep -E "error:" ; [ "${PIPESTATUS[0]}" = 0 ] || broken
"$S/dev.sh" || broken
mkdir -p "$KEPT"
[ -d "$DEV" ] && mv "$DEV" "$KEPT/zero-dev"
if defaults export $DOMAIN "$KEPT/defaults.plist" 2>/dev/null; then defaults delete $DOMAIN 2>/dev/null; else rm -f "$KEPT/defaults.plist"; fi
trap restore EXIT INT TERM

start=$(date +%s)
E2E_BUILT=1 E2E_OUT="$OUT" E2E_ARGS=--gallery "$S/e2e.sh" >/dev/null
ok=$?
restore
trap - EXIT INT TERM
if pgrep -f "$PWD/build-dev/Zero Dev.app/" >/dev/null; then echo "Zero Dev is still running" >&2; exit 1; fi
grep -v '| pass |' "$OUT/results.md" 2>/dev/null | grep '|' | tail -n +3
echo "$(ls "$OUT"/*.png 2>/dev/null | wc -l | tr -d ' ') images in $OUT (index.md), $(($(date +%s) - start))s after the build"
exit $ok
