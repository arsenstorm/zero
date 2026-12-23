import type { AnyRouter, RouterOptions } from "@tanstack/react-router";
import { useSyncExternalStore } from "react";
import { inApp } from "./app-shell";
import { reducedMotion } from "./media";

type Slides = Extract<
  RouterOptions<AnyRouter["routeTree"], "never">["defaultViewTransition"],
  object
>;

// The iPhone app's navigation stack. A phone shows one page at a time, the sidebar a drawer over it (the root: every
// place, workspace and task). Only a list's own page goes back, to its list: a settings page to Settings, a Later item
// to Later. Back goes up this hierarchy, never back in the browser's history.

// The lists whose rows open a page of their own: that page's parent is the list.
const LISTS = new Set(["settings", "later", "pads", "loops"]);

// The page a path goes back up to: null for a page the drawer opens.
export function parentOf(path: string): string | null {
  const [, first = "", second] = path.split("/");
  return second && LISTS.has(first) ? `/${first}` : null;
}

// A back button's words: the list's title.
export const listTitles: Record<string, string> = {
  "/settings": "Settings",
  "/later": "Later",
  "/pads": "Scratchpads",
  "/loops": "Loops",
};

// How a page change slides: deeper (a row opened) pushes; up by the page's own back button pops; anything else (a task
// to another, the native back swipe, which slid its own picture) changes at once.
export function slide(
  from: string,
  to: string,
  byButton: boolean
): "push" | "pop" | false {
  if (byButton && parentOf(from) === to) {
    return "pop";
  }
  for (let up = parentOf(to); up; up = parentOf(up)) {
    if (up === from) {
      return "push";
    }
  }
  return false;
}

// A phone's width in the app: the stack's layout (styles.css [data-app]), not a wider window's sidebar and page.
const NARROW = "(width < 48rem)";
export const phone = () => inApp && matchMedia(NARROW).matches;
const narrowed = (change: () => void) => {
  const query = matchMedia(NARROW);
  query.addEventListener("change", change);
  return () => query.removeEventListener("change", change);
};
// A phone, in the app or a browser: the tasks' sidebar is the drawer on every page (Settings and the Inbox too).
const isNarrow = () => matchMedia(NARROW).matches;
export const useNarrow = () =>
  useSyncExternalStore(narrowed, isNarrow, () => false);

// Set by the page's back button and by the native swipe's steps, read by the next page change.
let ownBack = false;
let quiet = false;
export const backPressed = () => {
  ownBack = true;
};

// The router's slide for each page change (router.tsx): only in the app, and only where the browser can tell the slide
// apart by its type (iOS 18.2). Reduced motion: none.
export function stackSlide(): Slides | undefined {
  if (
    !inApp ||
    typeof CSS === "undefined" ||
    !CSS.supports("selector(:active-view-transition-type(a))")
  ) {
    return;
  }
  return {
    types: ({ fromLocation, toLocation }) => {
      const own = ownBack;
      const still = quiet;
      ownBack = false;
      quiet = false;
      if (still || !fromLocation || !phone() || reducedMotion()) {
        return false;
      }
      const type = slide(fromLocation.pathname, toLocation.pathname, own);
      return type ? [type] : false;
    },
  };
}

// After a page change, flags no slide read (a browser without view transitions) don't carry to the next one.
export function settle() {
  ownBack = false;
  quiet = false;
}

// The native back swipe's own page changes slide no more (lib/app-only.ts).
export const hush = () => {
  quiet = true;
};
