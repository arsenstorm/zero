import { useSyncExternalStore } from "react";

// Whether the task's details pane is open: one switch for every task, kept in this browser. The header's button and
// the pane's × change it; small, so the header needs nothing of the pane itself (lazy). Kept only on a wide screen: on a
// phone it is a page over the task, opened each time.
const KEY = "zero.details";
const wide = () => matchMedia("(min-width: 48rem)").matches;
const listeners = new Set<() => void>();
let open = (() => {
  try {
    return wide() && localStorage.getItem(KEY) === "1";
  } catch {
    return false;
  }
})();

export function setDetailsOpen(next: boolean) {
  open = next;
  try {
    if (wide()) {
      localStorage.setItem(KEY, next ? "1" : "0");
    }
  } catch {
    // Storage refused (a private window): open for this page only.
  }
  for (const l of listeners) {
    l();
  }
}

export const toggleDetails = () => setDetailsOpen(!open);

const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};

export const useDetailsOpen = () =>
  useSyncExternalStore(
    subscribe,
    () => open,
    () => false
  );
