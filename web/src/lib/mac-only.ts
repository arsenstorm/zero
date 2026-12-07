import type { AnyRouter, useNavigate } from "@tanstack/react-router";
import { openGoTo, openTarget, post } from "./app-shell";
import { parentOf } from "./stack";

// Zero for Mac's own code, loaded only in its window (lib/app-shell's useAppShell): no browser downloads it.

// What the app tells the page ('zero-shell'): a native menu's item, a zero:// link's page, a notification clicked after
// a reload, the window in or out of full screen.
interface Shell {
  item?: unknown;
  on?: unknown;
  session?: unknown;
  to?: unknown;
  type?: string;
}

// Where a menu item goes: a page, up to the parent, or the Go to palette; null for one the page doesn't know.
function menuTarget(
  item: unknown,
  path: string
): { to: string } | "find" | null {
  switch (item) {
    case "new":
      return { to: "/new" };
    case "settings":
      return { to: "/settings" };
    case "back": {
      const up = parentOf(path);
      return up ? { to: up } : null;
    }
    case "find":
      return "find";
    default:
      return null;
  }
}

/** Where an event of the app's takes the page: a page, the Go to palette, or nowhere (an item or a path it can't
 *  use). A zero:// link's path is this page's own, never another site's (`//host`). */
export function whereTo(detail: Shell | undefined, path: string) {
  if (detail?.type === "menu") {
    const to = menuTarget(detail.item, path);
    // Back is the page's own: up, in place of this page in history.
    return to === "find" || !to
      ? to
      : { to: to.to, replace: detail.item === "back" };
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
  // The traffic lights' room and the app's chrome (styles.css [data-mac]).
  root.dataset.mac = "";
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
    if (detail?.type === "open") {
      const task = openTarget(detail.session);
      return task && navigate(task);
    }
    const to = whereTo(detail, router.state.location.pathname);
    if (to === "find") {
      openGoTo();
    } else if (to) {
      navigate(to);
    }
  };
  addEventListener("zero-shell", heard);
  if (!told) {
    told = true;
    post({ type: "ready" });
  }
  return () => removeEventListener("zero-shell", heard);
}
