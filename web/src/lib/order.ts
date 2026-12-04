import { useSyncExternalStore } from "react";
import type { Machine } from "./network";
import {
  type BoardRow,
  type BoardState,
  type Summary,
  workersOf,
} from "./zero";

// The sidebar's list as it stands: its sort and what is folded or opened, kept in this browser and shared, so a task's
// top bar steps through the same rows in the same order (sidebar.tsx, top-bar.tsx).

export type Sort = "state" | "name";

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
// By name as the Finder does: "Task 2" before "Task 10".
export const byOrder = (sort: Sort) => (a: BoardRow, b: BoardRow) =>
  sort === "name"
    ? a.task.localeCompare(b.task, undefined, { numeric: true })
    : rank(a) - rank(b) || (b.at ?? 0) - (a.at ?? 0);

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
/** This machine's leads in the workspace shown, sorted, the open task's lead held in place. */
export function leadsHere(
  rows: BoardRow[],
  workspace: string,
  sort: Sort,
  lead: string | null | undefined
): BoardRow[] {
  const here = rows
    .filter((r) => !r.device && (r.workspace ?? "zero") === workspace)
    .sort(byOrder(sort));
  held = holdOf(
    held,
    here.map((r) => r.session),
    lead
  );
  return heldAt(here, held);
}

// The rows top to bottom, with the rail (a wider screen): this machine's leads in the workspace shown, then each other
// machine's, place by place; a lead's workers under it when shown (opened, or holding the open task). A folded machine's
// rows are out. A worker's worker has no row (its holder shows it), so it isn't in the list.
export function taskOrder(o: {
  rows: BoardRow[];
  tasks: Summary[];
  others: Machine[];
  workspace: string;
  view: View;
  // The open task's lead: its workers show while it is open.
  holding?: string | null;
  // The lead whose row is held in place: the open task's own, or its lead's.
  lead?: string | null;
}): string[] {
  const by = byOrder(o.view.sort);
  const ids: string[] = [];
  const add = (row: BoardRow) => {
    ids.push(row.session);
    if (o.view.opened.has(row.session) || o.holding === row.session) {
      for (const w of workersOf(o.tasks, row.session)) {
        ids.push(w.id);
      }
    }
  };
  if (!(o.others.length && o.view.folded.has("here"))) {
    leadsHere(o.rows, o.workspace, o.view.sort, o.lead).forEach(add);
  }
  for (const mac of o.others) {
    if (!o.view.folded.has(mac.key)) {
      for (const place of mac.places) {
        [...place.leads].sort(by).forEach(add);
      }
    }
  }
  return ids;
}

// The view itself: one copy for the page, read from this browser once, written back on each change.
export interface View {
  folded: Set<string>;
  opened: Set<string>;
  sort: Sort;
}
const SORT = "zero.sort";
// Leads whose workers the user opened; the rest stay folded, new ones included.
const OPENED = "zero.opened";
// The machines whose tasks the user folded away ("here" for this one).
const FOLDED = "zero.folded";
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
const none: View = { sort: "state", opened: new Set(), folded: new Set() };
let view: View | null = null;
const listeners = new Set<() => void>();
const current = () => {
  view ??= stored
    ? {
        sort: localStorage.getItem(SORT) === "name" ? "name" : "state",
        opened: readSet(OPENED),
        folded: readSet(FOLDED),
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

export const useView = () =>
  useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    current,
    () => none
  );
export const setSort = (sort: Sort) => {
  localStorage.setItem(SORT, sort);
  return change({ ...current(), sort });
};
export const toggleOpened = (lead: string) =>
  change({ ...current(), opened: flip(current().opened, lead, OPENED) });
export const toggleFolded = (key: string) =>
  change({ ...current(), folded: flip(current().folded, key, FOLDED) });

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
