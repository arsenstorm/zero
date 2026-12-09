import { useLocation } from "@tanstack/react-router";
import { type ReactNode, useContext, useEffect, useState } from "react";
import type { ActivityAnswer } from "../lib/activity";
import { keywordsOf, matches } from "../lib/settings-index";
import { useZero, zero } from "../lib/zero";
import { AgentDefaults, Frame, PartOf, useLit } from "./settings";
import { Accounts, Models } from "./sign-ins";
import { ActivityCard } from "./usage";

// Settings › Agents, and where the rail's usage ring opens: what agents have done, their accounts and models, and how
// they work. Each part an anchor (#activity, #accounts, #models), there from the start so a link lands before the data
// comes.
export function AgentsSettings() {
  // The parts above an anchor grow as their data comes: it's kept at the top until they're drawn (2 s at most), or the
  // user scrolls first.
  useKeptInView();
  return (
    <Frame title="Agents">
      <Part id="activity" label="Activity">
        <Activity />
      </Part>
      <Part id="accounts" label="Accounts">
        <Accounts />
      </Part>
      <Part id="models" label="Models">
        <Models />
      </Part>
      <AgentDefaults />
    </Frame>
  );
}

function useKeptInView() {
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
}

// A part: its heading is in itself (Accounts and Models, with their Add), or none (Activity). The search finds it by
// its name and its words.
function Part({
  id,
  label,
  children,
}: {
  id: string;
  label: string;
  children: ReactNode;
}) {
  const part = useContext(PartOf);
  const lit = useLit(id);
  const match =
    !!part?.query.trim() && matches(part.query, [label, ...keywordsOf(label)]);
  return (
    <section
      aria-label={label}
      className={`flex scroll-mt-6 flex-col gap-4 ${lit ? "lit" : ""}`}
      data-match={match || undefined}
      id={id}
    >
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
