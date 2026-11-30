import { Link, useRouterState } from "@tanstack/react-router";
import { SquarePen } from "lucide-react";
import { type BoardRow, type BoardState, useZero } from "../lib/zero";
import { StateIcon } from "./StateIcon";

// How urgently each state wants the user (BoardRow.State.urgency): the list's order, newest first within one.
const urgency: Partial<Record<BoardState, number>> = { needsYou: 0, trouble: 1, blocked: 1, working: 2, inTerminal: 2, handed: 3, answered: 4, waiting: 5, done: 9 };
const rank = (row: BoardRow) => urgency[row.own ?? row.state] ?? 8;

export function Sidebar() {
  const rows = useZero((s) => s.rows);
  const workspaces = useZero((s) => s.workspaces);
  const status = useZero((s) => s.status);
  const path = useRouterState({ select: (s) => s.location.pathname });
  const sorted = [...rows].sort((a, b) => rank(a) - rank(b) || (b.at ?? 0) - (a.at ?? 0));
  const name = workspaces.length === 1 ? workspaces[0].name : "Zero";

  return (
    <nav
      aria-label="Tasks"
      className="flex w-full shrink-0 flex-col overflow-hidden pt-[env(safe-area-inset-top)] md:w-72 max-md:group-data-[page=page]/app:hidden"
    >
      <div className="flex h-14 items-center gap-2 px-5">
        <h1 className="truncate text-[15px] font-semibold">{name}</h1>
        {status === "offline" && <span className="ml-auto text-[13px] text-muted">Reconnecting…</span>}
      </div>
      <div className="px-3">
        <Link
          to="/new"
          className={`flex h-10 items-center gap-3 rounded-lg px-3 text-[15px] transition-colors duration-150 hover:bg-hover active:bg-selected md:h-9 md:text-sm ${
            path === "/new" || path === "/" ? "md:bg-selected" : ""
          }`}
        >
          <SquarePen aria-hidden className="size-[17px]" />
          New task
        </Link>
      </div>
      <h2 className="px-6 pt-5 pb-1.5 text-[13px] text-muted">Tasks</h2>
      <ul className="min-h-0 flex-1 overflow-y-auto px-3 pb-[max(12px,env(safe-area-inset-bottom))]">
        {sorted.map((row) => (
          <li key={row.session}>
            <Link
              to="/t/$id"
              params={{ id: row.session }}
              className="flex h-11 items-center gap-3 rounded-lg px-3 text-[15px] transition-colors duration-150 hover:bg-hover active:bg-selected data-[status=active]:bg-selected md:h-9 md:text-sm"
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
