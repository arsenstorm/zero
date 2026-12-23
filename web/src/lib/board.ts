import { taskIn } from "./task-path";
import { type BoardRow, type BoardState, type Summary, teamOf } from "./zero";

const NO_SESSION_SUCH_TASK =
  /^No (?<missing>session|such task)\b|\barchived\b/iu;

// What its pill shows: the lead's own state, Offline when it isn't running (BoardRow.shownState).
export function shownState(row: BoardRow): BoardState {
  const own = row.own ?? row.state;
  return row.online === false &&
    (own === "working" || own === "waiting" || own === "inTerminal")
    ? "offline"
    : own;
}

export const workerCount = (n: number) =>
  n === 1 ? "1 worker" : `${n} workers`;

// Whether the page open goes with a task put away (archived): its own page, or one of its workers'.
export function goesWith(path: string, id: string, tasks: Summary[]) {
  const open = taskIn(path);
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
