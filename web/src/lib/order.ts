import { useSyncExternalStore } from "react";
import {
  type BoardRow,
  type BoardState,
  errorText,
  type Summary,
  workersOf,
  zero,
} from "./zero";

// The sidebar's list as it stands: its sort and what is folded or opened, kept in this browser and shared, so a task's
// top bar steps through the same rows in the same order (sidebar.tsx, top-bar.tsx).

// "manual": as the user dragged them (the Mac's "Manual (drag to arrange)"), per workspace.
export type Sort = "state" | "name" | "manual";

// zerod's own order of the states (board.rs `State`, most urgent first), which the Mac's list shows as sent; newest
// first within one. Sorted here too, so a row the page guessed (a task just started, an ask just answered) is in place
// before zerod's board comes.
const states: BoardState[] = [
  "needsYou",
  "trouble",
  "blocked",
  "working",
  "inTerminal",
  "handed",
  "answered",
  "waiting",
  "paused",
  "read",
  "done",
  "idle",
  "offline",
];
// By the team's state: a lead whose worker needs the user rises, though its own icon shows its own (board.rs `state`).
const rank = (row: BoardRow) => states.indexOf(row.state);
// Newest first: ids grow with time.
const newest = (a: BoardRow, b: BoardRow) => b.session.localeCompare(a.session);
// By name as the Finder does: "Task 2" before "Task 10". Manual: as `order` has them (the dragged leads, top to
// bottom); one never dragged on top, newest first, never by state, so a row doesn't move as it comes to need the user
// (the Mac's `BoardRow.sorted`).
export const byOrder =
  (sort: Sort, order: string[] = []) =>
  (a: BoardRow, b: BoardRow) => {
    if (sort === "name") {
      return a.task.localeCompare(b.task, undefined, { numeric: true });
    }
    if (sort === "manual") {
      // Not in it: -1, so on top.
      return (
        order.indexOf(a.session) - order.indexOf(b.session) || newest(a, b)
      );
    }
    return rank(a) - rank(b) || (b.at ?? 0) - (a.at ?? 0);
  };

// Where a lead dragged by `y` px from `from` lands: past each lead whose middle it has crossed (the Mac's `dropIndex`).
// `heights`: each lead's, its workers' rows included, top to bottom. One way only: the Mac's walks back up after going
// down (what is left goes below 0 past a tall row), so a row dragged past one taller than twice its own snapped back.
export function dropAt(heights: number[], from: number, y: number): number {
  let to = from;
  let left = Math.abs(y);
  const step = y < 0 ? -1 : 1;
  while (
    left > 0 &&
    heights[to + step] !== undefined &&
    left > heights[to + step] / 2
  ) {
    left -= heights[to + step];
    to += step;
  }
  return to;
}
// How far the lead at `i` makes way while the one at `from` would land at `to`: by the dragged one's height.
export function makeWay(i: number, from: number, to: number, height: number) {
  if (from < to && i > from && i <= to) {
    return -height;
  }
  if (to < from && i >= to && i < from) {
    return height;
  }
  return 0;
}

// The open task's row held where it was when it was opened (the Mac's `BoardRow.kept`): reading it turns Replied to
// Read, which re-sorts it, and the row just clicked moved away under the pointer. `id`: its lead, so a worker opened
// under it keeps the hold. It takes its own place once another task opens.
export type Held = { id: string; index: number } | null;
export function holdOf(
  was: Held,
  ids: string[],
  lead: string | null | undefined
): Held {
  if (!lead) {
    return null;
  }
  if (was?.id === lead) {
    return was;
  }
  const index = ids.indexOf(lead);
  return index < 0 ? null : { id: lead, index };
}
export function heldAt<T extends { session: string }>(
  rows: T[],
  holding: Held
): T[] {
  const from = holding ? rows.findIndex((r) => r.session === holding.id) : -1;
  if (!holding || from < 0 || from === holding.index) {
    return rows;
  }
  const out = [...rows];
  const [row] = out.splice(from, 1);
  out.splice(Math.min(holding.index, out.length), 0, row);
  return out;
}
// The hold under way, one for the page: the sidebar and the top bar's steps list the same rows.
let held: Held = null;
// Whether the page went anywhere since it loaded (__root): only a task opened then is held. The one open as it loads
// had no click, and its rows come in over a moment (another machine's after this one's), so its first place isn't
// its place.
let wentOn = false;
export const pageMoved = () => {
  wentOn = true;
};
interface OnMachine {
  device?: string | null;
  session: string;
}
/** Sessions by machine, as zerod forwards a list only when all of it is one machine's: in the order first met. */
export function perMachine(rows: OnMachine[]): string[][] {
  const groups = new Map<string, string[]>();
  for (const { session, device } of rows) {
    groups.set(device ?? "", [...(groups.get(device ?? "") ?? []), session]);
  }
  return [...groups.values()];
}
/** The tasks `row` can be introduced to: zerod pairs two of one machine, or one here with another machine's. */
export const pairable = <T extends OnMachine>(rows: T[], row: OnMachine) =>
  rows.filter(
    (r) =>
      r.session !== row.session &&
      (!(row.device && r.device) || r.device === row.device)
  );
/** Whether a lead runs on the machine the list is narrowed to: "here" this one, else another's key; null, any. */
export const onMachine = (row: BoardRow, machine: string | null) =>
  !machine || (machine === "here" ? !row.device : row.device === machine);
/**
 * Every machine's leads in the workspace shown (useLeads: another machine's in its workspace here), on the machine
 * picked, sorted as one list, the open task's lead held in place.
 */
export function leadsHere(
  rows: BoardRow[],
  workspace: string,
  sort: Sort,
  lead: string | null | undefined,
  order: string[] = [],
  machine: string | null = null
): BoardRow[] {
  const here = rows
    .filter(
      (r) => (r.workspace ?? "zero") === workspace && onMachine(r, machine)
    )
    .sort(byOrder(sort, order));
  held = wentOn
    ? holdOf(
        held,
        here.map((r) => r.session),
        lead
      )
    : null;
  return heldAt(here, held);
}

// The rows top to bottom, with the rail (a wider screen): every machine's leads in the workspace shown (useLeads), as
// the sidebar lists them; a task's workers under it when opened (at any depth), or, folded, only those on the way to
// the open task.
export function taskOrder(o: {
  rows: BoardRow[];
  tasks: Summary[];
  workspace: string;
  view: View;
  // The worker rows from the open task's lead down to it (placeOf): folded, they still show.
  path?: string[];
  // The lead whose row is held in place: the open task's own, or its lead's.
  lead?: string | null;
  // The workspace's leads as dragged (its `tasks`), for the Manual sort.
  order?: string[];
}): string[] {
  const ids: string[] = [];
  const under = (parent: string, depth: number) => {
    const all = o.view.opened.has(parent);
    for (const w of workersOf(o.tasks, parent)) {
      if ((all || o.path?.includes(w.id)) && depth < 50) {
        ids.push(w.id);
        under(w.id, depth + 1);
      }
    }
  };
  const add = (row: BoardRow) => {
    ids.push(row.session);
    under(row.session, 0);
  };
  leadsHere(
    o.rows,
    o.workspace,
    o.view.sort,
    o.lead,
    o.order,
    o.view.machine
  ).forEach(add);
  return ids;
}

// The view itself: one copy for the page, read from this browser once, written back on each change.
export interface View {
  // The machine the list is narrowed to ("here" this one, else another's key); null, every machine.
  machine: string | null;
  opened: Set<string>;
  sort: Sort;
}
const SORT = "zero.sort";
// Leads whose workers the user opened; the rest stay folded, new ones included.
const OPENED = "zero.opened";
// The machine picked in the Tasks menu. ("zero.folded", the machines once folded away, is no longer read.)
const MACHINE = "zero.machine";
const stored = typeof localStorage !== "undefined";
const readSet = (key: string) => {
  try {
    return new Set<string>(
      stored ? JSON.parse(localStorage.getItem(key) ?? "[]") : []
    );
  } catch {
    return new Set<string>();
  }
};
const sorts: Sort[] = ["state", "name", "manual"];
const none: View = {
  sort: "state",
  opened: new Set(),
  machine: null,
};
let view: View | null = null;
const listeners = new Set<() => void>();
const current = () => {
  view ??= stored
    ? {
        sort: sorts.find((s) => s === localStorage.getItem(SORT)) ?? "state",
        opened: readSet(OPENED),
        machine: localStorage.getItem(MACHINE),
      }
    : none;
  return view;
};
const change = (next: View) => {
  view = next;
  for (const l of listeners) {
    l();
  }
};
const flip = (set: Set<string>, id: string, key: string) => {
  const next = new Set(set);
  if (!next.delete(id)) {
    next.add(id);
  }
  localStorage.setItem(key, JSON.stringify([...next]));
  return next;
};

/** The view's changes heard, outside React too (lib/mac-only's Dock list, with `viewNow`). */
export const onView = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};
export const viewNow = current;
/** Read from storage again: the opened rows were rewritten under it (lib/relabel.ts, a machine change). */
export const rereadView = () => {
  view = null;
  change(current());
};
export const useView = () => useSyncExternalStore(onView, current, () => none);
export const setSort = (sort: Sort) => {
  localStorage.setItem(SORT, sort);
  return change({ ...current(), sort });
};
// A drag let go: the workspace's leads as now arranged, kept by zerod (`arrangeTasks`, its `tasks`, shared with every
// browser and shown at once), and the sort Manual from then on, in this browser as the Mac's. The open task's hold is
// let go, so the row dropped stays where it was put.
export const arrange = (workspace: string, sessions: string[]) => {
  zero
    .call("arrangeTasks", { workspace, sessions })
    .catch((e) => zero.fail(`Zero couldn't keep the order: ${errorText(e)}`));
  held = null;
  return setSort("manual");
};
export const toggleOpened = (lead: string) =>
  change({ ...current(), opened: flip(current().opened, lead, OPENED) });
export const setMachine = (machine: string | null) => {
  if (machine) {
    localStorage.setItem(MACHINE, machine);
  } else {
    localStorage.removeItem(MACHINE);
  }
  return change({ ...current(), machine });
};

// A drag with the list narrowed to one machine arranges the leads shown: they take, in their new order, the places
// they held among all the workspace's leads, so the others keep theirs.
export function arranged(all: string[], shown: string[]): string[] {
  const moved = [...shown];
  const out = all.map((id) =>
    shown.includes(id) ? (moved.shift() ?? id) : id
  );
  return [...out, ...moved];
}

// Stepping through the list (⌥↓ and ⌥↑, the top bar's arrows): the order as it stood when the task open was opened. A
// task opened is marked seen and its row moves in the live list (Replied, read, ranks under Replied, unread); going on
// from its new place passed tasks over or ended the walk at once. `kept`: the order taken as a task opened (`begun`) or
// stepped to, and that task; it holds while that task is the one open, without the tasks gone since and with those new
// since at its end.
export type Walk = { order: string[]; at: string } | null;
export function walked(kept: Walk, live: string[], id: string): string[] {
  if (kept?.at !== id || !live.includes(id)) {
    return live;
  }
  const still = kept.order.filter((t) => live.includes(t));
  return [...still, ...live.filter((t) => !still.includes(t))];
}
// The walk as a task opens: kept when stepped to (or still open), else begun from the live list, once it lists the task.
export const begun = (kept: Walk, live: string[], id: string): Walk => {
  if (kept?.at !== id && live.includes(id)) {
    return { order: live, at: id };
  }
  return kept;
};
