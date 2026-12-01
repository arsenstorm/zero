#!/bin/sh
# The Zero account checks (account.spec.ts): the console's build, under its CSP, with the real account server beside
# it (apps/account under `wrangler dev`, a fresh local D1 each run) at /api, and the mock as the paired Mac. Passkeys
# come from Chromium's virtual authenticator. Nothing reaches local.console.withzero.dev: no rows are left there.
# Ports: MOCK_PORT (5494), CONSOLE_PORT (5495), ACCOUNT_PORT (5496).
set -e
cd "$(dirname "$0")/.."
out="${CONSOLE_OUT:-${TMPDIR:-/tmp}/zero-web-account-dist}"
state="${TMPDIR:-/tmp}/zero-web-account-d1"
mock="${MOCK_PORT:-5494}" port="${CONSOLE_PORT:-5495}" api="${ACCOUNT_PORT:-5496}"
# A port in use (another run, on IPv4 or IPv6) would serve its own build to "localhost" and mix the two runs.
for p in "$mock" "$port" "$api"; do
  if lsof -ti tcp:"$p" -sTCP:LISTEN > /dev/null; then echo "Port $p is in use: set MOCK_PORT, CONSOLE_PORT and ACCOUNT_PORT." >&2; exit 1; fi
done
[ -n "$SKIP_BUILD" ] && [ -d "$out" ] || sh ../apps/console/build.sh "$out"
rm -rf "$state"
account=../apps/account
(cd $account && npx wrangler d1 migrations apply zero-account-local --local --persist-to "$state" > /dev/null)
# A secret for this run only, never a real one: the server refuses to start on the public default.
secret=$(openssl rand -hex 32)
# wrangler dev rewrites Host and Origin to its upstream (the route, else this): the page's own, as the Worker checks it.
(cd $account && exec npx wrangler dev --port "$api" --ip 127.0.0.1 --inspector-port 0 --local-upstream "localhost:$port" --persist-to "$state" --assets "$out" \
  --var "ORIGIN:http://localhost:$port" --var RP_ID:localhost --var "BETTER_AUTH_SECRET:$secret" --var MAIL:record > "$state.log" 2>&1) & api_pid=$!
MOCK_PORT=$mock bun mock/server.ts > /dev/null & mock_pid=$!
MOCK_PORT=$mock ACCOUNT_URL="http://127.0.0.1:$api" bun e2e/console.ts "$out" "$port" > /dev/null & console_pid=$!
trap 'kill $mock_pid $console_pid $api_pid 2>/dev/null; kill $(lsof -ti tcp:"$api" -sTCP:LISTEN) 2>/dev/null; true' EXIT
for _ in $(seq 60); do curl -sf "http://127.0.0.1:$api/api/auth/ok" > /dev/null && break; sleep 0.5; done
ZERO_URL="http://localhost:$port" MOCK_PORT=$mock bunx playwright test --project account ${PW_OUTPUT:+--output "$PW_OUTPUT"} "$@"
