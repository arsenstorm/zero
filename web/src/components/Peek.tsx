import type { ReactNode } from "react";
import { plain } from "./plain";
import { Icon, type IconName } from "./ui/icon";
import type { BoardState, Waiting } from "../lib/zero";
import { StatePill } from "./StateIcon";

// What a sidebar row's card shows: the task's name and state, where it is, what it handed the user, its open asks.
export type Seen = {
  title: string;
  state: BoardState;
  // What its workers call for beyond its own state: "1 worker needs you".
  calling?: string | null;
  now?: string | null;
  needs?: string | null;
  asks: Waiting[];
};

// The Mac's TaskPeek: beside the sidebar, at the row's top, while the pointer rests on it (a pointer's only: touch
// has none). Drawn in place, at once.
export function Peek({ seen, top }: { seen: Seen; top: number }) {
  const below = top > innerHeight - 260;
  return (
    <div
      data-peek
      aria-hidden
      style={below ? { bottom: Math.max(8, innerHeight - top - 31) } : { top }}
      className="pointer-events-none fixed left-[calc(var(--sidebar-width)+56px)] z-30 flex w-[300px] flex-col gap-2 rounded-xl border border-stroke bg-composer px-3.5 py-3 shadow-card max-md:hidden"
    >
      <div className="flex items-start gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="truncate text-[13.5px] font-semibold">{plain(seen.title)}</span>
          {seen.calling && <span className="text-[11.5px] text-muted">{seen.calling}</span>}
        </div>
        <StatePill state={seen.state} />
      </div>
      {seen.state === "handed" && seen.needs ? (
        <p className="line-clamp-3 text-[12.5px] text-muted">For you: {plain(seen.needs)}</p>
      ) : (
        <>
          {seen.now && <p className="line-clamp-3 text-[12.5px] text-muted">{plain(seen.now)}</p>}
          {seen.needs && (
            <Line icon="hand-3">For you: {plain(seen.needs)}</Line>
          )}
        </>
      )}
      {seen.asks.slice(0, 3).map((ask) => (
        <Line key={ask.id} icon={ask.kind === "run" ? "terminal" : "circle-question"} mono={ask.kind === "run" && !!ask.command}>
          {ask.kind === "run" && ask.command ? ask.command : plain(ask.title)}
        </Line>
      ))}
      {seen.asks.length > 3 && <span className="text-[11.5px] text-faint">and {seen.asks.length - 3} more asks</span>}
    </div>
  );
}

function Line({ icon, mono, children }: { icon: IconName; mono?: boolean; children: ReactNode }) {
  return (
    <span className="flex items-center gap-1.5 text-[12.5px] text-muted">
      <Icon name={icon} className="size-3.5" />
      <span className={`truncate ${mono ? "font-mono text-[12px]" : ""}`}>{children}</span>
    </span>
  );
}
