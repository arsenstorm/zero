#!/bin/sh
# The cut: zero-beta becomes Zero. The retired Zero (the Mac app and its zerod) is stopped for good and set aside,
# zero-beta's folder becomes ~/.zero, and its programs are installed under Zero's names: `zerod` and `zero` in
# ~/.local/share/zero, linked from ~/.local/bin, started by the LaunchAgent dev.withzero.zerod. Nothing is deleted: the
# retired Zero's folder becomes ~/.zero-old, with its app in it as Zero.app.archived (no app any more, so nothing
# opens it). A zerod of the retired app started on the new ~/.zero would take its data, so every way it starts is
# closed first, and looked at twice.
#
#   sh scripts/switch-to-beta.sh [--from DIR] [--lead ID]...            dry run: what it found, what it would do
#   sh scripts/switch-to-beta.sh --apply [--from DIR] [--lead ID]...    the cut
#   sh scripts/switch-to-beta.sh --back                                 everything back as before the cut
#   sh scripts/switch-to-beta.sh --back --dry-run                       what --back would do
#
# --from: the builds to install (`make standalone`'s build-beta, the default, or a folder install-zerod.sh takes).
# --lead: a live lead of the retired Zero to carry into the new one with its history (copy-to-beta.py), beside the
# pads, Later, loops and the git signing key. Refuses while either Zero has a turn running.
# For a test: BIN, SHARE, OLD_SHARE, PLUGINS, BETA, WORK, OLD, AGENTS, APP, HOSTS, PORT, RELAY, LAUNCHCTL, OSASCRIPT,
# OPEN, LSREGISTER, PS, KILL, CURL, CLAUDE and WAIT override where it reads and writes, what it runs and how long it waits.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
bin=${BIN:-$HOME/.local/bin}
share=${SHARE:-$HOME/.local/share/zero}
old_share=${OLD_SHARE:-$HOME/.local/share/zero-beta}
plugins=${PLUGINS:-$HOME/.claude/plugins}
beta=${BETA:-$HOME/.zero-beta}
work=${WORK:-$HOME/.zero}
old=${OLD:-$HOME/.zero-old}
agents=${AGENTS:-$HOME/Library/LaunchAgents}
app=${APP:-/Applications/Zero.app}
# The browsers' native messaging hosts: the retired Zero's manifest in each starts its zerod when its extension asks.
hosts=${HOSTS:-$HOME/Library/Application Support/Google/Chrome/NativeMessagingHosts:$HOME/Library/Application Support/Mozilla/NativeMessagingHosts}
port=${PORT:-47300}
relay=${RELAY:-wss://relay.withzero.dev}
launchctl=${LAUNCHCTL:-launchctl}
osascript=${OSASCRIPT:-osascript}
open=${OPEN:-open}
lsregister=${LSREGISTER:-/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister}
ps=${PS:-ps}
curl=${CURL:-curl}
claude=${CLAUDE:-claude}
kill=${KILL:-kill}
wait=${WAIT:-30}
# Between two looks at something that is stopping or starting; none under WAIT=0 (the tests).
pause() { [ "$wait" = 0 ] || sleep 2; }
switch="$share/switch"
record="$switch/record"
label=dev.withzero.zerod
beta_label=dev.withzero.beta
work_label=com.arsen.zero.zerod
domain="gui/$(id -u)"
archived="$old/Zero.app.archived"
# Where the app waits, no app any more, until the retired Zero's folder is $old: beside where it was.
staged="$app.archived"

fail() { echo "switch-to-beta.sh: $*" >&2; exit 1; }

mode=dry
from="$here/../build-beta"
leads=
while [ $# -gt 0 ]; do
  case $1 in
    --apply) mode=apply ;;
    --back) mode=back ;;
    --dry-run) [ $mode = back ] && mode=back-dry ;;
    --from) from=${2:?--from takes a folder}; shift ;;
    --lead) leads="$leads ${2:?--lead takes a task id}"; shift ;;
    *) echo "usage: sh scripts/switch-to-beta.sh [--apply] [--from DIR] [--lead ID]... | --back [--dry-run]" >&2; exit 2 ;;
  esac
  shift
done

# launchctl, the app and the process list are the account's, whatever HOME says: a rehearsal in a HOME of its own
# names stand-ins for all of them, or it would stop the real Zero.
if [ "$HOME" != "$(eval echo "~$(id -un)")" ]; then
  [ -n "${LAUNCHCTL:-}" ] && [ -n "${OSASCRIPT:-}" ] && [ -n "${OPEN:-}" ] && [ -n "${LSREGISTER:-}" ] && [ -n "${PS:-}" ] && [ -n "${KILL:-}" ] && [ -n "${APP:-}" ] ||
    fail "HOME isn't this account's own: name LAUNCHCTL, OSASCRIPT, OPEN, LSREGISTER, PS, KILL and APP too"
fi

# The Zero tools' servers in the zero@zero plugin as Claude Code installed it: one .mcp.json per version kept.
mcp_files() {
  for file in "$plugins"/cache/zero/zero/*/.mcp.json; do [ -f "$file" ] && echo "$file"; done
  return 0
}

# The retired Zero's native messaging manifests: the ones whose program is in the app. One a line (their folders
# have spaces in their names).
host_files() {
  old_ifs=$IFS
  IFS=:
  for folder in $hosts; do
    [ -f "$folder/dev.zero.browser.json" ] && grep -qF "$app/" "$folder/dev.zero.browser.json" && echo "$folder/dev.zero.browser.json"
  done
  IFS=$old_ifs
  return 0
}

# What runs from the app, one process a line (pid and command): any of them can start the retired zerod again.
from_app() {
  "$ps" -axo pid=,command= | awk -v a="$app/Contents/MacOS/" -v b="$archived/Contents/MacOS/" -v c="$staged/Contents/MacOS/" 'index($2, a) == 1 || index($2, b) == 1 || index($2, c) == 1' || true
}

# What started `pid`, for a process that shouldn't be there: its parent's command.
started_by() {
  parent=$("$ps" -o ppid= -p "$1" 2>/dev/null | tr -d ' ' || true)
  case $parent in '' | *[!0-9]*) return 0 ;; esac
  echo ", started by pid $parent: $("$ps" -o command= -p "$parent" 2>/dev/null | cut -c1-70 || true)"
}

# What each of them is and what to do about it, for the user to read: a count and a line per kind.
explain() {
  while read -r pid command; do
    case $command in
      *"/zerod mcp"*) echo "a Claude Code session's Zero tools, started before the cut: quit that Claude and start it again" ;;
      *"/zerod chrome-extension://"* | *"/zerod "*".json "*) echo "the old Zero browser extension's host: turn that extension off in the browser" ;;
      *"zero-beta answering"*) echo "zero-beta, still answering on its socket" ;;
      *"/zerod"*) echo "the retired Zero's zerod (pid $pid$(started_by "$pid"))" ;;
      *) echo "Zero.app or one of its programs (pid $pid$(started_by "$pid"))" ;;
    esac
  done | sort | uniq -c
}

# Whether the Zero on `socket` answers at all.
answers() {
  [ -S "$1" ] || return 1
  case $(printf '{"op":"list","id":1}\n' | nc -U -w 2 "$1" 2>/dev/null || true) in *'"ok":true'*) return 0 ;; esac
  return 1
}

# Refuses while a task in `folder` (a Zero's, named `name`) has a turn running: as its zerod lists its tasks, and,
# for a zerod that is down, as each live task's transcript has it (its last status line, unless it went offline after).
refuse_if_busy_in() {
  # Its zerod knows first, while it runs: a turn begun by a wake-up or a message isn't in a transcript yet.
  busy=$(printf '{"op":"list","id":1}\n' | nc -U -w 2 "$1/zerod.sock" 2>/dev/null | python3 -c '
import json, sys
try:
    tasks = json.loads(sys.stdin.readline()).get("result") or []
except ValueError:
    tasks = []
print(" ".join(t["id"] for t in tasks if isinstance(t, dict) and t.get("status") in ("working", "waiting", "starting")))' 2>/dev/null || true)
  [ -z "$busy" ] || fail "$2 has a turn running (task $busy): try again once its tasks are idle"
  for transcript in "$1"/zerod/sessions/*/transcript.jsonl; do
    [ -f "$transcript" ] || continue
    last=$(grep -a -e '"type":"status"}}$' -e '^{"offline":true}$' "$transcript" | tail -n 1)
    case $last in
      *'"status":"working"'* | *'"status":"waiting"'* | *'"status":"starting"'*)
        task=${transcript%/transcript.jsonl}
        fail "$2 has a turn running (task ${task##*/}): try again once its tasks are idle" ;;
    esac
  done
}

plist() {
  cat <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$label</string>
  <key>ProgramArguments</key><array>
    <string>$share/launch/zerod</string><string>serve</string><string>--port</string><string>$port</string>
    <string>--relay</string><string>$relay</string>
    <string>--code-file</string><string>$work/code</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>StandardOutPath</key><string>$work/zerod-serve.log</string>
  <key>StandardErrorPath</key><string>$work/zerod-serve.log</string>
</dict></plist>
EOF
}

# One line of the record for each thing done, as it is done, so --back undoes a cut that stopped midway:
#   moved FROM TO     FROM was renamed TO
#   kept NAME PATH    PATH's bytes before are in <switch>/NAME (a file), or its target (a link, NAME ends .link)
#   made - PATH       PATH didn't exist before
note() { printf '%s\t%s\t%s\n' "$1" "$2" "$3" >>"$record"; }
kept=0
keep() {
  kept=$((kept + 1))
  if [ -L "$1" ]; then
    readlink "$1" >"$switch/kept-$kept.link"
    note kept "kept-$kept.link" "$1"
  else
    cp -p "$1" "$switch/kept-$kept"
    note kept "kept-$kept" "$1"
  fi
}
move() {
  note moved "$1" "$2"
  mv "$1" "$2"
}
# A file or link the cut writes: what was there is kept, or it is noted as new.
writes() {
  if [ -e "$1" ] || [ -L "$1" ]; then keep "$1"; else note made - "$1"; fi
}

if [ $mode = back ] || [ $mode = back-dry ]; then
  [ -f "$record" ] || fail "nothing to put back: $record is missing"
  echo "Puts back, last change first:"
  sed '1!G;h;$!d' "$record" | while IFS='	' read -r kind a b; do
    case $kind in
      moved) echo "  $b: renamed back to $a" ;;
      kept) echo "  $b: as it was before the cut" ;;
      made) echo "  $b: removed (the cut made it)" ;;
    esac
  done
  echo "Before that it stops the new zerod ($label) and sets its folder aside as $work-cut-<time>: what Zero made since"
  echo "the cut (tasks, pads, follows, sign-ins) stays there and goes back into neither Zero."
  echo "After it: zero-beta's folder is the copy kept at the cut, byte for byte; $beta_label is loaded again; the retired"
  echo "Zero's app is registered for its links, its LaunchAgent enabled, and the app opened (it starts its zerod)."
  [ $mode = back-dry ] && exit 0
  refuse_if_busy_in "$work" "Zero"
  "$launchctl" bootout "$domain/$label" >/dev/null 2>&1 || true
  tries=0
  while answers "$work/zerod.sock" && [ -d "$old" ]; do
    tries=$((tries + 1))
    [ $tries -lt 30 ] || fail "the new zerod still answers on $work/zerod.sock: nothing put back"
    pause
  done
  # The new Zero's folder goes aside whole before the retired one's comes back under its name.
  if grep -q "^moved	$beta	$work\$" "$record"; then
    aside="$work-cut-$(date +%Y%m%d-%H%M%S)"
    mv "$work" "$aside"
    mv "$switch/home" "$beta"
    echo "The new Zero's folder is kept as $aside."
  elif [ -d "$switch/home" ]; then
    # The cut stopped before the rename: zero-beta's folder is still there, changed or not; the copy takes its place.
    aside="$beta-cut-$(date +%Y%m%d-%H%M%S)"
    mv "$beta" "$aside"
    mv "$switch/home" "$beta"
    echo "zero-beta's folder as the cut left it is kept as $aside."
  fi
  sed '1!G;h;$!d' "$record" >"$switch/undo"
  while IFS='	' read -r kind a b; do
    case $kind in
      moved) [ "$a" = "$beta" ] || mv "$b" "$a" ;;
      kept)
        case $a in
          *.link) ln -sfn "$(cat "$switch/$a")" "$b.back" && mv -f "$b.back" "$b" ;;
          # A plugin version Claude Code removed since the cut has nothing to put back.
          *) [ -d "$(dirname "$b")" ] || continue; cp -p "$switch/$a" "$b.back" && mv -f "$b.back" "$b" ;;
        esac ;;
      made) rm -f "$b" ;;
    esac
  done <"$switch/undo"
  # Byte for byte, before the record goes.
  while IFS='	' read -r kind a b; do
    case $kind in
      kept)
        case $a in
          *.link) [ "$(readlink "$b")" = "$(cat "$switch/$a")" ] || fail "$b isn't back: $switch is kept" ;;
          *) [ -d "$(dirname "$b")" ] || continue; cmp -s "$switch/$a" "$b" || fail "$b isn't back: $switch is kept" ;;
        esac ;;
    esac
  done <"$switch/undo"
  [ -f "$agents/$beta_label.plist" ] && { "$launchctl" bootstrap "$domain" "$agents/$beta_label.plist" || echo "Couldn't load $beta_label: launchctl bootstrap $domain $agents/$beta_label.plist"; }
  "$lsregister" -f "$app" >/dev/null 2>&1 || echo "Couldn't register $app for its links: opening it does that too."
  "$launchctl" enable "$domain/$work_label" || fail "couldn't enable $work_label: $switch is kept"
  # Still loaded (a cut that halted), launchd starts it, and the app finds it running. Booted out (a cut that was
  # made), launchd has nothing to start until the next login: the app starts a zerod of its own as it opens.
  if "$launchctl" kickstart "$domain/$work_label" >/dev/null 2>&1; then
    tries=0
    until answers "$work/zerod.sock"; do
      tries=$((tries + 1))
      [ $tries -lt 10 ] || break
      pause
    done
  else
    echo "The retired Zero's zerod runs under its app until the next login: launchd loads its LaunchAgent again then."
  fi
  "$open" "$app" || fail "couldn't open $app (it starts the retired Zero's zerod): $switch is kept"
  rm -rf "$switch"
  rmdir "$share/bin" "$share/launch" "$share" 2>/dev/null || true
  echo "Back as before the cut."
  exit 0
fi

[ -f "$record" ] && fail "already cut ($record): run --back first"
[ -e "$old" ] && fail "$old is there already: a cut was made here, or its name is taken"
[ -d "$work/zerod" ] || fail "$work isn't a Zero folder: nothing to retire"
[ -d "$beta/zerod" ] || fail "$beta isn't zero-beta's folder: nothing to make Zero"
[ -f "$from/zero-beta" ] && [ -f "$from/bin/zero" ] || fail "$from doesn't hold zero-beta and bin/zero: build with make standalone, or name the folder with --from"
grep -a -q '\.zero-beta' "$from/zero-beta" && fail "$from/zero-beta is a build from before the rename (it names ~/.zero-beta): build again"
for lead in $leads; do
  [ -f "$work/zerod/sessions/$lead/meta.json" ] || fail "$lead isn't a live task of the retired Zero"
done

zero="$bin/zero"
[ -L "$zero" ] && echo "Found: $zero links to $(readlink "$zero")"
files=$(mcp_files)
for file in $files; do
  # Only the form Zero ships: one server, `<zerod> mcp`. Anything else is left for a person to read.
  command=$(sed -n 's/.*"command": *"\([^"]*\)", *"args": *\["mcp"\].*/\1/p' "$file")
  [ -n "$command" ] && [ "$(grep -c '"command"' "$file")" = 1 ] || fail "$file isn't the plugin's own (one \`<zerod> mcp\` server): not switched"
  echo "Found: $file runs $command mcp"
done
manifests=$(host_files)
echo "$manifests" | while read -r file; do [ -n "$file" ] && echo "Found: $file starts the retired zerod for its browser extension"; done
[ -f "$agents/$beta_label.plist" ] && echo "Found: zero-beta's LaunchAgent $agents/$beta_label.plist"
running=$(from_app)
if [ -n "$running" ]; then
  echo "Found running from $app:"
  echo "$running" | explain
fi
# Other checkouts of this repository whose `make install` has no guard yet: it would put the retired app back.
unguarded=$(git -C "$here" worktree list --porcelain 2>/dev/null | sed -n 's/^worktree //p' | while read -r tree; do
  [ -f "$tree/Makefile" ] && ! grep -q 'zero-old' "$tree/Makefile" && echo "$tree"
done || true)

cat <<EOF
Would stop, for good:
  the retired Zero's zerod: its LaunchAgent $work_label disabled (a login or restart doesn't load it), then booted out
  zero-beta ($beta_label): booted out; its LaunchAgent file is kept for --back and taken out of $agents
  $app: asked to quit, and taken off the apps that open zero:// links
  the browsers' host files of the retired Zero and the plugin's server (below) change first, so nothing starts it again
  The app is renamed $staged as soon as it has quit, before its zerod stops: from then nothing can open it.
  Then the zerod is stopped. The cut looks, ends by its PID what outlived it (its tasks' agents, their Zero tools, a
  browser's host), waits $wait seconds and looks again: anything still running from the app stops the cut before a
  folder moves; it then puts the app back under its name and starts both Zeros again as they were.
Before --apply: turn off the old "Zero for Chrome" extension in each browser (chrome://extensions), and quit the
  Claude Code sessions in terminals; every task in both Zeros must be idle.
Would move (nothing is deleted):
  $work -> $old (the retired Zero's folder: your old tasks, read there)
  $app -> $archived (no app any more: nothing opens it by mistake)
  $beta -> $work (a copy of it as it is now is kept for --back)
Would carry from the retired Zero into the new one: pads, Later, loops, the git signing key$([ -n "$leads" ] && echo ", and the lead$leads with its history").
  Settings, workspaces and MCP server names come too only where zero-beta has none of its own (it keeps its own).
Would install, from $from:
  $share/zerod and $share/bin/zero; $bin/zerod and $bin/zero link to them; $bin/zero-beta goes
  $agents/$label.plist: zerod serve on port $port, relay $relay; loaded and started
Would change:
EOF
for file in $files; do echo "  $file: its server becomes $share/zerod mcp"; done
echo "$manifests" | while read -r file; do [ -n "$file" ] && echo "  $file: removed (its bytes kept): the Zero extension pairs from Zero's page, with no host"; done
cat <<EOF
  The plugin's hooks stay as they are: they name ~/.zero and ~/.local/bin/zero, which are the new Zero's now.
After the cut:
  1. Open http://zero.localhost:$port. Its Settings, Accounts: sign in again to any account shown signed out (the
     cut says which). The retired Zero's sign-ins don't come over: sign in to the ones you still want.
  2. Everything paired or joined before joins again, as the relay is $relay now: browsers, the phone, the Zero
     extension (remove the old Zero for Chrome extension), and the account's machines.
  3. Quit and start again any Claude Code that was open before the cut.
  4. Don't run make install, and don't open $archived: both would start the retired Zero on the new folder.
The way back is --back, for the day of the cut: what Zero makes after the cut doesn't go back.
EOF
if [ -n "$unguarded" ]; then
  echo "These checkouts' make install would still put the retired app back (no guard in their Makefile): update or remove them:"
  echo "$unguarded" | sed 's/^/  /'
fi
if [ $mode = dry ]; then
  (refuse_if_busy_in "$work" "the retired Zero" && refuse_if_busy_in "$beta" "zero-beta") 2>&1 | sed 's/^switch-to-beta.sh: /Now --apply would refuse: /'
  echo "Dry run: nothing changed. Cut with --apply."
  exit 0
fi
refuse_if_busy_in "$work" "the retired Zero"
refuse_if_busy_in "$beta" "zero-beta"

# What the retired Zero started and what starts it for a browser or a Claude Code go first, so nothing that the stop
# ends comes back from the app: the processes under anything of the app's are noted (its tasks' agents; they end as
# their zerod does, and one that doesn't is ended below by its PID), the browsers' host files are removed and the
# plugin's server becomes the new zerod (not there yet: a Claude Code that asks meanwhile gets none).
under=$("$ps" -axo pid=,ppid=,command= | awk -v app="$app/Contents/MacOS/" '
  { pid[NR] = $1; parent[NR] = $2; if (index($3, app) == 1) inside[$1] = 1 }
  END { do { more = 0; for (i = 1; i <= NR; i++) if (!(pid[i] in inside) && (parent[i] in inside)) { inside[pid[i]] = 1; found = found " " pid[i]; more = 1 } } while (more); print found }')
mkdir -p "$switch"
: >"$record"
while read -r file; do
  [ -n "$file" ] || continue
  keep "$file"
  rm -f "$file"
done <<EOF
$manifests
EOF
for file in $files; do
  keep "$file"
  printf '{\n  "mcpServers": {\n    "zero": { "command": "%s", "args": ["mcp"] }\n  }\n}\n' "$share/zerod" >"$file.switch"
  mv -f "$file.switch" "$file"
done

# The stop, in the order that leaves nothing to start the retired Zero again. Its tool processes open the app when
# their zerod goes (mcp.rs), a Claude Code starts a tool process again, and the app starts a zerod of its own. So the
# target goes first: the LaunchAgent is disabled, the app is taken off the zero:// links, quit, and renamed so that it
# is no app, all while its zerod still runs (a running program doesn't mind a rename). Only then is the zerod stopped.
undo() { sh "$0" --back >&2 || echo "switch-to-beta.sh: the way back failed: run sh $0 --back" >&2; }
"$launchctl" disable "$domain/$work_label" || { undo; fail "couldn't disable $work_label: the cut wasn't made"; }
"$lsregister" -u "$app" >/dev/null 2>&1 || echo "Couldn't take $app off the zero:// links; it is no app once it is renamed."
"$osascript" -e 'tell application id "com.arsen.zero" to quit' >/dev/null 2>&1 || true
app_pids() { from_app | awk -v program="$app/Contents/MacOS/Zero" '$2 == program { print $1 }'; }
tries=0
while [ -n "$(app_pids)" ]; do
  tries=$((tries + 1))
  # Asked, it didn't quit: ended by its PID.
  [ $tries -ne 5 ] || for pid in $(app_pids); do "$kill" "$pid" 2>/dev/null || true; done
  [ $tries -lt 15 ] || { undo; fail "Zero.app (pid $(app_pids | tr '\n' ' ')) doesn't quit: the cut wasn't made. Quit it, then run --apply again."; }
  pause
done
move "$app" "$staged"
# Its zerod, by launchd and by its PID (one the app started is no LaunchAgent's): asked to end, as a bootout asks. The
# LaunchAgent stays loaded until the looks pass, so a halt can start it again as launchd's own.
"$launchctl" kill SIGTERM "$domain/$work_label" >/dev/null 2>&1 || true
from_app | while read -r pid command; do
  case $command in "$app/Contents/MacOS/zerod --"*) "$kill" "$pid" 2>/dev/null || true ;; esac
done
"$launchctl" bootout "$domain/$beta_label" >/dev/null 2>&1 || true
# The zerods of any build that serve a folder, one a line: who answers on a socket that should be silent.
daemons() {
  "$ps" -axo pid=,command= | awk '$2 ~ /\/zerod$/ && ($3 == "--launchd" || $3 == "--home" || $3 == "serve")' || true
}
stopped() {
  left=$(from_app)
  if answers "$work/zerod.sock"; then
    serving=$(daemons)
    left="$left
${serving:-0 $app/Contents/MacOS/zerod answering on $work/zerod.sock}"
  fi
  answers "$beta/zerod.sock" && left="$left
0 zero-beta answering on $beta/zerod.sock"
  left=$(echo "$left" | sed '/^$/d' | sort -u)
  [ -z "$left" ]
}
tries=0
until stopped; do
  tries=$((tries + 1))
  [ $tries -lt 10 ] || break
  pause
done
# What outlived its zerod is ended by its PID, never by a name: the tasks' agents noted above (parents first), then
# the app's zerod programs themselves (a Claude Code's Zero tools, a browser's host: neither can start again now).
if ! stopped; then
  for pid in $under; do "$ps" -o pid= -p "$pid" >/dev/null 2>&1 && "$kill" "$pid" 2>/dev/null || true; done
  from_app | while read -r pid command; do
    case $command in "$app/Contents/MacOS/zerod "* | "$app/Contents/MacOS/zerod") "$kill" "$pid" 2>/dev/null || true ;; esac
  done
  tries=0
  until stopped; do
    tries=$((tries + 1))
    [ $tries -lt 5 ] || break
    pause
  done
fi
# When the cut stops here no folder has moved: it puts back what it changed (the app under its name) and starts both
# Zeros again, as --back does.
look() {
  stopped && return 0
  echo "switch-to-beta.sh: still running, $1:" >&2
  echo "$left" | explain >&2
  echo "switch-to-beta.sh: no folder has moved; starting both Zeros again as they were:" >&2
  undo
  fail "the cut wasn't made. Close what is listed above, then run --apply again."
}
look "after the stop"
"$launchctl" print-disabled "$domain" 2>/dev/null | grep -F "\"$work_label\"" | grep -q -e disabled -e "=> true" ||
  { undo; fail "launchd doesn't list $work_label as disabled: the cut wasn't made, both Zeros are started again"; }
sleep "$wait"
look "$wait seconds later (something started it again)"
"$launchctl" bootout "$domain/$work_label" >/dev/null 2>&1 || true

# zero-beta's folder as it is now, for --back: a copy that shares its blocks. Its sockets are a stopped zerod's.
find "$beta" -type s -exec rm -f {} +
cp -cRp "$beta" "$switch/home" 2>/dev/null || cp -Rp "$beta" "$switch/home"

move "$work" "$old"
move "$staged" "$archived"

# The small copy, while the new folder still has zero-beta's name (the copy refuses a folder named ~/.zero).
lead_flags=
for lead in $leads; do lead_flags="$lead_flags --lead $lead"; done
# shellcheck disable=SC2086
python3 "$here/copy-to-beta.py" --from "$old" --to "$beta" $lead_flags --apply || fail "the copy from $old failed: run --back"
move "$beta" "$work"

# The new names. The retired Zero's `zero` link and zero-beta's own link go first: the installer links only a `zero`
# that is free.
if [ -e "$zero" ] || [ -L "$zero" ]; then keep "$zero"; rm -f "$zero"; else note made - "$zero"; fi
if [ -L "$bin/zero-beta" ]; then keep "$bin/zero-beta"; rm -f "$bin/zero-beta"; fi
writes "$bin/zerod"
writes "$share/zerod"
writes "$share/bin/zero"
writes "$share/launch/zerod"
BIN="$bin" SHARE="$share" AGENTS="$agents" sh "$here/install-zerod.sh" "$from" >/dev/null || fail "the install from $from failed: run --back"
[ "$(readlink "$zero")" = "$share/bin/zero" ] || fail "$zero isn't the new zero: run --back"
if [ -f "$agents/$beta_label.plist" ]; then keep "$agents/$beta_label.plist"; rm -f "$agents/$beta_label.plist"; fi
mkdir -p "$agents"
writes "$agents/$label.plist"
plist >"$agents/$label.plist"
"$launchctl" bootstrap "$domain" "$agents/$label.plist" || fail "couldn't load $label: run --back"

# Zero is up: its page answers and its `zero` lists tasks; nothing runs from the retired app, now and $wait seconds on.
check() {
  tries=0
  until [ "$("$curl" -s -o /dev/null -w '%{http_code}' --resolve "zero.localhost:$port:127.0.0.1" "http://zero.localhost:$port/" 2>/dev/null)" = 200 ]; do
    tries=$((tries + 1))
    [ $tries -lt 30 ] || fail "Zero's page doesn't answer on port $port ($1): see $work/zerod-serve.log; --back goes back"
    pause
  done
  "$zero" tasks >/dev/null || fail "zero tasks failed ($1): --back goes back"
  left=$(from_app)
  [ -z "$left" ] || { echo "$left" | explain >&2; fail "something runs from the retired app ($1): close it; --back goes back"; }
  [ "$(readlink "$zero")" = "$share/bin/zero" ] || fail "$zero no longer points at the new zero ($1): something installed over it"
}
check "after the start"
sleep "$wait"
check "$wait seconds later"

echo "Cut: zero-beta is Zero now, at http://zero.localhost:$port. The retired Zero is in $old."
# Which Claude accounts are still signed in, by label: Claude Code keeps a folder's sign-in under the folder's path.
for folder in "$work"/zerod/claude-homes/*/; do
  [ -d "$folder" ] || continue
  id=$(basename "$folder")
  name=$(python3 -c 'import json,sys; print(next((s.get("label") or s["id"] for s in json.load(open(sys.argv[1])).get("signins", []) if s.get("id") == sys.argv[2]), sys.argv[2]))' "$work/zerod/signins.json" "$id" 2>/dev/null || echo "$id")
  if CLAUDE_CONFIG_DIR="${folder%/}" "$claude" auth status >/dev/null 2>&1; then echo "  $name: signed in"; else echo "  $name: SIGNED OUT: sign in again in Settings, Accounts"; fi
done
cat <<EOF
Now:
  1. Open http://zero.localhost:$port (pairing code: cat $work/code). Sign in again to any account above that is signed out.
  2. Pair again: browsers, the phone, the Zero extension, the account's machines (the relay is $relay now).
  3. Quit and start again any Claude Code that was open before the cut.
EOF
for lead in $leads; do
  echo "  The lead $lead is in the task list with its history. It names a sign-in of the retired Zero, so its next turn runs"
  echo "  on this Mac's own Claude sign-in (~/.claude) until you move it to an account from its menu. Then send it a message."
done
echo "The way back, today only: sh scripts/switch-to-beta.sh --back"
