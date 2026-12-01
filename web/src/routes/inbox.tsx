import { createFileRoute } from "@tanstack/react-router";
import { Icon } from "../components/ui/icon";
import { useState } from "react";
import { One } from "../components/AskCard";
import { PhoneBar } from "../components/PhoneBar";
import { plain } from "../components/plain";
import { stamp } from "../lib/timeline";
import { type Ask, askTask, nameOf, showsRun, useZero, waiting } from "../lib/zero";

export const Route = createFileRoute("/inbox")({ component: InboxPage });

// Every task's open asks in one place, as the Mac's Inbox page: a table of them, one opened to answer in place
// (the first until another is picked). Answered, it leaves and the next one opens.
function InboxPage() {
  const ran = useZero((s) => s.ran);
  const asks = useZero((s) => s.asks).filter((a) => waiting(a) || showsRun(a, ran));
  const rows = useZero((s) => s.rows);
  const status = useZero((s) => s.status);
  const [picked, setPicked] = useState<string | null>(null);
  const open = asks.find((a) => a.id === picked) ?? asks[0];
  const tasks = useZero((s) => s.tasks);
  const task = (ask: Ask) => {
    const id = askTask(ask);
    const listed = tasks.find((t) => t.id === id);
    return rows.find((r) => r.session === id)?.task ?? (listed ? nameOf(listed) : (ask.agent.label ?? ""));
  };

  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Inbox" />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex min-h-full max-w-[832px] flex-col px-3 pt-6 pb-10 md:px-9 md:pt-10">
          <h1 className="px-2 text-[28px] leading-tight font-semibold max-md:hidden md:px-0">Waiting on you</h1>
          {asks.length ? (
            <section aria-label="Waiting on you" className="mt-6 overflow-hidden rounded-2xl border border-stroke md:-mx-4 max-md:mt-0">
              {asks.length > 1 && (
                <div aria-hidden className="grid h-[29px] grid-cols-[1fr_200px_64px] items-center gap-4 border-b border-stroke px-4 text-[13px] text-muted max-md:hidden">
                  <span>Ask</span>
                  <span>Agent</span>
                  <span>When</span>
                </div>
              )}
              <ul className="divide-y divide-stroke">
                {asks.map((ask) =>
                  ask === open ? (
                    <li key={ask.id}>
                      <One ask={ask} task={task(ask)} />
                    </li>
                  ) : (
                    <li key={ask.id}>
                      <button
                        type="button"
                        onClick={() => setPicked(ask.id)}
                        className="grid w-full grid-cols-1 items-center gap-x-4 px-4 py-3 text-left transition-colors duration-150 hover:bg-hover md:h-[41px] md:grid-cols-[1fr_200px_64px] md:py-0"
                      >
                        <span className={`truncate text-[15px] ${ask.kind === "run" ? "font-mono text-sm" : ""}`}>
                          {ask.kind === "run" && ask.command ? ask.command.split("\n")[0] : plain(ask.title)}
                        </span>
                        <span className="truncate text-sm text-muted">{plain(task(ask))}</span>
                        {ask.createdAt && <span className="text-sm text-muted tabular-nums max-md:hidden">{stamp(Date.parse(ask.createdAt))}</span>}
                      </button>
                    </li>
                  ),
                )}
              </ul>
            </section>
          ) : status === "ready" && (
            <div className="flex flex-1 flex-col items-center justify-center gap-1 pb-16 text-center">
              <span className="mb-3 flex size-16 items-center justify-center rounded-full bg-selected text-muted">
                <Icon name="inbox" className="size-6" />
              </span>
              <p className="text-[17px] font-semibold">You're all caught up</p>
              <p className="text-sm text-muted">Agents' questions and approvals land here.</p>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
