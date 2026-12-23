import { useEffect, useRef } from "react";
import { useZero, zero } from "./zero";

// `read` runs once the link is up, again on zerod's `browsers` events (its word that the browsers op's answer may have
// changed), as the tab shows again and when `key` changes (the task a list is for, given to it). Never while hidden.
// Events come in bursts while agents drive a browser (472 reads in 396 s on a phone, 2026-12-23): one read a second
// at most, the last event's read after it, never dropped.
export const BROWSERS_READ = 1000;
export function useBrowsersRead(read: (key: string) => void, key = "") {
  const status = useZero((s) => s.status);
  const latest = useRef(read);
  latest.current = read;
  useEffect(() => {
    if (status !== "ready") {
      return;
    }
    const go = () =>
      document.visibilityState === "visible" && latest.current(key);
    go();
    let last = Date.now();
    let soon: ReturnType<typeof setTimeout> | undefined;
    const burst = () => {
      if (soon) {
        return;
      }
      soon = setTimeout(
        () => {
          soon = undefined;
          last = Date.now();
          go();
        },
        Math.max(0, last + BROWSERS_READ - Date.now())
      );
    };
    // Each event counted in the store (browsersSeen) is a read, in a burst one a second.
    let seen = zero.state.browsersSeen;
    const off = zero.subscribe(() => {
      if (zero.state.browsersSeen !== seen) {
        seen = zero.state.browsersSeen;
        burst();
      }
    });
    document.addEventListener("visibilitychange", go);
    return () => {
      off();
      clearTimeout(soon);
      document.removeEventListener("visibilitychange", go);
    };
  }, [status, key]);
}
