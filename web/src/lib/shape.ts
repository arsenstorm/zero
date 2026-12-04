// How much a list held the last time, kept in this browser: its skeleton draws as much, so what loads lands where the
// bones were (a skeleton of another size makes the page jump).
import { useEffect, useState } from "react";

export function useShape(
  name: string,
  now: string | number | null | undefined,
  first: string
): string {
  const key = `zero.shape:${name}`;
  const [was] = useState(
    () =>
      (typeof localStorage !== "undefined" && localStorage.getItem(key)) ||
      first
  );
  useEffect(() => {
    if (now !== null && now !== undefined && now !== "" && now !== 0) {
      localStorage.setItem(key, String(now));
    }
  }, [now, key]);
  return was;
}

// A list's count the last time, an empty list's 0 too: `now` null until it is read. None kept (a new browser, where
// lists are mostly empty) is 0: the page then draws no bones of rows that may never come.
export function useCount(name: string, now: number | null | undefined): number {
  const key = `zero.count:${name}`;
  const [was] = useState(() => {
    const kept =
      typeof localStorage === "undefined" ? null : localStorage.getItem(key);
    return Number(kept) || 0;
  });
  useEffect(() => {
    if (now !== null && now !== undefined) {
      localStorage.setItem(key, String(now));
    }
  }, [now, key]);
  return was;
}
