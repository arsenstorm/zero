// Where each task was left, read up its page (the Mac's ScrollMemory): its first row in view (an item's id) and how far
// under the page's top it was; none at its end. Kept in this browser across reloads, for the last KEPT tasks left: held
// in memory as the page scrolls, written as the page is hidden or left. Written over what another tab wrote, only the
// tasks this one moved in change.
export interface Place {
  at: number;
  id: string;
}
type Row = [task: string, id: string, at: number];
type Store = Pick<Storage, "getItem" | "setItem">;
const KEY = "zero.scrollPlaces";
export const KEPT = 50;

export function scrollPlaces(store: () => Store | undefined) {
  const read = () => {
    const places = new Map<string, Place>();
    try {
      const rows: unknown = JSON.parse(store()?.getItem(KEY) ?? "[]");
      for (const row of Array.isArray(rows) ? rows : []) {
        const [task, id, at] = row as Row;
        if (typeof task === "string" && typeof id === "string") {
          places.set(task, { id, at: Number(at) || 0 });
        }
      }
    } catch {
      // Unreadable or no storage (a server, storage blocked): nothing kept.
    }
    return places;
  };
  let held: Map<string, Place> | null = null;
  const all = () => {
    held ??= read();
    return held;
  };
  const moved = new Set<string>();
  return {
    get: (task: string) => all().get(task),
    // The newest last: the oldest go first past KEPT.
    keep(task: string, place: Place | null) {
      const places = all();
      if (!(place || places.has(task))) {
        return;
      }
      places.delete(task);
      if (place) {
        places.set(task, place);
      }
      moved.add(task);
    },
    save() {
      if (!moved.size) {
        return;
      }
      const places = read();
      for (const task of moved) {
        places.delete(task);
      }
      for (const [task, place] of all()) {
        if (moved.has(task)) {
          places.set(task, place);
        }
      }
      moved.clear();
      const rows: Row[] = [...places]
        .slice(-KEPT)
        .map(([task, { id, at }]) => [task, id, Math.round(at)]);
      try {
        store()?.setItem(KEY, JSON.stringify(rows));
      } catch {
        // Storage full or blocked: kept for this page only.
      }
    },
  };
}
