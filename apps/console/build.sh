#!/bin/sh
# The console's static build, into apps/console/dist (never web/dist: zero-beta's build embeds that). The UI is built
# from a copy of web/ in a folder of its own (TanStack Start's prerender writes dist/ beside its sources), with
# Nucleo's icons from zero-private when it is beside this repo (else Lucide's are drawn), then static.mjs. Deploys nothing.
#   sh apps/console/build.sh [out]   (default apps/console/dist; web's console check builds into a folder of its own)
set -e
here=$(cd "$(dirname "$0")" && pwd)
out="${1:-$here/dist}"
root=$(cd "$here/../.." && pwd)
sh "$root/web/noise/build.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/apps/macos/Resources"
rsync -a --exclude node_modules --exclude dist --exclude noise/target --exclude test-results --exclude playwright-report "$root/web/" "$work/web/"
cp -R "$root/apps/macos/Resources/logo" "$work/apps/macos/Resources/"
ln -s "$root/web/node_modules" "$work/web/node_modules"
# Its own git root, so Tailwind reads web/.gitignore as it does in place.
git -C "$work" init -q
# The commit the page names as its build (ZeroAccount.tsx), marked when the tree had changes not in it.
build="$(git -C "$root" rev-parse --short HEAD)$(git -C "$root" diff --quiet HEAD -- web || echo "-modified")"
(cd "$work/web" && VITE_ZERO_BUILD="$build" ZERO_PRIVATE="${ZERO_PRIVATE:-$root/../zero-private/icons/macos}" bun run build)
rm -rf "$out"
cp -R "$work/web/dist" "$out"
node "$here/static.mjs" "$out"
