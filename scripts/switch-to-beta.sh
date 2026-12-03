#!/bin/sh
# Switches the user's own `zero` and terminal Claude's Zero tools to zero-beta, and back. The work Zero's agents keep
# reaching the work Zero: they carry ZERO_SESSION and no ZERO_DAEMON (zero-beta's agents always get ZERO_DAEMON), and
# the two dispatchers written here run, for them, only what ran before the switch. Never touches ~/.zero's data, and
# never loads or removes a LaunchAgent (zero-beta's is checked and reported only).
#
#   sh scripts/switch-to-beta.sh            dry run: what it found, and every file it would change
#   sh scripts/switch-to-beta.sh --apply    switch; the files' bytes before are kept in <share>/switch
#   sh scripts/switch-to-beta.sh --back     put those bytes back exactly, then remove <share>/switch
#   (--back --dry-run: what --back would put back)
#
# Refuses while either Zero has a turn running. For a test: BIN, SHARE, PLUGINS, BETA, WORK, AGENTS and LAUNCHCTL
# override where it reads and writes and what it runs.
set -eu

bin=${BIN:-$HOME/.local/bin}
share=${SHARE:-$HOME/.local/share/zero-beta}
plugins=${PLUGINS:-$HOME/.claude/plugins}
beta=${BETA:-$HOME/.zero-beta}
work=${WORK:-$HOME/.zero}
agents=${AGENTS:-$HOME/Library/LaunchAgents}
launchctl=${LAUNCHCTL:-launchctl}
switch="$share/switch"
label=dev.withzero.beta

mode=dry
case "${1:-}" in
  "") ;;
  --apply) mode=apply ;;
  --back) mode=back; [ "${2:-}" = --dry-run ] && mode=back-dry ;;
  *) echo "usage: sh scripts/switch-to-beta.sh [--apply | --back [--dry-run]]" >&2; exit 2 ;;
esac
fail() { echo "switch-to-beta.sh: $*" >&2; exit 1; }

# The Zero tools' servers in the zero@zero plugin as Claude Code installed it: one .mcp.json per version kept.
mcp_files() {
  for file in "$plugins"/cache/zero/zero/*/.mcp.json; do [ -f "$file" ] && echo "$file"; done
  return 0
}

# Refuses while the Zero on `socket` (named `name`) has a session working, waiting on an approval or starting, or when
# it can't tell: a socket there that gives no list answer. No socket: no Zero running there.
refuse_if_busy_at() {
  [ -S "$1" ] || return 0
  reply=$(printf '{"op":"list","id":1}\n' | nc -U -w 2 "$1" 2>/dev/null) || true
  case $reply in
    *'"ok":true'*) ;;
    *) fail "can't tell whether $2 has a turn running: $1 gave no answer (if it isn't running, remove that socket)" ;;
  esac
  case $reply in
    *'"status":"working"'* | *'"status":"waiting"'* | *'"status":"starting"'*) fail "$2 has a turn running: try again once its tasks are idle" ;;
  esac
}

report_launch_agent() {
  if [ ! -f "$agents/$label.plist" ]; then
    echo "LaunchAgent: $agents/$label.plist is missing: zero-beta won't start at login (scripts/install-beta.sh prints it)"
  elif "$launchctl" print "gui/$(id -u)/$label" >/dev/null 2>&1; then
    echo "LaunchAgent: $label is loaded; left as it is"
  else
    echo "LaunchAgent: $agents/$label.plist is there but not loaded; left as it is"
  fi
}

refuse_if_busy() {
  refuse_if_busy_at "$work/zerod.sock" "the work Zero"
  refuse_if_busy_at "$beta/zerod.sock" "zero-beta"
}

if [ $mode = back ] || [ $mode = back-dry ]; then
  [ -f "$switch/record" ] || fail "nothing to put back: $switch/record is missing"
  echo "Puts back, from $switch:"
  while IFS='	' read -r kind kept path; do
    case $kind in
      link) echo "  $path: the link to $(cat "$switch/$kept")" ;;
      file) echo "  $path: its $(wc -c <"$switch/$kept" | tr -d ' ') bytes from before the switch" ;;
    esac
  done <"$switch/record"
  echo "  then removes $switch"
  report_launch_agent
  [ $mode = back-dry ] && exit 0
  refuse_if_busy
  while IFS='	' read -r kind kept path; do
    case $kind in
      link) ln -sfn "$(cat "$switch/$kept")" "$path.back" && mv -f "$path.back" "$path" ;;
      # A plugin version Claude Code removed since the switch has nothing to put back.
      file) [ -d "$(dirname "$path")" ] || continue; cp -p "$switch/$kept" "$path.back" && mv -f "$path.back" "$path" ;;
    esac
  done <"$switch/record"
  # Byte for byte, before the record goes.
  while IFS='	' read -r kind kept path; do
    case $kind in
      link) [ "$(readlink "$path")" = "$(cat "$switch/$kept")" ] || fail "$path isn't back: $switch is kept" ;;
      file) [ -d "$(dirname "$path")" ] || continue; cmp -s "$switch/$kept" "$path" || fail "$path isn't back: $switch is kept" ;;
    esac
  done <"$switch/record"
  rm -rf "$switch"
  echo "Back as before the switch."
  exit 0
fi

[ -f "$switch/record" ] && fail "already switched ($switch/record): run --back first"
[ -x "$share/bin/zero" ] && [ -x "$share/zero-beta" ] || fail "zero-beta isn't installed in $share: run scripts/install-beta.sh first"

# What ran before: the `zero` on PATH (a link's target, or the file itself), and the plugin's server command.
zero="$bin/zero"
if [ -L "$zero" ]; then
  old_zero=$(readlink "$zero")
  case $old_zero in /*) ;; *) old_zero="$bin/$old_zero" ;; esac
  echo "Found: $zero links to $old_zero"
elif [ -f "$zero" ]; then
  old_zero="$switch/zero.before"
  echo "Found: $zero, a program of its own"
else
  fail "$zero is missing: nothing to switch"
fi
files=$(mcp_files)
[ -n "$files" ] || fail "no zero@zero plugin in $plugins/cache/zero/zero: nothing to switch"
old_mcp=
for file in $files; do
  # Only the form Zero ships: one server, `<zerod> mcp`. Anything else is left for a person to read.
  command=$(sed -n 's/.*"command": *"\([^"]*\)", *"args": *\["mcp"\].*/\1/p' "$file")
  [ -n "$command" ] && [ "$(grep -c '"command"' "$file")" = 1 ] || fail "$file isn't the plugin's own (one \`<zerod> mcp\` server): not switched"
  [ -z "$old_mcp" ] || [ "$old_mcp" = "$command" ] || fail "the plugin's versions run different servers ($old_mcp, $command): not switched"
  old_mcp=$command
  echo "Found: $file runs $command mcp"
done
report_launch_agent

echo "Would change:"
echo "  $zero: a link to $switch/zero"
for file in $files; do echo "  $file: its server becomes $switch/zero-mcp"; done
echo "  $switch: made, with the two dispatchers and the bytes before"
echo "The work Zero's agents (ZERO_SESSION and no ZERO_DAEMON) keep $old_zero and $old_mcp mcp; everyone else reaches zero-beta."
[ $mode = dry ] && { echo "Dry run: nothing changed. Switch with --apply."; exit 0; }
refuse_if_busy

mkdir -p "$switch"
: >"$switch/record.new"
if [ -L "$zero" ]; then
  readlink "$zero" >"$switch/zero.link"
  printf 'link\tzero.link\t%s\n' "$zero" >>"$switch/record.new"
else
  cp -p "$zero" "$switch/zero.before"
  printf 'file\tzero.before\t%s\n' "$zero" >>"$switch/record.new"
fi
n=0
for file in $files; do
  n=$((n + 1))
  cp -p "$file" "$switch/mcp-$n.json"
  printf 'file\tmcp-%s.json\t%s\n' "$n" "$file" >>"$switch/record.new"
done
printf '%s\n' "$old_zero" >"$switch/zero.old"
printf '%s\n' "$old_mcp" >"$switch/mcp.old"

# A work Zero agent runs only what ran before; a record or target gone is an error, never zero-beta.
dispatcher() {
  cat >"$switch/$1" <<EOF
#!/bin/sh
# Written by switch-to-beta.sh: the work Zero's agents run what ran before the switch, everyone else zero-beta's.
work=
[ -z "\${ZERO_DAEMON:-}" ] && [ -n "\${ZERO_SESSION:-}" ] && work=1
old=\$(cat "$switch/$2" 2>/dev/null) || { echo "$1: the switch's record $switch/$2 is missing: stopping here" >&2; exit 1; }
$5
if [ -n "\$work" ]; then
  [ -x "\$old" ] || { echo "$1: the work Zero's \$old is missing: the work Zero's agent stops here" >&2; exit 1; }
  exec "\$old"$3 "\$@"
fi
export ZERO_DAEMON="\${ZERO_DAEMON:-$beta/zerod.sock}" ZERO_SOCKET="\${ZERO_SOCKET:-$beta/zero.sock}"
exec $4 "\$@"
EOF
  chmod 755 "$switch/$1"
}
# A Bash command always has its agent's environment; an MCP server has what Claude Code passes it. So zero-mcp also
# takes a caller under the work zerod (an ancestor within 32 steps) for a work agent, should ZERO_SESSION go missing.
under_work='[ -z "${ZERO_DAEMON:-}" ] && [ -z "$work" ] && pid=$PPID && for _ in $(seq 32); do
  read -r pid comm <<STEP || break
$(ps -o ppid=,comm= -p "$pid" 2>/dev/null)
STEP
  [ "$comm" = "$old" ] && { work=1; break; }
  [ "${pid:-1}" -gt 1 ] || break
done'
dispatcher zero zero.old "" "\"$share/bin/zero\"" ""
dispatcher zero-mcp mcp.old " mcp" "\"$share/zero-beta\" mcp --socket \"\$ZERO_DAEMON\"" "$under_work"
mv -f "$switch/record.new" "$switch/record"

ln -sfn "$switch/zero" "$zero.switch" && mv -f "$zero.switch" "$zero"
for file in $files; do
  printf '{\n  "mcpServers": {\n    "zero": { "command": "%s", "args": [] }\n  }\n}\n' "$switch/zero-mcp" >"$file.switch"
  mv -f "$file.switch" "$file"
done
echo "Switched. The way back: sh scripts/switch-to-beta.sh --back"
