#!/bin/sh
# Runs cargo for this worktree on a Linux build box, so the Mac stays free: no cargo lock, no background QoS, and
# any number of worktrees at once. The worktree's files (tracked, and untracked but not ignored) are copied to
# $ZERO_REMOTE_DIR/<worktree>/src, built in a target folder of its own that is kept between runs (incremental), and
# cargo's output and exit code come back.
#
#   sh scripts/test-remote.sh test -p zerod -- health::
#   sh scripts/test-remote.sh clippy -p zerod --all-targets --features standalone -- -D warnings
#   sh scripts/test-remote.sh all      fmt, then Clippy and the suite with and without the standalone, as CI has them
#
# Tests gated to macOS (askpass::, seatbelt::, and the `cfg(target_os = "macos")` ones in shared_signins::, images::,
# device_ops::, zero_browser::, scripts::) don't run there: run the ones a change touches on the Mac, under the lock.
#
#   ZERO_REMOTE        the ssh host (compute)
#   ZERO_REMOTE_DIR    where worktrees go on it (/data/build/wt); one not used for 7 days is removed
#   ZERO_REMOTE_SLOTS  how many runs build there at once (3); the others wait their turn
set -eu
host=${ZERO_REMOTE:-compute}
base=${ZERO_REMOTE_DIR:-/data/build/wt}
slots=${ZERO_REMOTE_SLOTS:-3}
[ $# -gt 0 ] || { sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }

root=$(git rev-parse --show-toplevel)
dir=$base/$(basename "$root")-$(printf '%s' "$root" | shasum | cut -c1-8)
cd "$root"
# One connection for the run's ssh and rsync calls, kept a minute for the next run.
ssh="ssh -o BatchMode=yes -o ControlMaster=auto -o ControlPath=$HOME/.ssh/zero-remote-%C -o ControlPersist=60"

# The files to send, without the ones deleted here but still in the index.
list=$(mktemp)
trap 'rm -f "$list"' EXIT
git ls-files -z --cached --others --exclude-standard |
  xargs -0 sh -c 'for f; do [ -e "$f" ] || [ -L "$f" ] && printf "%s\0" "$f"; done' sh >"$list"

$ssh "$host" "mkdir -p '$dir/src' && touch '$dir'"
# -a keeps the files' times, which is what Cargo compares: an unchanged file is neither sent nor rebuilt.
rsync -a -e "$ssh" --from0 --files-from="$list" . "$host:$dir/src/"
rsync -a -e "$ssh" "$list" "$host:$dir/files"

# Each argument quoted for the remote shell.
args=
for a in "$@"; do
  args="$args '$(printf '%s' "$a" | sed "s/'/'\\\\''/g")'"
done

$ssh "$host" "bash -s -- $args" <<EOF
set -u
cd '$dir/src'
# A file deleted here goes there too.
export LC_ALL=C
comm -23 <(find . -type f -o -type l | sed 's|^\./||' | sort) <(tr '\0' '\n' <../files | sort) | while IFS= read -r f; do rm -f "\$f"; done
# A worktree's folder not used for 7 days goes; only this script's, which hold its list of files.
for old in \$(find '$base' -mindepth 1 -maxdepth 1 -type d -mtime +7); do [ -f "\$old/files" ] && rm -rf "\$old"; done
export PATH=\$HOME/.cargo/bin:\$PATH CARGO_TARGET_DIR='$dir/target'
ulimit -n 10240
# A slot of $slots: each run builds at full speed, and more at once would run the box out of memory.
while :; do
  for i in \$(seq $slots); do
    exec 9>'$base/.slot'\$i
    flock -n 9 && break 2
  done
  sleep 2
done
# Each cargo at most an hour: a test that hangs ends with its run, not 24 hours on (2026-12-23, its ssh long gone), and
# timeout's signal reaches the test programs and what they started, in its group.
limited() { timeout --kill-after=60 60m cargo "\$@"; }
if [ "\$*" = all ]; then
  limited fmt --all --check &&
    limited clippy -p zerod --all-targets -- -D warnings &&
    limited clippy -p zerod --all-targets --features standalone -- -D warnings &&
    limited test -p zerod &&
    limited test -p zerod --features standalone
else
  limited "\$@"
# stdin: bash reads this script from it, and a test that reads stdin mustn't take it. 9: the slot, which a process a
# test leaves running mustn't keep.
fi </dev/null 9>&-
EOF
