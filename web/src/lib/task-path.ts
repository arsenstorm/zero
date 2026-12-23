// A task's page is /<workspace>/<code>/<name>: the code (zerod's `short`: its machine's character and the task's own code)
// finds the task; the workspace and the name are words only, so an address with either out of date still opens it,
// and the page puts the current words back (lib/task-url.ts). Three segments, so no page of Zero's (one or two) is ever taken
// for a task, nor a workspace's name for a page: the router ranks a page's own words above a task's (task-path.test).
// A task with no code yet (an older zerod's, or not listed) keeps the old address, /t/<id>, which still opens it.
import { type Summary, zero } from "./zero";

// The router writes a param's reserved characters encoded and reads its path back with decodeURI, which leaves them
// so: another machine's task (`<id>@<machine>`) comes as `<id>%40<machine>` unless the router lets `@` stand
// (router.tsx). Decoded here either way.
const OLD_PATH = /^\/t\/(?<task>[^/]+)/u;
export const oldTaskIn = (path: string) => {
  const id = path.match(OLD_PATH)?.[1];
  try {
    return id && decodeURIComponent(id);
  } catch {
    return id;
  }
};

// zerod's letters (urls.rs ALPHABET): no 0, 1, i, l or o.
const CODE = /^[2-9a-hjkmnp-z]{4,8}$/u;
/** The code a task's address carries, if it is one: /<workspace>/<code>/<name>. */
export const codeIn = (path: string) => {
  const [root, , code, name, ...more] = path.split("/");
  return root === "" && name !== undefined && !more.length && CODE.test(code)
    ? code
    : undefined;
};

// Codes zerod resolved for tasks the list doesn't have (archived, moved): by code, the id as this machine names it.
// Forgotten when the page moves to another machine, whose ids differ (lib/relabel.ts).
const resolved = new Map<string, string>();
export const learnCode = (code: string, id: string) => {
  resolved.set(code, id);
};
export const forgetCodes = () => resolved.clear();

/** The task a code finds: a listed task's, else one zerod resolved. */
export const byCode = (code: string, tasks: Summary[] = zero.state.tasks) =>
  tasks.find((t) => t.short === code)?.id ?? resolved.get(code);

/** The id of the task a path opens, if it opens one (by its code, once known). */
export const taskIn = (path: string, tasks?: Summary[]) => {
  const code = codeIn(path);
  return code ? byCode(code, tasks) : oldTaskIn(path);
};
