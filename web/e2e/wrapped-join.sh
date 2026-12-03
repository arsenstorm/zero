#!/bin/sh
# The join and the later re-link with the key kept wrapped, against a real zero-beta and relay, in bun (no browser):
# wrapped-join.check.ts. Its IndexedDB gives a plain X25519 key back as null, as WebKit does today, so the page wraps
# its key on its own (remote-link.ts keepsPlain); no switch forces it. wrangler dev of apps/relay and zero-beta on it,
# in their own folder (WRAP_WORK) and ports (WRAP_PORT, 48841: the relay, its inspector, zero-beta's page); never the
# user's zero-beta. ZERO_BETA: the zero-beta to run; WRANGLER: as relay.sh.
set -e
cd "$(dirname "$0")/.."
beta=${ZERO_BETA:?the zero-beta to run}
work=${WRAP_WORK:-${TMPDIR:-/tmp}/zero-web-wrap} port=${WRAP_PORT:-48841}
for p in "$port" $((port + 1)) $((port + 2)); do
  if lsof -ti tcp:"$p" -sTCP:LISTEN > /dev/null; then echo "Port $p is in use: set WRAP_PORT" >&2; exit 1; fi
done
wrangler=${WRANGLER:-$(ls -t "$HOME"/.npm/_npx/*/node_modules/.bin/wrangler 2>/dev/null | head -1)}
[ -x "$wrangler" ] || { echo "No wrangler: set WRANGLER" >&2; exit 1; }
rm -rf "$work/zerod" "$work/state" && mkdir -p "$work/web"
(cd ../apps/relay && WRANGLER_SEND_METRICS=false WRANGLER_LOG_PATH="$work/logs" XDG_CONFIG_HOME="$work/config" \
  exec perl -e 'setpgrp(0,0); exec @ARGV or die' "$wrangler" dev -c wrangler.beta.toml \
  --ip 127.0.0.1 --port "$port" --inspector-port $((port + 1)) --persist-to "$work/state" > "$work/relay.log" 2>&1) &
relay=$!
trap 'kill -TERM -- -$relay ${beta_pid:+-$beta_pid} 2>/dev/null; sleep 0.5; [ -f "$work/zero-beta.pid" ] && kill $(cat "$work/zero-beta.pid") 2>/dev/null; true' EXIT
for _ in $(seq 1 90); do grep -q "Ready on" "$work/relay.log" && break; sleep 1; done
grep -q "Ready on" "$work/relay.log" || { cat "$work/relay.log" >&2; exit 1; }
(HOME="$work" exec perl -e 'setpgrp(0,0); exec @ARGV or die' sh -c '"$@" & echo $! > "$0/zero-beta.pid"; wait' "$work" "$beta" serve \
  --fake-agent --port $((port + 2)) --web "$work/web" --home "$work/zerod" --socket "$work/zerod.sock" \
  --cli-socket "$work/zero.sock" --code-file "$work/code" --relay "ws://127.0.0.1:$port" > "$work/zero-beta.log" 2>&1) &
beta_pid=$!
for _ in $(seq 1 60); do [ -s "$work/code" ] && grep -q "zero://pair" "$work/zero-beta.log" && break; sleep 0.5; done
[ -s "$work/code" ] || { cat "$work/zero-beta.log" >&2; exit 1; }
ZERO_PAGE="http://127.0.0.1:$((port + 2))" ZERO_CODE="$(cat "$work/code")" bun test ./e2e/wrapped-join.check.ts "$@"
