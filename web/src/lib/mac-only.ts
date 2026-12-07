import type { AnyRouter, useNavigate } from "@tanstack/react-router";
import { ASK, needsYou } from "./alerts";
import { openGoTo, openTarget, post } from "./app-shell";
import { machines } from "./network";
import { byOrder, onView, type Sort, viewNow } from "./order";
import { answered, replied } from "./shell-answers";
import { leadOpens } from "./sidebar";
import { follow, step } from "./steps";
import { zero } from "./zero";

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

type Board = Pick<
  typeof zero.state,
  "rows" | "tasks" | "workspace" | "workspaces" | "macSpaces"
>;
/**
 * The Dock menu's tasks: those waiting on the user (a worker's ask counted as its lead's), in the sidebar's order (the
 * workspace shown first, as sorted there, then the others' by the same sort), each by its row's name and what its row
 * opens (a worker's page where its card waits, else the Inbox on that card; `ask-<id>` for the app's `open`).
 */
export function dockNeeds(board: Board, sort: Sort) {
  const { rows, tasks, workspace, workspaces, macSpaces } = board;
  const leads = [
    ...rows.filter((r) => !r.device),
    ...machines(rows, tasks, [], macSpaces, workspaces).flatMap((m) => m.leads),
  ];
  const here = (r: (typeof leads)[number]) =>
    (r.workspace ?? "zero") === workspace;
  const order = workspaces.find((w) => w.id === workspace)?.tasks;
  return [
    ...leads.filter(here).sort(byOrder(sort, order)),
    ...leads.filter((r) => !here(r)).sort(byOrder(sort)),
  ]
    .filter(needsYou)
    .map((lead) => {
      const { to } = leadOpens(lead, tasks);
      return {
        id: to.to === "/inbox" ? ASK + to.search.ask : to.params.id,
        title: lead.task,
      };
    });
}

// Told once linked, then on each change of the list (the board, or the sidebar's sort).
let toldNeeds: string | null = null;
function tellNeeds() {
  if (zero.state.status !== "ready") {
    return;
  }
  const tasks = dockNeeds(zero.state, viewNow().sort);
  const key = JSON.stringify(tasks);
  if (key !== toldNeeds) {
    toldNeeds = key;
    post({ type: "needs", tasks });
  }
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
  tellNeeds();
  const board = zero.subscribe(tellNeeds);
  const view = onView(tellNeeds);
  return () => {
    board();
    view();
    unfollow();
    removeEventListener("zero-shell", heard);
  };
}
