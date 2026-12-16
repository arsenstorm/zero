import { useNavigate } from "@tanstack/react-router";
import { lazy, Suspense, useCallback, useRef, useState } from "react";
import { narrow } from "../lib/media";
import type { Machine } from "../lib/network";
import { perMachine, type Sort } from "../lib/order";
import { type BoardRow, errorText, useZero, zero } from "../lib/zero";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "./ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { primary } from "./ui/look";

// The items (tasks-menu-items.tsx) are out of the first load, read once the page is idle and as the pointer or the
// focus comes to the ⋯, so the menu draws them with its surface. Once in, drawn straight from it: lazy() would wait a
// tick on its first draw.
type ItemsModule = typeof import("./tasks-menu-items");
let loaded: ItemsModule | null = null;
const items = () =>
  import("./tasks-menu-items").then((m) => {
    loaded = m;
    return m;
  });
const ahead = () => {
  items();
};
const Items = lazy(() => items().then((m) => ({ default: m.TasksItems })));
if (typeof window !== "undefined") {
  (window.requestIdleCallback ?? ((run: () => void) => setTimeout(run, 1)))(
    ahead
  );
}

// Its own chunk: the sidebar is on every page's first load.
const LeftRunning = lazy(() => import("./left-running"));
const ArchivedDialog = lazy(() => import("./archived"));

// The Tasks heading's menu, as the Mac's (TasksSidebar `taskMenuRows`): how they're sorted, which machine's are listed
// (with another machine linked; every machine's by default), pausing the tasks shown
// (for the night, or while the user is away) or resuming them, what settled tasks left running, and the archive.
// `className`: its button's place and look, the heading's action's (Sidebar's SidebarGroupAction).
export function TasksMenu({
  rows,
  sort,
  setSort,
  machine,
  machines,
  setMachine,
  className,
}: {
  // The leads shown, any machine's: the ones paused or resumed.
  rows: BoardRow[];
  sort: Sort;
  setSort: (sort: Sort) => void;
  // "here", another machine's key, or null for every machine (lib/order.ts View).
  machine: string | null;
  machines: Machine[];
  setMachine: (machine: string | null) => void;
  className: string;
}) {
  const left = useZero((s) => s.left) ?? {};
  const [showing, setShowing] = useState(false);
  const [archive, setArchive] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const trigger = useRef<HTMLButtonElement | null>(null);
  const navigate = useNavigate();
  const running = rows
    .filter((r) => (r.own ?? r.state) !== "paused")
    .map((r) => r.session);
  const paused = rows
    .filter((r) => (r.own ?? r.state) === "paused")
    .map((r) => r.session);
  const settled = Object.entries(left).filter(([, l]) => l.settled);
  const things = settled.reduce((n, [, l]) => n + l.things.length, 0);
  // One call per machine: zerod forwards a list only when all of it is one machine's.
  const act = (op: string, sessions: string[]) => () =>
    Promise.all(
      perMachine(rows.filter((r) => sessions.includes(r.session))).map((list) =>
        zero.call(op, { sessions: list })
      )
    ).catch((e) => setFailed(errorText(e)));
  const showLeft = useCallback(() => setShowing(true), []);
  const hideLeft = useCallback(() => setShowing(false), []);
  // One item: over the page, as the Mac's; a phone has no room for it, and opens the page.
  const showArchive = useCallback(
    () => (narrow() ? navigate({ to: "/archived" }) : setArchive(true)),
    [navigate]
  );
  const hideArchive = useCallback(() => setArchive(false), []);
  const failedChange = useCallback((o: boolean) => !o && setFailed(null), []);
  const itemProps = {
    sort,
    setSort,
    machine,
    machines,
    setMachine,
    running,
    paused,
    act,
    things,
    showLeft,
    showArchive,
  };

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          aria-label="Sort, pause or unarchive tasks"
          className={className}
          onFocus={ahead}
          onPointerEnter={ahead}
          ref={trigger}
          title="Sort, pause or unarchive tasks"
        >
          <Icon className="size-[13px]" name="sliders" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          {loaded ? (
            <loaded.TasksItems {...itemProps} />
          ) : (
            <Suspense fallback={null}>
              <Items {...itemProps} />
            </Suspense>
          )}
        </DropdownMenuContent>
      </DropdownMenu>
      <Dialog onOpenChange={failedChange} open={!!failed}>
        <DialogContent
          className="w-[min(340px,calc(100vw-2rem))]"
          finalFocus={trigger}
        >
          <DialogTitle>Something went wrong</DialogTitle>
          <DialogDescription className="[overflow-wrap:anywhere]" role="alert">
            Zero couldn't do that: {failed}
          </DialogDescription>
          <div className="flex justify-end">
            <DialogClose className={primary}>OK</DialogClose>
          </div>
        </DialogContent>
      </Dialog>
      {archive ? (
        <Suspense fallback={null}>
          <ArchivedDialog finalFocus={trigger} onClose={hideArchive} />
        </Suspense>
      ) : null}
      {showing ? (
        <Suspense fallback={null}>
          <LeftRunning
            finalFocus={trigger}
            onClose={hideLeft}
            tasks={settled}
          />
        </Suspense>
      ) : null}
    </>
  );
}
