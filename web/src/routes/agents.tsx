import { createFileRoute, Link, useLocation } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { Mark } from "../components/ModelSelector";
import { AgentDefaults, Frame, heading, headingText, rows as flat } from "../components/Settings";
import { Accounts } from "../components/SignIns";
import { StateIcon } from "../components/StateIcon";
import { ActivityCard } from "../components/Usage";
import type { ActivityAnswer } from "../lib/activity";
import { runningBy } from "../lib/agents";
import { providerName } from "../lib/models";
import { plain } from "../lib/plain";
import { taskName, useZero, zero } from "../lib/zero";

export const Route = createFileRoute("/agents")({ component: AgentsPage });

// Everything about the agents in one place, the rail's usage ring opens it: their accounts and usage, the defaults
// they run with, and what they've done and do now. Settings keeps only Zero's own. Each part an anchor
// (#accounts, #defaults, #activity), there from the start so a link lands before the data comes.
function AgentsPage() {
  // The parts above an anchor grow as their data comes: it's kept at the top until they're drawn (2 s at most), or the
  // user scrolls first.
  const hash = useLocation({ select: (l) => l.hash });
  useEffect(() => {
    const target = hash ? document.getElementById(hash) : null;
    const column = target?.closest<HTMLElement>(".overflow-y-auto");
    if (!target?.parentElement || !column) return;
    // The column only: scrollIntoView would scroll the window too.
    const keep = () => column.scrollTo({ top: column.scrollTop + target.getBoundingClientRect().top - column.getBoundingClientRect().top - 24 });
    const watch = new ResizeObserver(keep);
    watch.observe(target.parentElement);
    const stop = () => watch.disconnect();
    const timer = setTimeout(stop, 2000);
    const by = ["wheel", "touchstart", "keydown"] as const;
    for (const e of by) addEventListener(e, stop, { once: true, passive: true });
    return () => {
      stop();
      clearTimeout(timer);
      for (const e of by) removeEventListener(e, stop);
    };
  }, [hash]);
  return (
    <Frame title="Agents" back={{ to: "/", label: "Tasks" }}>
      <Part id="accounts" title="Accounts">
        <Accounts />
      </Part>
      <Part id="defaults" title="Defaults">
        <AgentDefaults />
      </Part>
      <Part id="activity" title="Activity">
        <Activity />
      </Part>
    </Frame>
  );
}

function Part({ id, title, children }: { id: string; title: string; children: React.ReactNode }) {
  return (
    <section id={id} aria-labelledby={`${id}-title`} className="flex scroll-mt-6 flex-col gap-4">
      <h2 id={`${id}-title`} className="text-[20px] font-semibold">
        {title}
      </h2>
      {children}
    </section>
  );
}

// As the Mac's: the turns by day, each account's (none said on an error); then the tasks working now.
function Activity() {
  const status = useZero((s) => s.status);
  const [answer, setAnswer] = useState<ActivityAnswer | null>(null);
  useEffect(() => {
    if (status === "ready") zero.accountActivity().then(setAnswer, () => setAnswer({ hours: {}, accounts: {} }));
  }, [status]);
  return (
    <>
      <ActivityCard answer={answer} />
      <Running />
    </>
  );
}

// By agent, as the board says them (it doesn't say which account each runs as): under each, a row per task, its state,
// its name and its workspace, as the sidebar has them.
function Running() {
  const rows = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const workspaces = useZero((s) => s.workspaces);
  const space = (id: string) => {
    const at = tasks.find((t) => t.id === id)?.workspace ?? rows.find((r) => r.session === id)?.workspace;
    return workspaces.find((w) => w.id === at)?.name;
  };
  const by = [...runningBy(rows, tasks)];
  return (
    <section aria-label="Running now" className="flex flex-col gap-1">
      <div className={heading}>
        <h3 className={headingText}>Running now</h3>
      </div>
      <ul aria-label="Running now" className={flat}>
        {by.length ? (
          by.map(([cli, ids]) => (
            <li key={cli} aria-label={providerName[cli] ?? cli} className="flex flex-col pb-2">
              <span className="flex h-11 items-center gap-2 text-[15px] font-medium md:h-10 md:text-sm">
                <Mark provider={cli} className="size-4" />
                {providerName[cli] ?? cli}
              </span>
              <ul className="-mr-2 ml-4 flex flex-col gap-px">
                {ids.map((id) => (
                  <li key={id}>
                    <Link
                      to="/t/$id"
                      params={{ id }}
                      className="relative flex h-11 min-w-0 items-center gap-2 rounded-lg px-2 text-[15px] transition-colors duration-150 hover:bg-hover md:h-9 md:text-sm"
                    >
                      <StateIcon state="working" />
                      <span className="min-w-0 flex-1 truncate">{plain(taskName(id, rows, tasks))}</span>
                      {space(id) && <span className="max-w-[40%] shrink-0 truncate text-[13px] text-muted md:text-xs">{space(id)}</span>}
                    </Link>
                  </li>
                ))}
              </ul>
            </li>
          ))
        ) : (
          <li className="flex h-[52px] items-center text-sm text-muted">Nothing running</li>
        )}
      </ul>
    </section>
  );
}
