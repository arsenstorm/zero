import { useNavigate } from "@tanstack/react-router";
import { type PointerEvent, useCallback } from "react";

// Where a press opens: a link in a list opens as the mouse's button goes down, as a row of the Mac's lists (on its
// release, the switch waits out the click, some 100 ms). The link still opens it for the keyboard, a finger, and a
// click with a key held (a new tab). Null: the press opens nothing.
export function pressOpens(e: {
  pointerType: string;
  button: number;
  metaKey: boolean;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  target: EventTarget | null;
}): string | null {
  if (
    e.pointerType !== "mouse" ||
    e.button !== 0 ||
    e.metaKey ||
    e.ctrlKey ||
    e.shiftKey ||
    e.altKey
  ) {
    return null;
  }
  // A pointer's target is an element.
  const link = (e.target as Element | null)?.closest("a[href]");
  return link?.getAttribute("href") ?? null;
}

// For a list of links: its rows open on the press.
export function useOpenOnPress() {
  const navigate = useNavigate();
  return useCallback(
    (e: PointerEvent<HTMLElement>) => {
      const href = pressOpens(e);
      if (href) {
        navigate({ href });
      }
    },
    [navigate]
  );
}
