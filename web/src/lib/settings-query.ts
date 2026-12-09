import { useSyncExternalStore } from "react";

// What's typed in Settings' search (the sidebar's field, or the phone's): while it holds words, Settings shows every
// page's rows that match, live, in place of the page open (routes/settings.tsx).
let query = "";
const heard = new Set<() => void>();

export function setSettingsQuery(given: string) {
  if (given === query) {
    return;
  }
  query = given;
  for (const tell of heard) {
    tell();
  }
}

function subscribe(tell: () => void) {
  heard.add(tell);
  return () => {
    heard.delete(tell);
  };
}

export const useSettingsQuery = () =>
  useSyncExternalStore(
    subscribe,
    () => query,
    () => ""
  );
