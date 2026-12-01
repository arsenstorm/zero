#!/bin/sh
# The Files checks (files.spec.ts) on the console's build under its CSP, not on Vite: builds the console into a folder
# of its own (never apps/console/dist), serves it with its _headers beside the mock, and runs the light project there.
# Any CSP violation fails a check. Ports: MOCK_PORT (5294), CONSOLE_PORT (5295).
set -e
cd "$(dirname "$0")/.."
# Not under test-results: Playwright empties that folder as it starts.
out="${CONSOLE_OUT:-${TMPDIR:-/tmp}/zero-web-console-dist}"
mock="${MOCK_PORT:-5294}" port="${CONSOLE_PORT:-5295}"
sh ../apps/console/build.sh "$out"
MOCK_PORT=$mock bun mock/server.ts > /dev/null & mock_pid=$!
MOCK_PORT=$mock bun e2e/console.ts "$out" "$port" > /dev/null & console_pid=$!
trap 'kill $mock_pid $console_pid' EXIT
sleep 1
ZERO_URL="http://127.0.0.1:$port" MOCK_PORT=$mock bunx playwright test --project files --output "${PW_OUTPUT:-${TMPDIR:-/tmp}/zero-web-console-results}"
