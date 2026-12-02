import { useEffect, useState } from "react";
import { providerName } from "../lib/models";
import { type Conversation, useZero, zero } from "../lib/zero";
import { DropdownMenuItem } from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { ghost } from "./ui/look";

// The terminal app zerod opens a task in (its setting, else Ghostty where installed, else Terminal), by its name: the
// setting may be an .app's path. Read once, as the Settings page does.
export function useTerminalName() {
  const app = useZero((s) => s.settings?.terminalApp);
  const ready = useZero((s) => s.status === "ready");
  useEffect(() => {
    if (ready && !zero.state.settings) zero.loadSettings().catch(() => {});
  }, [ready]);
  return app ? (app.split("/").pop() ?? app).replace(/\.app$/, "") : "the terminal";
}

// The terminal opens on zero-beta's own machine: only its own page offers it (a relay refuses both ops), never for
// another Mac's task.
const here = (c: Conversation | undefined, relayed: boolean | undefined) => !!c && !relayed && !c.device;

// The task menu's row (OpenIn.continueItem): its CLI in the terminal on its own resume, once the agent has a thread; Back
// to Zero once it's there, which ends it. Its own component, drawn only with the menu open: a board of menus read the
// settings once each.
export function ContinueRow({ id, act }: { id: string; act: (what: string, op: string) => () => unknown }) {
  const conversation = useZero((s) => s.conversations[id]);
  const relayed = useZero((s) => s.relayed);
  const name = useTerminalName();
  if (!here(conversation, relayed)) return null;
  if (conversation?.terminal)
    return (
      <DropdownMenuItem onClick={act("bring it back", "closeTerminal")}>
        <Icon name="terminal" />
        Back to Zero
      </DropdownMenuItem>
    );
  return conversation?.thread ? (
    <DropdownMenuItem onClick={act(`open it in ${name}`, "openTerminal")}>
      <Icon name="terminal" />
      Continue in {name}
    </DropdownMenuItem>
  ) : null;
}

// In the composer's place while the task is open in the terminal (ConversationView's inTerminal): what's so, and the
// way back, which ends the CLI there.
// `machine`: another Mac's name, for its task; through the relay, zero-beta's machine, which the page has no name for.
export function InTerminal({ conversation, machine }: { conversation: Conversation; machine?: string | null }) {
  const name = useTerminalName();
  const relayed = useZero((s) => s.relayed);
  const [failed, setFailed] = useState<string | null>(null);
  return (
    <div className="flex min-h-14 items-center gap-2.5 rounded-3xl bg-composer py-2 pr-2.5 pl-4 shadow-card">
      <Icon name="terminal" className="size-4 shrink-0 text-muted" />
      <p role={failed ? "alert" : "status"} className={`min-w-0 flex-1 text-[13px] ${failed ? "text-red" : "text-muted"}`}>
        {failed ?? `${providerName[conversation.provider] ?? "The agent"} is open in ${name}${machine ? ` on ${machine}` : relayed ? " on zero-beta's machine" : ""}. Exit it there to carry on here.`}
      </p>
      {here(conversation, relayed) && (
        <button type="button" className={ghost} onClick={() => zero.call("closeTerminal", { session: conversation.id }).then(() => setFailed(null), (e) => setFailed(`Zero couldn't bring it back: ${e instanceof Error ? e.message : String(e)}`))}>
          <Icon name="arrow-left" className="size-4" />
          Back to Zero
        </button>
      )}
    </div>
  );
}
