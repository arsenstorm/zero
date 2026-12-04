import { useCallback, useState } from "react";
import { providerName } from "../lib/models";
import { fenced } from "../lib/parity";
import { type Conversation, errorText, useZero, zero } from "../lib/zero";
import { DropdownMenuItem } from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { ghost } from "./ui/look";

const APP_SUFFIX = /\.app$/u;

// The terminal app zerod opens a task in (its setting, else Ghostty where installed, else Terminal), by its name: the
// setting may be an .app's path. Zero reads the settings when it's ready (zero.ts load).
function useTerminalName() {
  const app = useZero((s) => s.settings?.terminalApp);
  return app
    ? (app.split("/").pop() ?? app).replace(APP_SUFFIX, "")
    : "the terminal";
}

// The terminal opens on zerod's own machine: only its own page offers it (a relay refuses both ops; with parity, the
// console too), never for another Mac's task.
const here = (c: Conversation | undefined, relayed: boolean | undefined) =>
  !!c && !fenced(relayed) && !c.device;

// The task menu's row (OpenIn.continueItem): its CLI in the terminal on its own resume, once the agent has a thread; Back
// to Zero once it's there, which ends it. Its own component, drawn only with the menu open.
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
  if (!here(conversation, relayed)) {
    return null;
  }
  if (conversation?.terminal) {
    return (
      <DropdownMenuItem onClick={act("bring it back", "closeTerminal")}>
        <Icon name="terminal" />
        Back to Zero
      </DropdownMenuItem>
    );
  }
  return conversation?.thread ? (
    <DropdownMenuItem onClick={act(`open it in ${name}`, "openTerminal")}>
      <Icon name="terminal" />
      Continue in {name}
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
  return (
    <div className="bg-composer shadow-card flex min-h-14 items-center gap-2.5 rounded-[26px] py-2 pr-2.5 pl-4">
      <Icon className="text-muted size-4 shrink-0" name="terminal" />
      <p
        className={`min-w-0 flex-1 text-[13px] ${failed ? "text-red" : "text-muted"}`}
        role={failed ? "alert" : "status"}
      >
        {failed ??
          `${providerName[conversation.provider] ?? "The agent"} is open in ${name}${machine ? ` on ${machine}` : onZero}. Exit it there to carry on here.`}
      </p>
      {here(conversation, relayed) && (
        <button className={ghost} onClick={back} type="button">
          <Icon className="size-4" name="arrow-left" />
          Back to Zero
        </button>
      )}
    </div>
  );
}
