// Each workspace keeps its last place: the task the user last had open in it, or New task. Kept in this browser, by
// workspace id. Picking a workspace goes there; the workspace shown follows the page open (a task's own, or the one
// its history entry carries), so Back returns to both. Inbox, Settings and Agents belong to no workspace: they stay
// as they are, and keep nothing.
import { useNavigate, useRouter, useRouterState } from "@tanstack/react-router";
import { useLayoutEffect, useRef } from "react";
import { homeOf } from "./network";
import {
  type BoardRow,
  placeOf,
  type Summary,
  useZero,
  type Workspace,
  zero,
} from "./zero";

const TASK_ID_PATH = /^\/t\/(?<task>[^/]+)/u;

declare module "@tanstack/react-router" {
  interface HistoryState {
    // The workspace shown with this entry, where its address names none (New task).
    workspace?: string;
  }
}

export type Kept = Record<string, string>;
interface Lists {
  macSpaces?: Record<string, Workspace[]>;
  rows: BoardRow[];
  tasks: Summary[];
  workspaces?: Workspace[];
}

// A task's workspace: its lead's row's; another machine's, the one it is listed in here (lib/network.ts homeOf). None
// for one not on the board (archived, saved for later, not read yet, or its machine away).
export function spaceOf(
  id: string,
  { tasks, rows, workspaces = [], macSpaces = {} }: Lists
): string | null {
  const lead = placeOf(tasks, id)?.lead ?? id;
  const row = rows.find((r) => r.session === lead);
  if (!row) {
    return null;
  }
  return row.device
    ? homeOf(row.workspace, macSpaces[row.device], workspaces)
    : (row.workspace ?? "zero");
}

const task = (path: string) => path.match(TASK_ID_PATH)?.[1];
// New task's pages: the workspace's place when no task is.
const fresh = (path: string) => path === "/" || path === "/new";
// What a page does to its workspace's kept place: a task takes it; New task clears it. A phone's "/" is the tasks'
// list, where the workspace is picked: it keeps what was, or no workspace there would ever open its task.
export function placeAt(
  path: string,
  phone: boolean
): { task: string } | "new" | null {
  const open = task(path);
  if (open) {
    return { task: open };
  }
  return path === "/new" || (path === "/" && !phone) ? "new" : null;
}

// Where picking a workspace goes: null, nowhere (it's shown, at its task or New task); else its kept task while that
// is still on the board and still its own, else New task. A kept task that isn't there is passed over, not forgotten.
export function whereTo(
  picked: string,
  here: { workspace: string; path: string },
  given: Kept,
  lists: Lists
): { task: string } | "new" | null {
  const open = task(here.path);
  if (
    picked === here.workspace &&
    (fresh(here.path) || (open && spaceOf(open, lists) === picked))
  ) {
    return null;
  }
  const last = given[picked];
  return last && spaceOf(last, lists) === picked ? { task: last } : "new";
}

const KEY = "zero.places";
export const kept = (): Kept => {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}") ?? {};
  } catch {
    return {};
  }
};
function keep(workspace: string, id: string | null) {
  const { [workspace]: was, ...rest } = kept();
  if ((was ?? null) !== id) {
    localStorage.setItem(
      KEY,
      JSON.stringify(id ? { ...rest, [workspace]: id } : rest)
    );
  }
}

// A workspace picked (the rail, a phone's selector): one history entry, to its kept place. The workspace shown changes
// as that page comes (usePlaces), never before it: no task of another workspace beside the new one's list.
export function pick(
  navigate: ReturnType<typeof useNavigate>,
  path: string,
  workspace: string
) {
  const to = whereTo(
    workspace,
    { workspace: zero.state.workspace, path },
    kept(),
    zero.state
  );
  if (!to) {
    return;
  }
  if (to === "new") {
    navigate({ to: "/", state: { workspace } });
  } else {
    navigate({ to: "/t/$id", params: { id: to.task }, state: { workspace } });
  }
}
export function usePick() {
  const navigate = useNavigate();
  const path = useRouterState({ select: (s) => s.location.pathname });
  return (workspace: string) => pick(navigate, path, workspace);
}

// Once, in the app as drawn (mounted, paired: before that the router holds "/" whatever the address). As a page
// comes: the workspace shown becomes its task's own (a link, a notification, Back), else the one its entry carries; the place is kept for that workspace; and New task's entry is marked with the
// workspace shown (New task's own picker changes it in place), so Back and a reload return to it.
export function Places() {
  // The page drawn, not the one still loading: the list changes with the page, not ahead of it.
  const at = useRouterState({
    select: (s) => s.resolvedLocation ?? s.location,
  });
  const current = useZero((s) => s.workspace);
  const open = task(at.pathname);
  const own = useZero((s) => (open ? spaceOf(open, s) : null));
  const router = useRouter();
  const seen = useRef<string | undefined>(undefined);
  const entry = at.state.__TSR_key ?? at.href;
  const marked = at.state.workspace;
  useLayoutEffect(() => {
    const arrived = seen.current !== entry;
    seen.current = entry;
    const shown = own ?? (arrived && !open ? marked : undefined);
    if (shown && shown !== current) {
      return zero.showWorkspace(shown);
    }
    if (open) {
      if (own) {
        keep(own, open);
      }
      return;
    }
    if (!fresh(at.pathname)) {
      return;
    }
    if (
      placeAt(at.pathname, matchMedia("(max-width: 767px)").matches) === "new"
    ) {
      keep(current, null);
    }
    // Not while another page is on its way: the mark is this entry's, not the next one's.
    if (marked !== current && router.state.location.href === at.href) {
      router.navigate({
        to: at.pathname as "/",
        replace: true,
        search: true,
        hash: true,
        resetScroll: false,
        state: (s) => ({ ...s, workspace: current }),
      });
    }
  }, [entry, own, current, open, marked, at.pathname, at.href, router]);
  return null;
}
