import { useSyncExternalStore } from "react";

// The phone's sidebar, a drawer over the page: opened by the header's button, closed by the wash, Escape, or a page
// change. One switch for the whole page, so the header needs nothing of the sidebar.
const listeners = new Set<() => void>();
let open = false;

export function setDrawer(next: boolean) {
  if (open === next) {
    return;
  }
  open = next;
  for (const l of listeners) {
    l();
  }
}

export const openDrawer = () => setDrawer(true);
export const closeDrawer = () => setDrawer(false);

const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};

export const useDrawer = () =>
  useSyncExternalStore(
    subscribe,
    () => open,
    () => false
  );
