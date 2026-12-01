#!/bin/sh
# The join checks (join.spec.ts): a signed-in browser joins a machine of its account, by the Secret Key and by a
# member's approval, all of it real. wrangler dev of apps/relay and zero-beta on it (as relay.sh), and the console's
# build under its CSP with the account server beside it (as account.sh), the local relay allowed in its CSP.
# ZERO_BETA: the zero-beta to run; CONSOLE_OUT: a console build with the Noise wasm in it (apps/console/build.sh), made
# here when missing. Its own folder (JOIN_WORK) and ports (JOIN_PORT, 48831: the relay, its inspector, zero-beta's page,
# the account server, the console); never the user's zero-beta. WRANGLER: as relay.sh.
set -e
cd "$(dirname "$0")/.."
beta=${ZERO_BETA:?the zero-beta to run}
work=${JOIN_WORK:-${TMPDIR:-/tmp}/zero-web-join} port=${JOIN_PORT:-48831}
out="${CONSOLE_OUT:-$work/console}"
api=$((port + 3)) console=$((port + 4))
for p in "$port" $((port + 1)) $((port + 2)) "$api" "$console"; do
  if lsof -ti tcp:"$p" -sTCP:LISTEN > /dev/null; then echo "Port $p is in use: set JOIN_PORT" >&2; exit 1; fi
done
wrangler=${WRANGLER:-$(ls -t "$HOME"/.npm/_npx/*/node_modules/.bin/wrangler 2>/dev/null | head -1)}
[ -x "$wrangler" ] || { echo "No wrangler: set WRANGLER" >&2; exit 1; }
[ -d "$out" ] || sh ../apps/console/build.sh "$out"
rm -rf "$work/zerod" "$work/state" "$work/d1" "$work/results" && mkdir -p "$work"
(cd ../apps/relay && WRANGLER_SEND_METRICS=false WRANGLER_LOG_PATH="$work/logs" XDG_CONFIG_HOME="$work/config" \
  exec perl -e 'setpgrp(0,0); exec @ARGV or die' "$wrangler" dev -c wrangler.beta.toml \
  --ip 127.0.0.1 --port "$port" --inspector-port $((port + 1)) --persist-to "$work/state" > "$work/relay.log" 2>&1) &
relay=$!
(cd ../apps/account && npx wrangler d1 migrations apply zero-account-local --local --persist-to "$work/d1" > /dev/null)
secret=$(openssl rand -hex 32)
(cd ../apps/account && WRANGLER_SEND_METRICS=false exec perl -e 'setpgrp(0,0); exec @ARGV or die' npx wrangler dev --port "$api" --ip 127.0.0.1 \
  --inspector-port 0 --local-upstream "localhost:$console" --persist-to "$work/d1" --assets "$out" --var "ORIGIN:http://localhost:$console" \
  --var RP_ID:localhost --var "BETTER_AUTH_SECRET:$secret" --var MAIL:record > "$work/account.log" 2>&1) &
account=$!
RELAY_URL="ws://127.0.0.1:$port" ACCOUNT_URL="http://127.0.0.1:$api" MOCK_PORT=1 bun e2e/console.ts "$out" "$console" > "$work/console.log" 2>&1 &
served=$!
trap 'kill -TERM -- -$relay -$account ${beta_pid:+-$beta_pid} 2>/dev/null; kill $served 2>/dev/null; sleep 0.5; [ -f "$work/zero-beta.pid" ] && kill $(cat "$work/zero-beta.pid") 2>/dev/null; true' EXIT
for _ in $(seq 1 90); do grep -q "Ready on" "$work/relay.log" && break; sleep 1; done
grep -q "Ready on" "$work/relay.log" || { cat "$work/relay.log" >&2; exit 1; }
(HOME="$work" exec perl -e 'setpgrp(0,0); exec @ARGV or die' sh -c '"$@" & echo $! > "$0/zero-beta.pid"; wait' "$work" "$beta" serve \
  --fake-agent --port $((port + 2)) --web "$out" --home "$work/zerod" --socket "$work/zerod.sock" \
  --cli-socket "$work/zero.sock" --code-file "$work/code" --relay "ws://127.0.0.1:$port" > "$work/zero-beta.log" 2>&1) &
beta_pid=$!
for _ in $(seq 1 60); do grep -q "zero://pair" "$work/zero-beta.log" && break; sleep 0.5; done
grep -q "zero://pair" "$work/zero-beta.log" || { cat "$work/zero-beta.log" >&2; exit 1; }
for _ in $(seq 60); do curl -sf "http://127.0.0.1:$api/api/auth/ok" > /dev/null && break; sleep 0.5; done
ZERO_URL="http://localhost:$console" ZERO_SOCKET="$work/zerod.sock" ZERO_PAIR_LINK=$(grep -o 'zero://pair?[^ ]*' "$work/zero-beta.log" | head -1) \
  SHOTS="${SHOTS:-$work/shots}" bunx playwright test --project join --output "$work/results" "$@"
