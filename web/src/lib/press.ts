import { useNavigate } from "@tanstack/react-router";
import { type PointerEvent, useCallback } from "react";

// A link in a list opens as the mouse's button goes down, as a row of the Mac's lists (on its release, the switch
// waits out the click, some 100 ms). The link still opens it for the keyboard, a finger, and a click with a key held
// (a new tab).

// The link a press opens: null for a finger, another button, a key held, or no link under it.
export function pressedLink(e: {
  pointerType: string;
  button: number;
  metaKey: boolean;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  target: EventTarget | null;
}): Element | null {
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
  return (e.target as Element | null)?.closest("a[href]") ?? null;
}

// The link a press opened: the click that ends that press opens nothing more. Settings, which goes on to its first
// page, would open again and leave a second step in the history. Before React's own listeners, so the link's sees it.
let opened: Element | null = null;
if (typeof document !== "undefined") {
  document.addEventListener(
    "pointerdown",
    () => {
      opened = null;
    },
    true
  );
  document.addEventListener(
    "click",
    (e) => {
      if (opened && e.target instanceof Node && opened.contains(e.target)) {
        e.preventDefault();
      }
      opened = null;
    },
    true
  );
}

// Opens where the press's link goes, if the press opens one.
export function openOnPress(
  e: Parameters<typeof pressedLink>[0],
  navigate: (to: { href: string }) => unknown
) {
  const link = pressedLink(e);
  const href = link?.getAttribute("href");
  if (link && href) {
    opened = link;
    navigate({ href });
  }
}

// For a list of links: its rows open on the press.
export function useOpenOnPress() {
  const navigate = useNavigate();
  return useCallback(
    (e: PointerEvent<HTMLElement>) => openOnPress(e, navigate),
    [navigate]
  );
}
