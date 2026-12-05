import { useEffect, useRef } from "react";
import { useZero, zero } from "./zero";

// `read` runs once the link is up, again on each of zerod's `browsers` events (its word that the browsers op's answer
// may have changed), as the tab shows again and when `key` changes (the task a list is for, given to it). No clock.
// Never while hidden.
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
    // Each event counted in the store (browsersSeen) is a read.
    let seen = zero.state.browsersSeen;
    const off = zero.subscribe(() => {
      if (zero.state.browsersSeen !== seen) {
        seen = zero.state.browsersSeen;
        go();
      }
    });
    document.addEventListener("visibilitychange", go);
    return () => {
      off();
      document.removeEventListener("visibilitychange", go);
    };
  }, [status, key]);
}
