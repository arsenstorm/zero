#!/bin/sh
# Publishes a built web UI to the installed zero-beta, with no build of zero-beta and no restart.
#
#   sh scripts/publish-beta-web.sh DIR    DIR is a built web/dist (`cd web && bun run build`)
#
# zero-beta serves the files in <share>/web (~/.local/share/zero-beta/web, beside its binary) while that folder has an
# index.html, reading it afresh on each request; else the page built into it. So the assets go first and index.html
# last, by a rename: a page loading meanwhile gets the old index (its assets are still there) or the new one, never half.
# The assets of the two publishes before are kept, for pages still open on them; older ones are pruned.
# install-beta.sh removes the folder, so an older page never shadows a newer build's own.
# For a test: SHARE overrides where it writes.
set -eu

from=${1:?usage: sh scripts/publish-beta-web.sh DIR}
share=${SHARE:-$HOME/.local/share/zero-beta}
web="$share/web"
[ -f "$from/index.html" ] || { echo "publish-beta-web.sh: $from has no index.html: build it first (cd web && bun run build)" >&2; exit 1; }

# What each publish's page needs, newest last: dot files, which zero-beta never serves.
kept="$web/.publishes"
mkdir -p "$web/assets" "$kept"
last=$(ls -1 "$kept" | sort -n | tail -n 1)
stamp=$((${last:-0} + 1))
(cd "$from" && find . -type f ! -name index.html | sed 's|^\./||') >"$kept/$stamp"

# Assets first, then the rest, each through a temporary name; index.html last.
put() {
  mkdir -p "$(dirname "$web/$1")"
  cp "$from/$1" "$web/$1.new"
  mv -f "$web/$1.new" "$web/$1"
}
grep '^assets/' "$kept/$stamp" | while IFS= read -r file; do put "$file"; done
grep -v '^assets/' "$kept/$stamp" | while IFS= read -r file; do put "$file"; done
cp "$from/index.html" "$web/.index.html.new"
mv -f "$web/.index.html.new" "$web/index.html"

# This publish and the two before keep their assets.
ls -1 "$kept" | sort -rn | tail -n +4 | while IFS= read -r old; do rm -f "$kept/$old"; done
(cd "$kept" && cat ./*) | sort -u >"$web/.keep"
(cd "$web" && find assets -type f) | grep -vxF -f "$web/.keep" | while IFS= read -r stale; do rm -f "$web/$stale"; done
rm -f "$web/.keep"

page=$(grep -o 'assets/[^"]*\.js' "$web/index.html" | head -n 1)
echo "Published $from to $web: its page loads ${page:-no script}"
