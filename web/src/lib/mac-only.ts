import type { AnyRouter, useNavigate } from "@tanstack/react-router";
import { openGoTo, openTarget, post } from "./app-shell";
import { answered, replied } from "./shell-answers";
import { follow, step } from "./steps";

// Zero for Mac's own code, loaded only in its window (lib/app-shell's useAppShell): no browser downloads it.

// What the app tells the page ('zero-shell'): a native menu's item, a zero:// link's page, a notification clicked after
// a reload, the window in or out of full screen, the window key or in the back, an ask answered or a task replied to
// from a notification (lib/shell-answers.ts).
interface Shell {
  ask?: unknown;
  item?: unknown;
  on?: unknown;
  option?: unknown;
  session?: unknown;
  text?: unknown;
  to?: unknown;
  type?: string;
}

// Where a menu item goes: a page, a step in history (View › Back and Forward, as the band's buttons), or the Go to
// palette; null for one the page doesn't know.
type Step = "back" | "forward" | "find";
function menuTarget(item: unknown): { to: string } | Step | null {
  switch (item) {
    case "new":
      return { to: "/new" };
    case "settings":
      return { to: "/settings" };
    case "back":
    case "forward":
    case "find":
      return item;
    default:
      return null;
  }
}

/** Where an event of the app's takes the page: a page, a step, the Go to palette, or nowhere (an item or a path it
 *  can't use). A zero:// link's path is this page's own, never another site's (`//host`). */
export function whereTo(detail: Shell | undefined) {
  if (detail?.type === "menu") {
    return menuTarget(detail.item);
  }
  const { to } = detail ?? {};
  return detail?.type === "go" &&
    typeof to === "string" &&
    to.startsWith("/") &&
    !to.startsWith("//")
    ? { href: to }
    : null;
}

let told = false;
/** The app's events heard, then `ready` told (once a load): what useAppShell starts in Zero for Mac. */
export function shell(
  navigate: ReturnType<typeof useNavigate>,
  router: AnyRouter
) {
  const root = document.documentElement;
  const heard = (e: Event) => {
    const { detail } = e as CustomEvent<Shell>;
    if (detail?.type === "fullscreen") {
      if (detail.on === true) {
        root.dataset.fullscreen = "";
      } else {
        delete root.dataset.fullscreen;
      }
      return;
    }
    if (detail?.type === "key") {
      // The window in the back: the selection and the state blues go quiet, as Mail's (styles.css [data-inactive]).
      root.toggleAttribute("data-inactive", detail.on === false);
      return;
    }
    if (detail?.type === "open") {
      const task = openTarget(detail.session);
      return task && navigate(task);
    }
    if (detail?.type === "answer") {
      return answered(detail);
    }
    if (detail?.type === "reply") {
      return replied(detail);
    }
    const to = whereTo(detail);
    if (to === "find") {
      openGoTo();
    } else if (to === "back" || to === "forward") {
      step(router.history, to === "back" ? -1 : 1);
    } else if (to) {
      navigate(to);
    }
  };
  addEventListener("zero-shell", heard);
  // Back and forward are history's (lib/steps.ts), followed from the start.
  const unfollow = follow(router.history);
  if (!told) {
    told = true;
    post({ type: "ready" });
  }
  return () => {
    unfollow();
    removeEventListener("zero-shell", heard);
  };
}
