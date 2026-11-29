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
OUT="${GALLERY_OUT:-$PWD/build-dev/gallery}" # GALLERY_OUT: another folder, as for a probe run beside a gallery under review

restore() {
  "$S/dev-run.sh" stop
  # The run's own log (its dev-only traces) kept beside the images before its state is put away.
  [ -d "$KEPT" ] && for f in zero.log zerod.log; do [ -f "$DEV/$f" ] && cp "$DEV/$f" "$OUT/$f"; done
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

# The CLIs' own files in Zero Dev's home (DevBuild.home), fixed, so every run draws the same lists: Codex's model
# catalogue (names with hyphens and spaces, as Codex writes them) and Claude Code's MCP servers, a user one and a
# project's.
mkdir -p "$DEV/home/.codex"
levels='[{"effort":"low","description":"Fast, light reasoning"},{"effort":"medium","description":"Balanced"},{"effort":"high","description":"Deeper reasoning"},{"effort":"xhigh","description":"The deepest, slowest"}]'
model() { printf '{"slug":"%s","display_name":"%s","description":"%s","priority":%s,"visibility":"list","context_window":%s,"default_reasoning_level":"medium","supported_reasoning_levels":%s}' "$1" "$2" "$3" "$4" "$5" "$levels"; }
cat > "$DEV/home/.codex/models_cache.json" <<JSON
{"models":[
$(model gpt-6.1-terra "GPT-6.1 Terra" "Efficient model that excels at visual understanding and computer use." 1 400000),
$(model sol-6.1 "Sol 6.1" "Previous generation model for coding and everyday work." 2 500000),
$(model gpt-5.5 "GPT-5.5" "A general model for long tasks." 3 1000000),
$(model daybreak-blue "Daybreak Blue" "A small, quick model." 4 128000),
$(model hidden-model "Hidden" "Not listed." 5 128000 | sed 's/"visibility":"list"/"visibility":"hide"/')
]}
JSON
cat > "$DEV/home/.claude.json" <<'JSON'
{"mcpServers":{"linear":{"type":"http","url":"https://mcp.example.invalid/linear"}},
 "projects":{"/Users/you/acme-web":{"mcpServers":{"postgres":{"command":"npx","args":["-y","@modelcontextprotocol/server-postgres","postgres://localhost/acme"],"env":{"PGPASSWORD":"x"}}}}}}
JSON

start=$(date +%s)
E2E_BUILT=1 E2E_WAIT=2400 E2E_OUT="$OUT" E2E_ARGS=--gallery "$S/e2e.sh" >/dev/null
ok=$?
restore
trap - EXIT INT TERM
if pgrep -f "$PWD/build-dev/Zero Dev.app/" >/dev/null; then echo "Zero Dev is still running" >&2; exit 1; fi
grep -v '| pass |' "$OUT/results.md" 2>/dev/null | grep '|' | tail -n +3
echo "$(ls "$OUT"/*.png 2>/dev/null | wc -l | tr -d ' ') images in $OUT (index.md), $(($(date +%s) - start))s after the build"
exit $ok
