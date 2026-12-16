// Task ids are relative to the machine the page is on: its own tasks plain, every other machine's `<id>@<short>`
// (federation.rs). When the page moves to another machine (failover), what it keeps by task id follows: the old
// machine's plain ids gain `@<old short>`, the new machine's lose `@<new short>`, the rest stay.

import { taskIn } from "./task-path";

type Store = Pick<
  Storage,
  "getItem" | "setItem" | "removeItem" | "key" | "length"
>;

const DRAFT = "zero.draft.";
const TASK_PAGE = /^\/t\/[^/]+/u;
const IMAGES = ".images";

/** A machine's short id: its Noise key's first 4 bytes, in hex (federation's). */
export const shortOf = (key: string) =>
  [...atob(key).slice(0, 4)]
    .map((c) => c.charCodeAt(0).toString(16).padStart(2, "0"))
    .join("");

/** A task id as the new machine names it. */
export function moveId(id: string, from: string, to: string) {
  const at = id.lastIndexOf("@");
  if (at < 0) {
    return `${id}@${from}`;
  }
  return id.slice(at + 1) === to ? id.slice(0, at) : id;
}

const json = (store: Store, key: string) => {
  try {
    return JSON.parse(store.getItem(key) ?? "null") as unknown;
  } catch {
    return null;
  }
};

/** Every kept task id moved from machine `from` to `to` (their shorts): places, opened rows, drafts, scroll places.
 *  Gives the path the page should show for `path`. */
export function relabel(store: Store, from: string, to: string, path: string) {
  const move = (id: string) => moveId(id, from, to);
  const places = json(store, "zero.places");
  if (places && typeof places === "object") {
    store.setItem(
      "zero.places",
      JSON.stringify(
        Object.fromEntries(
          Object.entries(places).map(([w, id]) => [w, move(String(id))])
        )
      )
    );
  }
  const opened = json(store, "zero.opened");
  if (Array.isArray(opened)) {
    store.setItem("zero.opened", JSON.stringify(opened.map(String).map(move)));
  }
  const scrolled = json(store, "zero.scrollPlaces");
  if (Array.isArray(scrolled)) {
    store.setItem(
      "zero.scrollPlaces",
      JSON.stringify(
        scrolled.map((row) =>
          Array.isArray(row) ? [move(String(row[0])), ...row.slice(1)] : row
        )
      )
    );
  }
  const drafts = Array.from({ length: store.length }, (_, i) => store.key(i))
    .filter((k): k is string => !!k?.startsWith(DRAFT))
    .map((k) => {
      const images = k.endsWith(IMAGES);
      const id = k.slice(DRAFT.length, images ? -IMAGES.length : undefined);
      return [
        k,
        `${DRAFT}${move(id)}${images ? IMAGES : ""}`,
        store.getItem(k),
      ];
    });
  for (const [was] of drafts) {
    store.removeItem(was as string);
  }
  for (const [, now, text] of drafts) {
    store.setItem(now as string, text ?? "");
  }
  const task = taskIn(path);
  return task ? path.replace(TASK_PAGE, `/t/${move(task)}`) : path;
}
