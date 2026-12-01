#!/bin/sh
# The relay checks (relay.spec.ts): wrangler dev of apps/relay on this machine, zero-beta on it serving a built page,
# and the page opened from zero-beta's pair link, so all of it goes through the relay. ZERO_BETA: the zero-beta to run;
# ZERO_WEB: a built page (a web/dist). Its own folder (RELAY_WORK) and ports (RELAY_PORT, 48711, the next one for
# its inspector and the one after for zero-beta's page, the same across zero-beta's restart);
# never the user's zero-beta. WRANGLER: a wrangler to run, else the newest in npx's cache (nothing fetched).
# ZERO_WEB needs the Noise wasm in it: build web/noise (web/noise/build.sh) before the page.
set -e
cd "$(dirname "$0")/.."
beta=${ZERO_BETA:?the zero-beta to run} web=${ZERO_WEB:?a built page, as web/dist}
work=${RELAY_WORK:-${TMPDIR:-/tmp}/zero-web-relay} port=${RELAY_PORT:-48711}
for p in "$port" $((port + 1)) $((port + 2)); do
  if lsof -ti tcp:"$p" -sTCP:LISTEN > /dev/null; then echo "Port $p is in use: set RELAY_PORT" >&2; exit 1; fi
done
wrangler=${WRANGLER:-$(ls -t "$HOME"/.npm/_npx/*/node_modules/.bin/wrangler 2>/dev/null | head -1)}
[ -x "$wrangler" ] || { echo "No wrangler: set WRANGLER" >&2; exit 1; }
rm -rf "$work" && mkdir -p "$work"
(cd ../apps/relay && WRANGLER_SEND_METRICS=false WRANGLER_LOG_PATH="$work/logs" XDG_CONFIG_HOME="$work/config" \
  exec perl -e 'setpgrp(0,0); exec @ARGV or die' "$wrangler" dev -c wrangler.beta.toml \
  --ip 127.0.0.1 --port "$port" --inspector-port $((port + 1)) --persist-to "$work/state" > "$work/relay.log" 2>&1) &
relay=$!
# zero-beta leads a process group of its own: stopped by the PID the loop kept, once the loop is gone.
trap 'kill -TERM -- -$relay ${served:+-$served} 2>/dev/null; sleep 0.5; [ -f "$work/zero-beta.pid" ] && kill $(cat "$work/zero-beta.pid") 2>/dev/null' EXIT
for _ in $(seq 1 90); do grep -q "Ready on" "$work/relay.log" && break; sleep 1; done
grep -q "Ready on" "$work/relay.log" || { cat "$work/relay.log" >&2; exit 1; }
# zero-beta started again whenever it stops, as its LaunchAgent does (the checks stop it to drop the relay's links).
(HOME="$work" PIDS="$work/zero-beta.pid" exec perl -e 'setpgrp(0,0); exec @ARGV or die' \
  sh -c 'while :; do "$@" & echo $! > "$PIDS"; wait $!; sleep 0.5; done' sh "$beta" serve \
  --fake-agent --port $((port + 2)) --web "$web" --home "$work/zerod" --socket "$work/zerod.sock" \
  --cli-socket "$work/zero.sock" --code-file "$work/code" --relay "ws://127.0.0.1:$port" >> "$work/zero-beta.log" 2>&1) &
served=$!
for _ in $(seq 1 60); do grep -q "zero://pair" "$work/zero-beta.log" && break; sleep 0.5; done
grep -q "zero://pair" "$work/zero-beta.log" || { cat "$work/zero-beta.log" >&2; exit 1; }
ZERO_URL=$(grep -o 'http://zero.localhost:[0-9]*' "$work/zero-beta.log" | head -1) \
  ZERO_SOCKET="$work/zerod.sock" ZERO_LOG="$work/zero-beta.log" ZERO_PAIR_LINK=$(grep -o 'zero://pair?[^ ]*' "$work/zero-beta.log" | head -1) \
  bunx playwright test --project relay --output "$work/results"
