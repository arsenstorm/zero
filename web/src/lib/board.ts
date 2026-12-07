import { type BoardRow, type BoardState, type Summary, teamOf } from "./zero";

const TASK_ID_PATH = /^\/t\/(?<task>[^/]+)/u;
const NO_SESSION_SUCH_TASK =
  /^No (?<missing>session|such task)\b|\barchived\b/iu;

// All tasks (the Mac's BoardView): every task of the workspace at once, Running then Not running.

// What its pill shows: the lead's own state, Offline when it isn't running (BoardRow.shownState).
export function shownState(row: BoardRow): BoardState {
  const own = row.own ?? row.state;
  return row.online === false &&
    (own === "working" || own === "waiting" || own === "inTerminal")
    ? "offline"
    : own;
}

// What a task waits on the user for: an open ask first, then what the agent handed over.
export function needsOf(row: BoardRow) {
  const [first, ...more] = row.asks;
  if (first) {
    return first.title + (more.length ? ` (+${more.length} more)` : "");
  }
  return row.needs ?? null;
}

export const workerCount = (n: number) =>
  n === 1 ? "1 worker" : `${n} workers`;

// Under its title when the tasks run in several places: its folder, and its workers after it.
export function placeLine(row: BoardRow) {
  return [row.place ?? "", workersLine(row)].filter(Boolean).join(" · ");
}
export const workersLine = (row: BoardRow) =>
  row.workers ? workerCount(row.workers) : "";

// The workspace's tasks, every machine's (useLeads places another's here), split as the page shows them; `places` when
// more than one folder.
export function sections(rows: BoardRow[], workspace: string) {
  const here = rows.filter((r) => (r.workspace ?? "zero") === workspace);
  return {
    running: here.filter((r) => r.online !== false),
    offline: here.filter((r) => r.online === false),
    places: new Set(here.map((r) => r.place).filter(Boolean)).size > 1,
  };
}

// Whether the page open goes with a task put away (archived): its own page, or one of its workers'.
export function goesWith(path: string, id: string, tasks: Summary[]) {
  const open = path.match(TASK_ID_PATH)?.[1];
  return (
    !!open && (open === id || teamOf(tasks, id).some((t) => t.id === open))
  );
}

// Archived tasks' search: by name, the spaces around the words typed left out (as Later's, Loops' and Scratchpads').
export function foundIn<T extends { task: string }>(
  archived: T[],
  search: string
) {
  const words = search.trim().toLowerCase();
  return archived.filter((a) => !words || a.task.toLowerCase().includes(words));
}

// Why a task's page can't open it: whether zerod has no such task (archived or saved for later from elsewhere while
// this tab was away), as against a read that failed. zerod says "No session <id>"; the page itself, "it was archived."
export const taskGone = (why: string) => NO_SESSION_SUCH_TASK.test(why);
