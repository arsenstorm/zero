import type { AnyRouter, RouterOptions } from "@tanstack/react-router";
import { useSyncExternalStore } from "react";
import { inApp, post } from "./app-shell";

type Slides = Extract<
  RouterOptions<AnyRouter["routeTree"], "never">["defaultViewTransition"],
  object
>;

// The iPhone app's navigation stack. A phone in the app shows one page over another: the list at the root, the page a
// row opened over it, a settings page over Settings. Back goes up this hierarchy, never back in the browser's history.

// The lists whose rows open a page of their own: that page's parent is the list, every other page's the root.
const LISTS = new Set(["settings", "later", "pads", "loops"]);

// The page a path goes back up to: null at the root.
export function parentOf(path: string): string | null {
  const [, first = "", second] = path.split("/");
  if (!first) {
    return null;
  }
  return second && LISTS.has(first) ? `/${first}` : "/";
}

// A back button's words: the parent's title (the root's is the workspace's name, given by the caller).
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
const phone = () => inApp && matchMedia(NARROW).matches;
const narrowed = (change: () => void) => {
  const query = matchMedia(NARROW);
  query.addEventListener("change", change);
  return () => query.removeEventListener("change", change);
};
// The root list stays under every page on a phone in the app, whichever page is open (Settings and the Inbox too).
export const useStacked = () =>
  useSyncExternalStore(narrowed, phone, () => false);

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
      if (
        still ||
        !fromLocation ||
        !phone() ||
        matchMedia("(prefers-reduced-motion: reduce)").matches
      ) {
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

// The app's back swipe is its own (UIKit's edge pan over a picture of the page), and the page follows its steps.
// peek: the parent shows at once under the picture: on a phone the root list is always there, under the page (the page
// is hidden); a deeper page's parent is opened. commit: the parent for good, replacing the page in history. cancel:
// the page again, and the app is told once it's drawn, so it can take its picture away.
let opened: string | null = null;
const root = () => document.documentElement;
const drawn = () =>
  requestAnimationFrame(() =>
    requestAnimationFrame(() => post({ type: "shown" }))
  );

export function nativeBack(phase: unknown, router: AnyRouter) {
  const { pathname, href } = router.state.location;
  if (phase === "peek") {
    const up = parentOf(pathname);
    if (!up) {
      return;
    }
    if (up === "/" && phone()) {
      root().dataset.peek = "";
      opened = null;
      return;
    }
    opened = href;
    quiet = true;
    router.navigate({ to: up, replace: true });
  } else if (phase === "commit") {
    if (opened !== null) {
      opened = null;
      return;
    }
    const up = parentOf(pathname);
    if (!up) {
      delete root().dataset.peek;
      return;
    }
    quiet = true;
    router
      .navigate({ to: up, replace: true })
      .finally(() => delete root().dataset.peek);
  } else if (phase === "cancel") {
    const back = opened;
    opened = null;
    delete root().dataset.peek;
    if (back === null) {
      return drawn();
    }
    quiet = true;
    router.navigate({ href: back, replace: true }).finally(drawn);
  }
}

// A list a page was opened from is drawn again when the page goes back up to it (only the root stays under every
// page): it comes back where it was scrolled. Each scrolled box in the page by its place among the page's elements,
// the same list drawing the same boxes. ponytail: a list still loading when it comes back starts at its top.
const scrolled = new Map<string, [number, number][]>();
export function keepScroll(router: AnyRouter) {
  const leaving = router.subscribe("onBeforeNavigate", (e) => {
    const from = e.fromLocation?.pathname;
    if (from && slide(from, e.toLocation.pathname, false) === "push") {
      const boxes = [...document.querySelectorAll("#page *")];
      scrolled.set(
        from,
        boxes.flatMap((box, i) =>
          box.scrollTop > 0 ? [[i, box.scrollTop]] : []
        )
      );
    }
  });
  const back = router.subscribe("onResolved", (e) => {
    const to = e.toLocation.pathname;
    const kept = scrolled.get(to);
    if (!kept || parentOf(e.fromLocation?.pathname ?? "") !== to) {
      return;
    }
    scrolled.delete(to);
    requestAnimationFrame(() => {
      const boxes = document.querySelectorAll("#page *");
      for (const [i, top] of kept) {
        boxes[i]?.scrollTo({ top });
      }
    });
  });
  return () => {
    leaving();
    back();
  };
}
