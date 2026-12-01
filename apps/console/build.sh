#!/bin/sh
# The console's static build into web/dist: the Noise wasm, the UI, then static.mjs. Deploys nothing.
set -e
root=$(cd "$(dirname "$0")/../.." && pwd)
sh "$root/web/noise/build.sh"
(cd "$root/web" && bun run build)
node "$root/apps/console/static.mjs" "$root/web/dist"
