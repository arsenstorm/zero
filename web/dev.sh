#!/bin/sh
# `make web` (the mock) and `make web-live` (zero-beta): Vite's dev server with hot reload, no cargo, no zerod.
# Runs from the main checkout or any git worktree of it: node_modules and ../zero-private come from the main one.
# WEB_PORT moves the page; MOCK_PORT the mock (default WEB_PORT - 1); ZERO_URL the zero-beta for live.
set -e
web=$(cd "$(dirname "$0")" && pwd)
main=$(cd "$(git -C "$web" rev-parse --path-format=absolute --git-common-dir)/.." && pwd)
[ -e "$web/node_modules" ] || ln -s "$main/web/node_modules" "$web/node_modules"
export VITE_CONFIG_NATIVE_IGNORE_WARNING=true
export ZERO_PRIVATE="${ZERO_PRIVATE:-$main/../zero-private/icons/macos}"
cd "$web"

pids=""
stop() { [ -n "$pids" ] && kill $pids 2>/dev/null; pids=""; }
trap stop EXIT
trap 'stop; exit 130' INT
trap 'stop; exit 143' TERM

if [ "$1" = live ]; then
  export WEB_PORT="${WEB_PORT:-5189}" ZERO_URL="${ZERO_URL:-http://127.0.0.1:47300}"
  echo "Against zero-beta at $ZERO_URL. The first time, pair this page with a code from zero-beta."
else
  export WEB_PORT="${WEB_PORT:-5199}"
  export MOCK_PORT="${MOCK_PORT:-$((WEB_PORT - 1))}"
  bun mock/server.ts &
  pids="$!"
fi
# --bypass-lock: other tasks and worktrees run their own dev servers of this project at once.
node_modules/.bin/vite dev --clearScreen false --bypass-lock &
pids="$pids $!"
echo "Open http://zero.localhost:$WEB_PORT"
wait $pids
