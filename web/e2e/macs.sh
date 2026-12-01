#!/bin/sh
# Two zero-betas linked as Macs from their pages (macs.spec.ts): wrangler dev of apps/relay on this machine, and zero-beta
# A and B on it, each with its own HOME, home, sockets, code file and port. ZERO_BETA: the zero-beta to run; ZERO_WEB: a
# built page with the Noise wasm in it (web/noise/build.sh before the page). Its own folder (MACS_WORK) and ports
# (MACS_PORT, 48741: the relay, its inspector, then A's page and B's); never the user's zero-beta. WRANGLER: as relay.sh.
set -e
cd "$(dirname "$0")/.."
beta=${ZERO_BETA:?the zero-beta to run} web=${ZERO_WEB:?a built page, as web/dist}
work=${MACS_WORK:-${TMPDIR:-/tmp}/zero-web-macs} port=${MACS_PORT:-48741}
for p in "$port" $((port + 1)) $((port + 2)) $((port + 3)); do
  if lsof -ti tcp:"$p" -sTCP:LISTEN > /dev/null; then echo "Port $p is in use: set MACS_PORT" >&2; exit 1; fi
done
wrangler=${WRANGLER:-$(ls -t "$HOME"/.npm/_npx/*/node_modules/.bin/wrangler 2>/dev/null | head -1)}
[ -x "$wrangler" ] || { echo "No wrangler: set WRANGLER" >&2; exit 1; }
rm -rf "$work" && mkdir -p "$work/a" "$work/b"
(cd ../apps/relay && WRANGLER_SEND_METRICS=false WRANGLER_LOG_PATH="$work/logs" XDG_CONFIG_HOME="$work/config" \
  exec perl -e 'setpgrp(0,0); exec @ARGV or die' "$wrangler" dev -c wrangler.beta.toml \
  --ip 127.0.0.1 --port "$port" --inspector-port $((port + 1)) --persist-to "$work/state" > "$work/relay.log" 2>&1) &
relay=$!
trap 'kill -TERM -- -$relay ${a:+-$a} ${b:+-$b} 2>/dev/null; sleep 0.5; for s in a b; do [ -f "$work/$s/pid" ] && kill $(cat "$work/$s/pid") 2>/dev/null; done; true' EXIT
for _ in $(seq 1 90); do grep -q "Ready on" "$work/relay.log" && break; sleep 1; done
grep -q "Ready on" "$work/relay.log" || { cat "$work/relay.log" >&2; exit 1; }
# Each started again whenever it stops, as its LaunchAgent does, unless its `hold` file is there: the checks stop B and
# hold it down to see it away.
serve() {
  (HOME="$work/$1" DIR="$work/$1" exec perl -e 'setpgrp(0,0); exec @ARGV or die' \
    sh -c 'while :; do if [ -f "$DIR/hold" ]; then sleep 0.3; continue; fi; "$@" & echo $! > "$DIR/pid"; wait $!; sleep 0.5; done' sh \
    "$beta" serve --fake-agent --port "$2" --web "$web" --home "$work/$1/zerod" --socket "$work/$1/zerod.sock" \
    --cli-socket "$work/$1/zero.sock" --code-file "$work/$1/code" --relay "ws://127.0.0.1:$port" >> "$work/$1/log" 2>&1) &
}
serve a $((port + 2)); a=$!
serve b $((port + 3)); b=$!
for s in a b; do
  for _ in $(seq 1 60); do [ -s "$work/$s/code" ] && grep -q "zero://pair" "$work/$s/log" && break; sleep 0.5; done
  [ -s "$work/$s/code" ] || { cat "$work/$s/log" >&2; exit 1; }
done
ZERO_URL="http://zero.localhost:$((port + 2))" MAC_A="http://127.0.0.1:$((port + 2))" MAC_B="http://127.0.0.1:$((port + 3))" MACS_WORK="$work" \
  MAC_A_PAIR_LINK=$(grep -o 'zero://pair?[^ ]*' "$work/a/log" | head -1) MAC_NAME=$(scutil --get ComputerName) \
  bunx playwright test --project macs --output "$work/results"
