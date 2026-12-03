// How much a list held the last time, kept in this browser: its skeleton draws as much, so what loads lands where the
// bones were (a skeleton of another size makes the page jump).
import { useEffect, useState } from "react";

export function useShape(name: string, now: string | number | null | undefined, first: string): string {
  const key = `zero.shape:${name}`;
  const [was] = useState(() => (typeof localStorage !== "undefined" && localStorage.getItem(key)) || first);
  useEffect(() => {
    if (now != null && now !== "" && now !== 0) localStorage.setItem(key, String(now));
  }, [now, key]);
  return was;
}
