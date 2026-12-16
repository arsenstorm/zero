import { useCallback, useState } from "react";
import { providerName } from "../lib/models";
import { type Conversation, errorText, useZero, zero } from "../lib/zero";
import { DropdownMenuItem } from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";

const APP_SUFFIX = /\.app$/u;

// The terminal app zerod opens a task in (its setting, else Ghostty where installed, else Terminal), by its name: the
// setting may be an .app's path. Zero reads the settings when it's ready (zero.ts load).
function useTerminalName() {
  const app = useZero((s) => s.settings?.terminalApp);
  return app
    ? (app.split("/").pop() ?? app).replace(APP_SUFFIX, "")
    : "the terminal";
}

// The task menu's row (OpenIn.continueItem): its CLI in the terminal on its own resume, once the agent has a thread; Back
// to Zero once it's there, which ends it. Its own component, drawn only with the menu open. The terminal opens on
// zerod's own machine (through the relay, it says so); another machine's task runs there over SSH (5d363a5a).
export function ContinueRow({
  id,
  act,
}: {
  id: string;
  act: (what: string, op: string) => () => unknown;
}) {
  const conversation = useZero((s) => s.conversations[id]);
  const relayed = useZero((s) => s.relayed);
  const name = useTerminalName();
  if (!conversation) {
    return null;
  }
  if (conversation.terminal) {
    return (
      <DropdownMenuItem onClick={act("bring it back", "closeTerminal")}>
        <Icon name="terminal" />
        Back to Zero
      </DropdownMenuItem>
    );
  }
  return conversation.thread ? (
    <DropdownMenuItem onClick={act(`open it in ${name}`, "openTerminal")}>
      <Icon name="terminal" />
      Continue in {name}
      {conversation.device ? " over SSH" : ""}
      {relayed ? " on Zero's machine" : ""}
    </DropdownMenuItem>
  ) : null;
}

// In the composer's place while the task is open in the terminal (ConversationView's inTerminal): what's so, and the
// way back, which ends the CLI there.
// `machine`: another Mac's name, for its task; through the relay, Zero's machine, which the page has no name for.
export function InTerminal({
  conversation,
  machine,
}: {
  conversation: Conversation;
  machine?: string | null;
}) {
  const name = useTerminalName();
  const relayed = useZero((s) => s.relayed);
  const [failed, setFailed] = useState<string | null>(null);
  const onZero = relayed ? " on Zero's machine" : "";
  const back = useCallback(
    () =>
      zero.call("closeTerminal", { session: conversation.id }).then(
        () => setFailed(null),
        (e) => setFailed(`Zero couldn't bring it back: ${errorText(e)}`)
      ),
    [conversation.id]
  );
  // Another machine's task: in its own terminal or in one here over SSH, which the page can't tell apart.
  const agent = providerName[conversation.provider] ?? "The agent";
  const said =
    failed ??
    (machine
      ? `${agent} on ${machine} is open in a terminal. Exit it there to carry on here.`
      : `${agent} is open in ${name}${onZero}. Exit it there to carry on here.`);
  // As the Mac's bar: 56 px, 16 px each side, the words on one line (cut, all of them on hover) where it's wide.
  return (
    <div className="bg-composer shadow-card relative flex min-h-14 items-center gap-2.5 rounded-[26px] px-4 py-2">
      <Icon className="text-muted size-[15px] shrink-0" name="terminal" />
      <p
        className={`min-w-0 flex-1 text-[13px] md:truncate ${failed ? "text-red" : "text-muted"}`}
        role={failed ? "alert" : "status"}
        title={said}
      >
        {said}
      </p>
      <button
        className="text-muted hover:bg-hover active:bg-hover flex h-11 shrink-0 items-center gap-1.5 rounded-full px-3 text-[12.5px] font-medium transition-colors duration-150 md:h-[26px] md:px-[9px]"
        onClick={back}
        type="button"
      >
        <Icon className="size-3" name="arrow-left" />
        Back to Zero
      </button>
    </div>
  );
}
