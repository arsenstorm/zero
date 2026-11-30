#!/bin/sh
# A Zero-run turn may only end on Zero's ending line; otherwise the agent is sent back once to finish properly.
# The ending is the reliable signal: a need parked in prose ("waiting for your go") has none.
. "${0%/*}/managed.sh"
zero_managed || exit 0
input=$(cat)
case "$input" in *'"stop_hook_active":true'*) exit 0 ;; esac # already sent back once: let it stop
# The user typed this turn's prompt in the terminal, or a lead runs this worker: neither needs a Zero ending.
# The folder of the zerod this agent talks to (ZERO_DAEMON), as the zero CLI keeps presence there.
daemon=${ZERO_DAEMON:-$HOME/.zero/zerod.sock}
zero=${daemon%/*}
session=$(printf '%s' "$input" | sed -n 's/.*"session_id":"\([^"]*\)".*/\1/p')
presence=$(cut -d' ' -f1 "$zero/presence/$session" 2>/dev/null)
case "$presence" in human|worker) exit 0 ;; esac
ending='\[zero: (done|completed|asked [A-Za-z0-9]+|waiting( on [^]]+)?|blocked|working)\]'
# The input carries the turn's last message; the transcript may not have it written yet when this runs.
last_message=$(printf '%s' "$input" | sed -n 's/.*"last_assistant_message":"\(.*\)".*/\1/p')
# A question put to the user in prose, at the turn's end, without asking it: asked properly instead (once), so it
# reaches them as an ask (the inbox, the phone) and not only as words in the chat.
asked='\[zero: asked [A-Za-z0-9]+\]'
if ! printf '%s' "$last_message" | grep -Eq "$asked" \
   && printf '%s' "$last_message" | awk '{ gsub(/\\n/, "\n"); print }' | grep -v '^\[zero: ' | grep -v '^[[:space:]]*$' | tail -n 3 | grep -Eq '\?[*_)"]*[[:space:]]*$'; then
  reason="Your last message puts a question to the user in prose. Ask it with $ZERO_CLIENT ask \\\"…\\\" --option … --async (the options are the answers you'd expect), then end with [zero: asked <id>]. If the question is only rhetorical, end the turn again as it was."
  printf '{"decision":"block","reason":"%s"}\n' "$reason"
  exit 0
fi
if printf '%s' "$last_message" | grep -Eq "$ending"; then exit 0; fi
# The last message was given and has no ending: that's the answer, no need to wait on the transcript (3 s, every such
# turn). Only without it, the transcript, a moment later if it's still being written.
if [ -z "$last_message" ]; then
transcript=$(printf '%s' "$input" | sed -n 's/.*"transcript_path":"\([^"]*\)".*/\1/p')
[ -f "$transcript" ] || exit 0
for wait in 0 0.3 0.7; do
  sleep "$wait"
  last=$(tail -n 400 "$transcript" | grep '"type":"assistant"' | tail -n 1)
  if printf '%s' "$last" | grep -Eq "$ending"; then exit 0; fi
done
fi
reason="This turn has no Zero ending. If you need the user, ask them now with $ZERO_CLIENT ask or $ZERO_CLIENT approve (use --async if you must end the turn) and end with [zero: asked <id>]. If the work is finished end to end, with good reason to say so (merged and deployed, verified, its ticket closed, or the user said it's done), end with [zero: done]. If the next move is someone else's (a review, CI, a deploy, QA), end with [zero: waiting]. If you are only pausing between steps, end with [zero: working] (a note is optional; post one only when something changed)."
printf '{"decision":"block","reason":"%s"}\n' "$reason"
