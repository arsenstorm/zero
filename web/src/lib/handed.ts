// Files handed to a composer from outside it (the iPhone app's share sheet, lib/share.ts, by a `zero-hand` event: an
// event, so that lazy code imports nothing of the first load's): the box for `to`, a task's id or "new", takes them by
// its own attach as soon as it is drawn and can upload, or at once when it is already open.
export interface Handed {
  files: File[];
  to: string;
}
let held: Handed | null = null;
const told = new Set<() => void>();
if (typeof addEventListener === "function") {
  addEventListener("zero-hand", (e) => {
    held = (e as CustomEvent<Handed>).detail;
    for (const tell of told) {
      tell();
    }
  });
}

/** The files handed to `to`, given once; null when none wait for it. */
export function takeHanded(to: string) {
  if (held?.to !== to) {
    return null;
  }
  const { files } = held;
  held = null;
  return files;
}

export function onHanded(tell: () => void) {
  told.add(tell);
  return () => {
    told.delete(tell);
  };
}
