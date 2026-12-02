import { Link } from "@tanstack/react-router";
import { lazy, Suspense, useRef, useState } from "react";
import { type BoardRow, errorText, useZero, zero } from "../lib/zero";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "./ui/dialog";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { primary } from "./ui/look";

// Its own chunk: the sidebar is on every page's first load.
const LeftRunning = lazy(() => import("./LeftRunning"));

type Sort = "state" | "name";
const SORT = "zero.sort";
export const readSort = (): Sort => (typeof localStorage !== "undefined" && localStorage.getItem(SORT) === "name" ? "name" : "state");

// The Tasks heading's menu, as the Mac's (TasksSidebar `taskMenuRows`): how they're sorted, pausing the tasks shown
// (for the night, or while the user is away) or resuming them, what settled tasks left running, and the archive.
// `className`: its button's place and look, the heading's action's (Sidebar's SidebarGroupAction).
export function TasksMenu({ rows, sort, setSort, className }: { rows: BoardRow[]; sort: Sort; setSort: (sort: Sort) => void; className: string }) {
  const left = useZero((s) => s.left) ?? {};
  const [showing, setShowing] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const running = rows.filter((r) => (r.own ?? r.state) !== "paused").map((r) => r.session);
  const paused = rows.filter((r) => (r.own ?? r.state) === "paused").map((r) => r.session);
  const settled = Object.entries(left).filter(([, l]) => l.settled);
  const things = settled.reduce((n, [, l]) => n + l.things.length, 0);
  const act = (op: string, sessions: string[]) => () => zero.call(op, { sessions }).catch((e) => setFailed(errorText(e)));
  const pick = (to: Sort) => () => (localStorage.setItem(SORT, to), setSort(to));

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          ref={trigger}
          aria-label="Sort, pause or unarchive tasks"
          title="Sort, pause or unarchive tasks"
          className={className}
        >
          <Icon name="sliders" className="size-[13px]" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          {(["state", "name"] as const).map((s) => (
            <DropdownMenuItem key={s} onClick={pick(s)} data-current={sort === s || undefined}>
              <Icon name={s === "state" ? "circle-check" : "sort-alpha-ascending"} />
              {s === "state" ? "State" : "Name"}
              {sort === s && <Icon name="check" className="ml-auto" />}
            </DropdownMenuItem>
          ))}
          {(running.length > 0 || paused.length > 0) && <DropdownMenuSeparator />}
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
            <DropdownMenuItem onClick={() => setShowing(true)}>
              <Icon name="server" />
              Left running
              <span className="ml-auto pl-4 text-muted tabular-nums">{things}</span>
            </DropdownMenuItem>
          )}
          <DropdownMenuItem render={<Link to="/archived" />}>
            <Icon name="box-archive" />
            Archived tasks…
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <Dialog open={!!failed} onOpenChange={(o) => !o && setFailed(null)}>
        <DialogContent finalFocus={trigger} className="w-[min(340px,calc(100vw-2rem))]">
          <DialogTitle>Something went wrong</DialogTitle>
          <DialogDescription role="alert">Zero couldn't do that: {failed}</DialogDescription>
          <div className="flex justify-end">
            <DialogClose className={primary}>OK</DialogClose>
          </div>
        </DialogContent>
      </Dialog>
      {showing && (
        <Suspense fallback={null}>
          <LeftRunning finalFocus={trigger} onClose={() => setShowing(false)} tasks={settled} />
        </Suspense>
      )}
    </>
  );
}
