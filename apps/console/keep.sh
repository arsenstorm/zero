#!/bin/sh
# Keeps the hashed files of the builds before in a new build, so a page still open from one of them finds the
# files it asks for after a deploy (Cloudflare serves only the newest version's files). The store holds each
# build's list of files (builds/<seconds>-<commit>) and the files themselves; a build is kept while it is one of
# the newest $BUILDS and younger than $DAYS days, and a file while a kept build names it.
#   sh apps/console/keep.sh STORE DIST COMMIT   (DIST: the new build, whose assets/ gains the kept files)
# NOW (seconds) stands in for the clock in keep.test.sh.
set -eu
store=$1 dist=$2 commit=$3
now=${NOW:-$(date +%s)}
builds=${BUILDS:-40} days=${DAYS:-7}
mkdir -p "$store/builds" "$store/files"

# This build: its list (one per commit, the newest run's), its files.
rm -f "$store/builds/"*"-$commit"
ls "$dist/assets" >"$store/builds/$now-$commit"
cp -R "$dist/assets/." "$store/files/"

# Newest first; past the count or the age, a build is forgotten. This one is the first, so it always stays.
kept=0
for list in $(ls "$store/builds" | sort -rn); do
  kept=$((kept + 1))
  if [ "$kept" -gt "$builds" ] || [ $((now - ${list%%-*})) -gt $((days * 86400)) ]; then
    rm "$store/builds/$list"
  fi
done
cat "$store/builds/"* | sort -u >"$store/named"
for file in "$store/files"/*; do
  grep -qxF "${file##*/}" "$store/named" || rm -r "$file"
done
rm "$store/named"

new=$(ls "$dist/assets" | wc -l)
cp -R "$store/files/." "$dist/assets/"
echo "kept: $(($(ls "$dist/assets" | wc -l) - new)) files of $(($(ls "$store/builds" | wc -l) - 1)) builds before; assets now $(du -sk "$dist/assets" | cut -f1) KB in $(ls "$dist/assets" | wc -l | tr -d ' ') files"
