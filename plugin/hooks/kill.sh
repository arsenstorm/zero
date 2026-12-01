#!/bin/sh
# Refuses pkill and killall in a session Zero runs. They match by pattern across the whole machine, and the user's
# apps and every other agent run on it too: BSD pkill reads a stray trailing -f as a second pattern, and once killed
# Chrome, Slack and every agent on the Mac. A PID the command started, or a server's port, names one process.
. "${0%/*}/managed.sh"
zero_managed || exit 0
input=$(cat)
# The command alone (plutil reads JSON on macOS), so a description or a search naming pkill isn't refused.
command=$(printf '%s' "$input" | plutil -extract tool_input.command raw -o - -- - 2>/dev/null) || command=$input
printf '%s\n' "$command" | grep -Eq '(^|[;&|(`])[[:space:]]*(sudo[[:space:]]+)?(pkill|killall)([[:space:]]|$)' || exit 0
echo 'Zero refuses pkill and killall: they match processes across the whole machine, the user'"'"'s apps and other agents included. Kill the PID you started (echo $! > file, then kill "$(cat file)"), or a server by its port: kill $(lsof -ti tcp:PORT -sTCP:LISTEN).' >&2
exit 2
