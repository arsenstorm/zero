import { createFileRoute, Link, useLocation } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { Mark } from "../components/ModelSelector";
import { AgentDefaults, Frame, heading, headingText, rows as flat } from "../components/Settings";
import { Accounts, link } from "../components/SignIns";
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
    if (!target?.parentElement) return;
    const watch = new ResizeObserver(() => target.scrollIntoView({ block: "start" }));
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

// By agent, as the board says them: it doesn't say which account each runs as.
function Running() {
  const rows = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const by = [...runningBy(rows, tasks)];
  return (
    <section aria-label="Running now" className="flex flex-col gap-1">
      <div className={heading}>
        <h3 className={headingText}>Running now</h3>
      </div>
      <ul aria-label="Running now" className={flat}>
        {by.length ? (
          by.map(([cli, ids]) => (
            <li key={cli} className="flex min-h-[52px] items-center gap-3 py-2.5">
              <Mark provider={cli} className="size-4" />
              <span className="w-28 shrink-0 text-sm font-medium">{providerName[cli] ?? cli}</span>
              <span className="flex min-w-0 flex-1 flex-wrap gap-x-4 gap-y-1 text-sm">
                {ids.map((id) => (
                  <Link key={id} to="/t/$id" params={{ id }} className={`${link} truncate`}>
                    {plain(taskName(id, rows, tasks))}
                  </Link>
                ))}
              </span>
            </li>
          ))
        ) : (
          <li className="flex h-[52px] items-center px-4 text-sm text-muted">Nothing running</li>
        )}
      </ul>
    </section>
  );
}
