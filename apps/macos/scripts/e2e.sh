#!/bin/bash
# Builds Zero Dev, runs its end-to-end checks (DevE2E: Zero Dev drives its own window, never the user's mouse,
# keyboard, browser or Zero, and takes no focus), stops it, and prints the results (build-dev/e2e/results.md).
# E2E_OUT and E2E_ARGS run another set the same way (gallery.sh: --gallery into build-dev/gallery); E2E_BUILT skips the build.
cd "$(dirname "$0")/../../.."
S=apps/macos/scripts
OUT="${E2E_OUT:-$PWD/build-dev/e2e}"
[ -n "${E2E_BUILT:-}" ] || "$S/dev.sh" || exit 1
rm -rf "$OUT"; mkdir -p "$OUT"
trap '"$S/dev-run.sh" stop' EXIT INT TERM
"$S/dev-run.sh" start --e2e "$OUT" ${E2E_ARGS:-} || exit 1
# The checks take about two minutes; a run that hangs is stopped at ten (E2E_WAIT, in seconds: the gallery's longer).
# A crash ends the wait at once: nothing will write the results.
for n in $(seq 1 $((${E2E_WAIT:-600} * 2))); do
  [ -f "$OUT/results.json" ] && break
  [ $n -gt 20 ] && ! pgrep -f "$PWD/build-dev/Zero Dev.app/Contents/MacOS/Zero" >/dev/null && break
  sleep 0.5
done
sleep 1
if [ -f "$OUT/results.md" ]; then cat "$OUT/results.md"; else echo "no results (hung or crashed):"; tail -5 "$OUT/log.txt" 2>/dev/null; fi
grep -q '"failed":0' "$OUT/results.json" 2>/dev/null
