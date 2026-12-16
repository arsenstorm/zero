import type { IconName } from "../components/ui/icon";
import { zero } from "./zero";

// "Open in": the apps on zerod's machine a task's folder opens in (zerod's openTargets and openIn, c2a09bef), as the
// Mac's menu (OpenIn.swift). zerod lists them in the Mac's order; the page keeps which one was used last. Another
// machine's task opens here over SSH (5810e198), with "copy": its `command` to the clipboard, no op.
export interface OpenTarget {
  command?: string;
  id: string;
  kind: "finder" | "editor" | "xcode" | "terminal" | "copy";
  name: string;
}

export const openIcon: Record<OpenTarget["kind"], IconName> = {
  finder: "folder",
  editor: "code",
  xcode: "code",
  terminal: "terminal",
  copy: "copy",
};

/** The Mac's order: the one used last first, else the first editor; the rest as zerod lists them; a copy always last. */
export function openOrder(
  all: OpenTarget[],
  last: string | null
): OpenTarget[] {
  const targets = all.filter((t) => t.kind !== "copy");
  const copies = all.filter((t) => t.kind === "copy");
  const used = targets.findIndex((t) => t.id === last);
  const at =
    used >= 0
      ? used
      : targets.findIndex((t) => t.kind === "editor" || t.kind === "xcode");
  const ordered =
    at > 0
      ? [targets[at], ...targets.slice(0, at), ...targets.slice(at + 1)]
      : targets;
  return [...ordered, ...copies];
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
// Each task's targets once zerod answered, and the last list any task of each machine had (a machine's apps are much
// the same for every folder; another machine's are its SSH ones): a menu draws at once from these, never waiting.
const known = new Map<string, OpenTarget[]>();
const lastKnown = new Map<string, OpenTarget[]>();
/** The task's targets as known now: its own once read, else the last list read for a task of its machine. */
export const targetsNow = (session: string, machine?: string | null) =>
  known.get(session) ?? lastKnown.get(machine ?? "") ?? [];
export const none: Promise<OpenTarget[]> = Promise.resolve([]);
// Another machine's task waits longer: its first answer reads that machine's address over the link.
export function openTargets(
  session: string,
  wait = 300,
  machine?: string | null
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
        lastKnown.set(machine ?? "", targets);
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
