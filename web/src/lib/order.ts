import { useSyncExternalStore } from "react";
import {
  type BoardRow,
  errorText,
  type Summary,
  workersOf,
  zero,
} from "./zero";

// The sidebar's list as it stands: what is folded or opened and which machine's, kept in this browser and shared, so
// a task's top bar steps through the same rows in the same order (sidebar.tsx, top-bar.tsx).

// Newest first: ids grow with time.
const newest = (a: BoardRow, b: BoardRow) => b.session.localeCompare(a.session);
// As the user dragged them (`order`: the workspace's leads, top to bottom); one never dragged on top, newest first.
// Never by state or by which task is open, so a row moves only when the user drags it, and one archived only leaves
// its gap, closed by the rows below.
export const byOrder =
  (order: string[] = []) =>
  (a: BoardRow, b: BoardRow) =>
    // Not in it: -1, so on top.
    order.indexOf(a.session) - order.indexOf(b.session) || newest(a, b);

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
// A worker's drag held among its own rows: `y` no further than its first or last place, as it goes to no other lead.
export const heldIn = (heights: number[], from: number, y: number) => {
  const sum = (some: number[]) => some.reduce((n, h) => n + h, 0);
  return Math.max(
    -sum(heights.slice(0, from)),
    Math.min(y, sum(heights.slice(from + 1)))
  );
};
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
 * picked, in the workspace's order as one list.
 */
export const leadsHere = (
  rows: BoardRow[],
  workspace: string,
  order: string[] = [],
  machine: string | null = null
): BoardRow[] =>
  rows
    .filter(
      (r) => (r.workspace ?? "zero") === workspace && onMachine(r, machine)
    )
    .sort(byOrder(order));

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
  // The workspace's tasks as dragged (its `tasks`): its leads, and each one's workers.
  order?: string[];
}): string[] {
  const ids: string[] = [];
  const under = (parent: string, depth: number) => {
    const all = o.view.opened.has(parent);
    for (const w of workersOf(o.tasks, parent, o.order)) {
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
  leadsHere(o.rows, o.workspace, o.order, o.view.machine).forEach(add);
  return ids;
}

// The view itself: one copy for the page, read from this browser once, written back on each change.
export interface View {
  // The machine the list is narrowed to ("here" this one, else another's key); null, every machine.
  machine: string | null;
  opened: Set<string>;
}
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
const none: View = {
  opened: new Set(),
  machine: null,
};
let view: View | null = null;
const listeners = new Set<() => void>();
const current = () => {
  view ??= stored
    ? {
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
// The workspace's list after a drag of `ids` (its leads, or one task's workers, as now arranged): the rest keep their
// places among themselves, which is all their order is read by.
export const withOthers = (ids: string[], kept: string[] = []) => [
  ...ids,
  ...kept.filter((id) => !ids.includes(id)),
];
// A drag let go: `ids` as now arranged, kept by zerod in the workspace's one list (`arrangeTasks`, its `tasks`, shared
// with every browser and shown at once).
export const arrange = (workspace: string, ids: string[]) =>
  zero
    .call("arrangeTasks", {
      workspace,
      sessions: withOthers(
        ids,
        zero.state.workspaces.find((w) => w.id === workspace)?.tasks
      ),
    })
    .catch((e) => zero.fail(`Zero couldn't keep the order: ${errorText(e)}`));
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
// since at its end. `dragged`: the order the user had dragged them in; dragged again since, it is begun anew.
export type Walk = { order: string[]; at: string; dragged?: string } | null;
export function walked(kept: Walk, live: string[], id: string): string[] {
  if (kept?.at !== id || !live.includes(id)) {
    return live;
  }
  const still = kept.order.filter((t) => live.includes(t));
  return [...still, ...live.filter((t) => !still.includes(t))];
}
// The walk as a task opens: kept when stepped to (or still open), else begun from the live list, once it lists the task.
export const begun = (
  kept: Walk,
  live: string[],
  id: string,
  dragged?: string
): Walk => {
  if ((kept?.at !== id || kept.dragged !== dragged) && live.includes(id)) {
    return { order: live, at: id, dragged };
  }
  return kept;
};
