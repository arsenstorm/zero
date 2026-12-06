import type { IconName } from "../components/ui/icon";
import { zero } from "./zero";

// "Open in": the apps on zerod's machine a task's folder opens in (zerod's openTargets and openIn, c2a09bef), as the
// Mac's menu (OpenIn.swift). zerod lists them in the Mac's order; the page keeps which one was used last.
export interface OpenTarget {
  id: string;
  kind: "finder" | "editor" | "xcode" | "terminal";
  name: string;
}

export const openIcon: Record<OpenTarget["kind"], IconName> = {
  finder: "folder",
  editor: "code",
  xcode: "code",
  terminal: "terminal",
};

/** The Mac's order: the one used last first, else the first editor; the rest as zerod lists them. */
export function openOrder(
  targets: OpenTarget[],
  last: string | null
): OpenTarget[] {
  const used = targets.findIndex((t) => t.id === last);
  const at =
    used >= 0
      ? used
      : targets.findIndex((t) => t.kind === "editor" || t.kind === "xcode");
  return at > 0
    ? [targets[at], ...targets.slice(0, at), ...targets.slice(at + 1)]
    : targets;
}

const lastKey = "zero.openIn";
export const lastOpenIn = () => localStorage.getItem(lastKey);

/** Opens the task's folder in one of its targets, kept as the last one used. */
export function openIn(session: string, target: OpenTarget) {
  localStorage.setItem(lastKey, target.id);
  return zero.call("openIn", { session, name: target.id });
}

// Each task's targets as first read, kept while the page is open: its menu draws whole, "Open in" in its place, with no
// row that comes or goes after. A zerod without the op, one that refuses, or nothing to open in: none, and nothing said.
// ponytail: read once per task and page; an editor installed since shows after a reload (the Mac's: after a restart).
const read = new Map<string, Promise<OpenTarget[]>>();
// Each task's targets once zerod answered, and the last list any task had (a machine's apps are much the same for
// every folder): a menu draws at once from these, never waiting on the answer.
const known = new Map<string, OpenTarget[]>();
let lastKnown: OpenTarget[] = [];
/** The task's targets as known now: its own once read, else the last list read for any task. */
export const targetsNow = (session: string) => known.get(session) ?? lastKnown;
export const none: Promise<OpenTarget[]> = Promise.resolve([]);
export function openTargets(
  session: string,
  wait = 300
): Promise<OpenTarget[]> {
  const kept = read.get(session);
  if (kept) {
    return kept;
  }
  // An answer that doesn't come doesn't hold the menu: none this time, asked again the next.
  let answered = false;
  const late = new Promise<OpenTarget[]>((resolve) =>
    setTimeout(() => {
      if (!answered) {
        read.delete(session);
      }
      resolve([]);
    }, wait)
  );
  const asked = zero.call("openTargets", { session }).then(
    (list) => {
      const targets = Array.isArray(list) ? (list as OpenTarget[]) : [];
      known.set(session, targets);
      if (targets.length) {
        lastKnown = targets;
      }
      return targets;
    },
    () => []
  );
  const first = Promise.race([
    asked.finally(() => {
      answered = true;
      return answered;
    }),
    late,
  ]);
  read.set(session, first);
  return first;
}
