import type { BoardRow, BoardState } from "./zero";

// All tasks (the Mac's BoardView): every task of the workspace at once, Running then Not running.

// What its pill shows: the lead's own state, Offline when it isn't running (BoardRow.shownState).
export function shownState(row: BoardRow): BoardState {
  const own = row.own ?? row.state;
  return row.online === false && (own === "working" || own === "waiting" || own === "inTerminal") ? "offline" : own;
}

// A title's first line, "…" after it when more lines follow, as the sidebar cuts it.
export function firstLine(text: string) {
  const lines = text.split(/\r?\n/).filter((l) => l.trim());
  return (lines[0] ?? "") + (lines.length > 1 ? "…" : "");
}

// What a task waits on the user for: an open ask first, then what the agent handed over.
export function needsOf(row: BoardRow) {
  const [first, ...more] = row.asks;
  if (first) return first.title + (more.length ? ` (+${more.length} more)` : "");
  return row.needs ?? null;
}

const workersOf = (n: number) => (n === 1 ? "1 worker" : `${n} workers`);

// Under its title when the tasks run in several places: its folder, and its workers after it.
export function placeLine(row: BoardRow) {
  return [row.place ?? "", row.workers ? workersOf(row.workers) : ""].filter(Boolean).join(" · ");
}
export const workersLine = (row: BoardRow) => (row.workers ? workersOf(row.workers) : "");

// The workspace's own tasks (not another Mac's), split as the page shows them; `places` when more than one folder.
export function sections(rows: BoardRow[], workspace: string) {
  const here = rows.filter((r) => !r.device && (r.workspace ?? "zero") === workspace);
  return {
    running: here.filter((r) => r.online !== false),
    offline: here.filter((r) => r.online === false),
    places: new Set(here.map((r) => r.place).filter(Boolean)).size > 1,
  };
}
