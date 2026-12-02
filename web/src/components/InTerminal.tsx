import { useEffect, useState } from "react";
import { providerName } from "../lib/models";
import { type Conversation, useZero, zero } from "../lib/zero";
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

// Continue in the terminal only on zero-beta's own machine, as the terminal opens there: not through a relay, not for
// another Mac's task, and once the agent has a thread to resume.
export const canContinue = (c: Conversation | undefined, relayed: boolean | undefined) => !!c && !relayed && !c.device && !!c.thread;

// In the composer's place while the task is open in the terminal (ConversationView's inTerminal): what's so, and the
// way back, which ends the CLI there.
export function InTerminal({ conversation }: { conversation: Conversation }) {
  const name = useTerminalName();
  const relayed = useZero((s) => s.relayed);
  const [failed, setFailed] = useState<string | null>(null);
  return (
    <div className="flex min-h-14 items-center gap-2.5 rounded-3xl bg-composer py-2 pr-2.5 pl-4 shadow-card">
      <Icon name="terminal" className="size-4 shrink-0 text-muted" />
      <p role={failed ? "alert" : "status"} className={`min-w-0 flex-1 text-[13px] ${failed ? "text-red" : "text-muted"}`}>
        {failed ?? `${providerName[conversation.provider] ?? "The agent"} is open in ${name}. Exit it there to carry on here.`}
      </p>
      {!relayed && (
        <button type="button" className={ghost} onClick={() => zero.call("closeTerminal", { session: conversation.id }).then(() => setFailed(null), (e) => setFailed(`Zero couldn't bring it back: ${e instanceof Error ? e.message : String(e)}`))}>
          <Icon name="chevron-right" className="size-4 rotate-180" />
          Back to Zero
        </button>
      )}
    </div>
  );
}
