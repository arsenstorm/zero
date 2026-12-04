import { createFileRoute, useLocation } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { AgentDefaults, Frame } from "../components/settings";
import { Accounts, Models, partTitle } from "../components/sign-ins";
import { ActivityCard } from "../components/usage";
import type { ActivityAnswer } from "../lib/activity";
import { useZero, zero } from "../lib/zero";

export const Route = createFileRoute("/agents")({ component: AgentsPage });

// Everything about the agents in one place, the rail's usage ring opens it: what they've done, their accounts and
// usage, and how they behave. Settings keeps only Zero's own. Each part an anchor
// (#accounts, #defaults, #activity), there from the start so a link lands before the data comes.
function AgentsPage() {
  // The parts above an anchor grow as their data comes: it's kept at the top until they're drawn (2 s at most), or the
  // user scrolls first.
  const hash = useLocation({ select: (l) => l.hash });
  useEffect(() => {
    const target = hash
      ? document.querySelector<HTMLElement>(`#${CSS.escape(hash)}`)
      : null;
    const column = target?.closest<HTMLElement>(".overflow-y-auto");
    if (!(target?.parentElement && column)) {
      return;
    }
    // The column only: scrollIntoView would scroll the window too.
    const keep = () =>
      column.scrollTo({
        top:
          column.scrollTop +
          target.getBoundingClientRect().top -
          column.getBoundingClientRect().top -
          24,
      });
    const watch = new ResizeObserver(keep);
    watch.observe(target.parentElement);
    const stop = () => watch.disconnect();
    const timer = setTimeout(stop, 2000);
    const by = ["wheel", "touchstart", "keydown"] as const;
    for (const e of by) {
      addEventListener(e, stop, { once: true, passive: true });
    }
    return () => {
      stop();
      clearTimeout(timer);
      for (const e of by) {
        removeEventListener(e, stop);
      }
    };
  }, [hash]);
  return (
    <Frame back={{ to: "/", label: "Tasks" }} title="Agents">
      <Part id="activity" label="Activity">
        <Activity />
      </Part>
      <Part id="accounts" label="Accounts">
        <Accounts />
      </Part>
      <Part id="models" label="Models">
        <Models />
      </Part>
      <Part id="defaults" title="Behavior">
        <AgentDefaults />
      </Part>
    </Frame>
  );
}

// A part with no title has its heading in itself (Accounts, with its Add), or none (Activity).
function Part({
  id,
  title,
  label,
  children,
}: {
  id: string;
  title?: string;
  label?: string;
  children: React.ReactNode;
}) {
  return (
    <section
      aria-label={label}
      aria-labelledby={title && `${id}-title`}
      className="flex scroll-mt-6 flex-col gap-4"
      id={id}
    >
      {title ? (
        <h2 className={partTitle} id={`${id}-title`}>
          {title}
        </h2>
      ) : null}
      {children}
    </section>
  );
}

// As the Mac's: the turns by day, each account's (none said on an error).
function Activity() {
  const status = useZero((s) => s.status);
  const [answer, setAnswer] = useState<ActivityAnswer | null>(null);
  useEffect(() => {
    if (status === "ready") {
      zero
        .accountActivity()
        .then(setAnswer, () => setAnswer({ hours: {}, accounts: {} }));
    }
  }, [status]);
  return <ActivityCard answer={answer} />;
}
