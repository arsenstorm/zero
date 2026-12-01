import { Link } from "@tanstack/react-router";
import { Inbox, SquarePen } from "lucide-react";
import { type BoardRow, type BoardState, useZero, waiting } from "../lib/zero";
import { StateIcon } from "./StateIcon";

// How urgently each state wants the user (BoardRow.State.urgency): the list's order, newest first within one.
const urgency: Partial<Record<BoardState, number>> = { needsYou: 0, trouble: 1, blocked: 1, working: 2, inTerminal: 2, handed: 3, answered: 4, waiting: 5, done: 9 };
const rank = (row: BoardRow) => urgency[row.own ?? row.state] ?? 8;

export function Sidebar() {
  const rows = useZero((s) => s.rows);
  const workspaces = useZero((s) => s.workspaces);
  const status = useZero((s) => s.status);
  const asks = useZero((s) => s.asks).filter(waiting).length;
  const sorted = [...rows].sort((a, b) => rank(a) - rank(b) || (b.at ?? 0) - (a.at ?? 0));
  const name = workspaces.length === 1 ? workspaces[0].name : "Zero";

  return (
    <nav
      aria-label="Tasks"
      className="flex w-full shrink-0 flex-col overflow-hidden bg-sidebar pt-[env(safe-area-inset-top)] md:w-[250px] md:border-r md:border-stroke max-md:group-not-has-[[data-home]]/app:hidden"
    >
      <div className="flex h-14 items-center gap-2 px-5">
        <h1 className="truncate text-[15px] font-semibold">{name}</h1>
        {status === "offline" && <span className="ml-auto text-[13px] text-muted">Reconnecting…</span>}
      </div>
      <div className="px-2.5">
        <Link
          to="/new"
          className="flex h-11 items-center gap-3 rounded-lg px-2.5 text-[15px] transition-colors duration-150 hover:bg-hover active:bg-selected md:h-[31px] md:text-sm md:data-[status=active]:bg-selected md:group-has-[[data-home]]/app:bg-selected"
        >
          <SquarePen aria-hidden className="size-[17px]" />
          New task
        </Link>
        <Link
          to="/inbox"
          className="flex h-11 items-center gap-3 rounded-lg px-2.5 text-[15px] transition-colors duration-150 hover:bg-hover active:bg-selected data-[status=active]:bg-selected md:h-[31px] md:text-sm"
        >
          <Inbox aria-hidden className="size-[17px]" />
          <span className="flex-1">Inbox</span>
          {asks > 0 && <span className="text-[13px] text-muted tabular-nums">{asks}</span>}
        </Link>
      </div>
      <h2 className="px-5 pt-5 pb-1.5 text-[13px] text-muted">Tasks</h2>
      <ul className="min-h-0 flex-1 overflow-y-auto px-2.5 pb-[max(12px,env(safe-area-inset-bottom))]">
        {sorted.map((row) => (
          <li key={row.session}>
            <Link
              to="/t/$id"
              params={{ id: row.session }}
              className="flex h-11 items-center gap-3 rounded-lg px-2.5 text-[15px] transition-colors duration-150 hover:bg-hover active:bg-selected data-[status=active]:bg-selected md:h-[31px] md:text-sm"
            >
              <span className="min-w-0 flex-1 truncate" title={row.task}>{row.task}</span>
              <StateIcon state={row.own ?? row.state} />
            </Link>
          </li>
        ))}
        {status === "ready" && !rows.length && (
          <li className="px-3 py-2 text-sm text-muted">No tasks yet. Each task is an agent at work on one thing you asked.</li>
        )}
      </ul>
    </nav>
  );
}
