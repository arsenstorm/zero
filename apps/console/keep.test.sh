#!/bin/sh
# keep.sh's check: sh apps/console/keep.test.sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
day=86400
# A build of two files: one every build has, one of its own.
build() { rm -rf "$work/dist" && mkdir -p "$work/dist/assets" && echo same >"$work/dist/assets/same.js" && echo "$1" >"$work/dist/assets/own-$1.js"; }
deploy() { build "$1" && BUILDS=5 NOW=$2 sh "$here/keep.sh" "$work/store" "$work/dist" "$1" >/dev/null; }
has() { [ -f "$work/dist/assets/$1" ] || { echo "keep.test.sh: $2: $1 is missing"; exit 1; }; }
hasnt() { [ ! -e "$work/dist/assets/$1" ] || { echo "keep.test.sh: $2: $1 is still there"; exit 1; }; }

deploy a 1000
has own-a.js "the first build"
deploy b 2000
has own-a.js "the build before is kept" && has own-b.js "the new build" && has same.js "a shared file"
[ "$(cat "$work/dist/assets/same.js")" = same ] || { echo "keep.test.sh: a file was changed"; exit 1; }

# Past five builds, the oldest goes.
for n in c d e f; do deploy $n $((3000 + $(printf '%d' "'$n"))); done
hasnt own-a.js "the sixth build back" && has own-b.js "the fifth build back" && has own-f.js "the new build"

# Past seven days, a build goes whatever the count; the new one never does.
deploy g $((3000 + 8 * day))
hasnt own-f.js "a build of eight days ago" && has own-g.js "the new build" && has same.js "a file the new build names"

# The same commit deployed again is one build, not two.
deploy g $((4000 + 8 * day))
[ "$(ls "$work/store/builds" | wc -l)" -eq 1 ] || { echo "keep.test.sh: a commit deployed twice is listed twice"; exit 1; }
echo "keep.sh: ok"
