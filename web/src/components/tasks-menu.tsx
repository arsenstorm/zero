import { useNavigate } from "@tanstack/react-router";
import { lazy, Suspense, useCallback, useRef, useState } from "react";
import type { Sort } from "../lib/order";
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
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { primary } from "./ui/look";

// As the Mac's: by state, by name, or as dragged (a lead's row dragged picks it too).
const sorts = [
  ["state", "State", "circle-check"],
  ["name", "Name", "sort-alpha-ascending"],
  ["manual", "Manual (drag to arrange)", "ordered-list"],
] as const;

// Its own chunk: the sidebar is on every page's first load.
const LeftRunning = lazy(() => import("./left-running"));
const ArchivedDialog = lazy(() => import("./archived"));

// The Tasks heading's menu, as the Mac's (TasksSidebar `taskMenuRows`): how they're sorted, pausing the tasks shown
// (for the night, or while the user is away) or resuming them, what settled tasks left running, and the archive.
// `className`: its button's place and look, the heading's action's (Sidebar's SidebarGroupAction).
export function TasksMenu({
  rows,
  sort,
  setSort,
  className,
}: {
  rows: BoardRow[];
  sort: Sort;
  setSort: (sort: Sort) => void;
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
  const act = (op: string, sessions: string[]) => () =>
    zero.call(op, { sessions }).catch((e) => setFailed(errorText(e)));
  const pick = (to: Sort) => () => setSort(to);
  const showLeft = useCallback(() => setShowing(true), []);
  const hideLeft = useCallback(() => setShowing(false), []);
  // One item: over the page, as the Mac's; a phone has no room for it, and opens the page.
  const showArchive = useCallback(
    () =>
      matchMedia("(min-width: 768px)").matches
        ? setArchive(true)
        : navigate({ to: "/archived" }),
    [navigate]
  );
  const hideArchive = useCallback(() => setArchive(false), []);
  const failedChange = useCallback((o: boolean) => !o && setFailed(null), []);

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          aria-label="Sort, pause or unarchive tasks"
          className={className}
          ref={trigger}
          title="Sort, pause or unarchive tasks"
        >
          <Icon className="size-[13px]" name="sliders" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          {sorts.map(([s, title, icon]) => (
            <DropdownMenuItem
              data-current={sort === s || undefined}
              key={s}
              onClick={pick(s)}
            >
              <Icon name={icon} />
              {title}
              {sort === s && <Icon className="ml-auto" name="check" />}
            </DropdownMenuItem>
          ))}
          {(running.length > 0 || paused.length > 0) && (
            <DropdownMenuSeparator />
          )}
          {running.length > 0 && (
            <DropdownMenuItem onClick={act("pause", running)}>
              <Icon name="circle-pause" />
              Pause all tasks
            </DropdownMenuItem>
          )}
          {paused.length > 0 && (
            <DropdownMenuItem onClick={act("unpause", paused)}>
              <Icon name="media-play" />
              Resume paused tasks
            </DropdownMenuItem>
          )}
          <DropdownMenuSeparator />
          {things > 0 && (
            <DropdownMenuItem onClick={showLeft}>
              <Icon name="server" />
              Left running
              <span className="text-muted ml-auto pl-4 tabular-nums">
                {things}
              </span>
            </DropdownMenuItem>
          )}
          <DropdownMenuItem onClick={showArchive}>
            <Icon name="layers" />
            Archived tasks
          </DropdownMenuItem>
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
