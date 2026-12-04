#!/bin/sh
# Carries tasks, follows or workspaces from the retired Zero (~/.zero-old) into this one (~/.zero), from a run card:
#
#   sh scripts/carry.sh --workspaces --task ID            the dry run: counts, nothing stopped, nothing written
#   sh scripts/carry.sh --workspaces --task ID --apply    stops zerod, copies, starts zerod again
#   sh scripts/carry.sh --list                            the retired Zero's live tasks, to name one
#
# The arguments are scripts/copy-to-beta.py's (--task, --workspaces, --follows). With --apply it stops every running
# turn: zerod is stopped for the copy (launchctl bootout), and its LaunchAgent is loaded again whatever became of the
# copy. That part runs in a session of its own, since the run that started it is zerod's and ends with it; what it did
# is in the log, /tmp/zero-carry.log (counts and ids only).
set -u
here=$(cd "$(dirname "$0")" && pwd)
from=${ZERO_CARRY_FROM:-$HOME/.zero-old}
to=${ZERO_CARRY_TO:-$HOME/.zero}
log=${ZERO_CARRY_LOG:-/tmp/zero-carry.log}
launchctl=${ZERO_CARRY_LAUNCHCTL:-/bin/launchctl}
label=dev.withzero.zerod
domain=gui/$(id -u)
plist=${ZERO_CARRY_PLIST:-$HOME/Library/LaunchAgents/$label.plist}
copy() { /usr/bin/python3 "$here/copy-to-beta.py" --from "$from" --to "$to" "$@"; }

applying=
detached=
carries=
lists=
for argument in "$@"; do
  case $argument in
    --apply) applying=1 ;;
    --detached) detached=1 ;;
    --task | --workspaces | --follows) carries=1 ;;
    --list) lists=1 ;;
  esac
done
step=${ZERO_CARRY_STEP:-2}

if [ -z "$applying" ]; then
  copy "$@" || exit $?
  [ -n "$lists" ] && exit 0
  echo "carry: a dry run. With --apply this stops zerod, and with it EVERY running turn, copies, and starts zerod again."
  echo "carry: its log is $log. If zerod isn't back a minute after --apply: $launchctl bootstrap $domain $plist"
  exit 0
fi

[ -n "$carries" ] && [ -z "$lists" ] || { echo "carry: --apply with nothing to carry (--task ID, --workspaces, --follows): nothing was stopped"; exit 1; }

if [ -z "$detached" ]; then
  # Refused before anything stops: no LaunchAgent to start again, or a copy that would fail anyway.
  [ -f "$plist" ] || { echo "carry: no $plist: zerod isn't a LaunchAgent here, nothing was stopped"; exit 1; }
  dry=
  for argument in "$@"; do [ "$argument" = --apply ] || dry="$dry $(printf '%s' "$argument" | sed "s/'/'\\\\''/g; s/^/'/; s/\$/'/")"; done
  eval "copy $dry" >/dev/null || { echo "carry: the dry run failed, nothing was stopped:"; eval "copy $dry"; exit 1; }
  : >"$log"
  # A session of its own: nothing of zerod's process group or terminal reaches it when zerod goes.
  ZERO_CARRY_FROM=$from ZERO_CARRY_TO=$to ZERO_CARRY_LOG=$log ZERO_CARRY_LAUNCHCTL=$launchctl ZERO_CARRY_PLIST=$plist \
    nohup /usr/bin/python3 -c 'import os, sys; os.setsid(); os.execv("/bin/sh", ["sh"] + sys.argv[1:])' "$0" "$@" --detached \
    </dev/null >>"$log" 2>&1 &
  echo "carry: started. In 3 seconds zerod stops (every running turn with it), the copy is made, and zerod starts again."
  echo "carry: what it did: cat $log"
  echo "carry: if zerod isn't back in a minute: $launchctl bootstrap $domain $plist"
  exit 0
fi

# Detached from here on. zerod is started again however this ends.
start() {
  trap - EXIT
  tries=0
  until "$launchctl" bootstrap "$domain" "$plist" 2>>"$log"; do
    # Loaded already (it never went, or something started it): as good as started.
    "$launchctl" print "$domain/$label" >/dev/null 2>&1 && break
    tries=$((tries + 1))
    [ "$tries" -ge 10 ] && { echo "carry: zerod did NOT start again. Run: $launchctl bootstrap $domain $plist"; exit 1; }
    sleep "$step"
  done
  echo "carry: zerod's LaunchAgent is loaded again ($(date '+%H:%M:%S'))"
}
trap start EXIT
trap 'exit 1' INT TERM HUP

echo "carry: $(date '+%Y-%m-%d %H:%M:%S') $*"
sleep "${ZERO_CARRY_WAIT:-3}"   # the run card that started this takes its last lines and ends first
"$launchctl" bootout "$domain/$label" 2>>"$log"
gone=0
while "$launchctl" print "$domain/$label" >/dev/null 2>&1; do
  gone=$((gone + 1))
  [ "$gone" -ge 30 ] && { echo "carry: zerod didn't stop in time: nothing copied"; exit 1; }
  sleep "$step"
done
arguments=
for argument in "$@"; do [ "$argument" = --detached ] || arguments="$arguments $(printf '%s' "$argument" | sed "s/'/'\\\\''/g; s/^/'/; s/\$/'/")"; done
# Its lock may outlive the bootout by a moment.
tries=0
until eval "copy $arguments"; do
  tries=$((tries + 1))
  [ "$tries" -ge 5 ] && { echo "carry: the copy FAILED (above); nothing more is tried"; exit 1; }
  sleep "$step"
done
echo "carry: the copy is made"
