import { useEffect, useRef } from "react";
import { browsersEvery } from "./browsers";
import { useZero } from "./zero";

// `read` runs once the link is up, again on each of zerod's `browsers` events, as the tab shows again and when `key`
// changes (the task a list is for, given to it); by the clock only while zerod hasn't said it sends those events
// (browsersEvery). Never while hidden.
export function useBrowsersRead(read: (key: string) => void, key = "") {
  const status = useZero((s) => s.status);
  const seen = useZero((s) => s.browsersSeen);
  const said = useZero((s) => s.said);
  const latest = useRef(read);
  latest.current = read;
  useEffect(() => {
    if (status !== "ready") {
      return;
    }
    const go = () =>
      document.visibilityState === "visible" && latest.current(key);
    go();
    const ms = browsersEvery(seen, said);
    const every = ms ? setInterval(go, ms) : undefined;
    document.addEventListener("visibilitychange", go);
    return () => {
      clearInterval(every);
      return document.removeEventListener("visibilitychange", go);
    };
  }, [status, seen, said, key]);
}
