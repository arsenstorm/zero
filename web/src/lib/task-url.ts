// The address a link to a task takes (lib/task-path.ts has its shape).
import { spaceOf } from "./places";
import { taskIn } from "./task-path";
import { nameOf, zero } from "./zero";

const CAP = 40;
/** Words as an address has them: lowercase ASCII words joined by `-`, accents folded and other letters dropped, cut
 *  at a word under 40 characters. */
export function slug(words: string) {
  const all = words
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/gu, "-")
    .replace(/^-|-$/gu, "");
  if (all.length <= CAP) {
    return all;
  }
  const cut = all.lastIndexOf("-", CAP);
  return cut > 0 ? all.slice(0, cut) : all.slice(0, CAP);
}

type Lists = Parameters<typeof spaceOf>[1];

/** The parts of a task's address: its workspace as the list shows it, its code, its name. None without a code. */
export function taskParts(id: string, lists: Lists = zero.state) {
  const task = lists.tasks.find((t) => t.id === id);
  if (!task?.short) {
    return null;
  }
  const space = spaceOf(id, lists);
  const workspace = lists.workspaces?.find((w) => w.id === space)?.name;
  return {
    space: slug(workspace ?? space ?? "") || "zero",
    code: task.short,
    name: slug(nameOf(task)) || "task",
  };
}

/** Where a link to a task goes, for the router. */
export function taskTo(id: string, lists?: Lists) {
  const params = taskParts(id, lists);
  return params
    ? ({ to: "/$space/$code/$name", params } as const)
    : ({ to: "/t/$id", params: { id } } as const);
}

/** A task's address, as a path. */
export function taskHref(id: string, lists?: Lists) {
  const parts = taskParts(id, lists);
  return parts ? `/${parts.space}/${parts.code}/${parts.name}` : `/t/${id}`;
}

/** The address a task's page should show instead of `path`: an old /t/ link or stale words, once its code is known.
 *  Null: right as it is, or not known yet. */
export function fixedPath(path: string, lists: Lists = zero.state) {
  const id = taskIn(path, lists.tasks);
  if (!id) {
    return null;
  }
  const href = taskHref(id, lists);
  return href !== path && !href.startsWith("/t/") ? href : null;
}
