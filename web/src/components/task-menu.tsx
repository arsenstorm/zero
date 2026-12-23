import { useNavigate } from "@tanstack/react-router";
import {
  Children,
  cloneElement,
  lazy,
  type ReactElement,
  type ReactNode,
  type RefObject,
  Suspense,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { haptic } from "../lib/app-shell";
import { copy } from "../lib/copy";
import { openTargets } from "../lib/open-in";
import { taskHref, taskTo } from "../lib/task-url";
import { RowMenu } from "./ui/context-menu";
import { Dialog, DialogClose, DialogContent, DialogTitle } from "./ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
  ShareItem,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { barButton, primary } from "./ui/look";

// The items and their dialogs (task-menu-parts.tsx) are out of the first load, and read before a menu can open, so its
// first open draws them with its surface: once the page is idle after its first paint, and as the pointer or the
// focus comes to a row or its ⋯, or a button goes down on one (`ahead`).
// Once in, drawn straight from it: React's lazy() would wait a tick on its first draw, an empty menu for a moment.
type Parts = typeof import("./task-menu-parts");
let loaded: Parts | null = null;
const parts = () =>
  import("./task-menu-parts").then((m) => {
    loaded = m;
    return m;
  });
const ahead = () => {
  parts();
};
// A row's own read ahead too: what its folder opens in (Open in), so its menu has it as it opens.
const readsFor = (id: string) => {
  const read = () => {
    parts();
    openTargets(id);
  };
  return {
    onPointerOverCapture: read,
    onFocusCapture: read,
    onPointerDownCapture: read,
  };
};
const TaskItems = lazy(() => parts().then((m) => ({ default: m.TaskItems })));
const TaskDialogs = lazy(() =>
  parts().then((m) => ({ default: m.TaskDialogs }))
);
if (typeof window !== "undefined") {
  (window.requestIdleCallback ?? ((run: () => void) => setTimeout(run, 1)))(
    ahead
  );
}

export type Asking =
  | { kind: "archive" | "rename" | "restart" | "pair" }
  | { kind: "move"; to: { path: string; name: string; files: number } }
  | { kind: "machine"; to: { key: string; name: string } };
export type Ask = (asking: Asking) => void;
export type Fail = (said: string) => void;

// A task's menu in its title bar, as the Mac's (TasksSidebar.swift TaskMenu): the task itself, then what its agent does,
// then copying it, then putting it away. A worker's has no Later of its own, and leaves its lead instead of moving.
export function TaskMenu({
  id,
  name,
  workers,
  label,
}: {
  id: string;
  name: string;
  workers: number;
  // The page's title as the trigger (the top bar hands it over: TopBar), else a ⋯ button.
  label?: ReactNode;
}) {
  const more = useRef<HTMLButtonElement | null>(null);
  const dialogs = useTaskDialogs(id, name, workers, more);
  return (
    <>
      <DropdownMenu>
        {label ? (
          <DropdownMenuTrigger
            ref={more}
            {...readsFor(id)}
            className={titleButton}
          >
            {label}
            <Icon className="text-faint size-3 shrink-0" name="chevron-down" />
          </DropdownMenuTrigger>
        ) : (
          <DropdownMenuTrigger
            aria-label="More"
            ref={more}
            title="More"
            {...readsFor(id)}
            className={barButton}
          >
            <Icon className="size-[18px] md:size-[15px]" name="dots" />
          </DropdownMenuTrigger>
        )}
        <DropdownMenuContent align={label ? "start" : "end"} className="w-60">
          {dialogs.items}
        </DropdownMenuContent>
      </DropdownMenu>
      {dialogs.shown}
    </>
  );
}

// The top bar takes TaskMenu's trigger for the title (TopBar).
TaskMenu.titles = true;

// A page's title that opens its menu (the redesign's Header): 36 px, a fill on hover and while open. In Zero for Mac's
// 38 px band, 28 px with Back and Forward's corners (mac-band-view.tsx), so the fill keeps clear of the band's edges.
const titleButton =
  "hover:bg-hover data-popup-open:bg-hover flex h-9 min-w-0 items-center gap-1.5 rounded-lg px-3 transition-colors duration-150 md:px-2 band:h-7 band:rounded-[7px]";

// A Skeleton's walk can hand the row on as an array of one: the first child is cloned, as RowMenu reads it.
/** The same menu on a task's row (the sidebar's, a lead's workers): right-click, Shift+F10, a long press. */
export function TaskRowMenu({
  id,
  name,
  workers = 0,
  children,
}: {
  id: string;
  name: string;
  workers?: number;
  children: ReactElement;
}) {
  const dialogs = useTaskDialogs(id, name, workers);
  return (
    <>
      <RowMenu items={dialogs.items}>
        {cloneElement(
          Children.toArray(children)[0] as ReactElement,
          readsFor(id)
        )}
      </RowMenu>
      {dialogs.shown}
    </>
  );
}

/** A row that stands for a task without being its list's (the Inbox's): Open task and Copy link, then the row's own `more`. */
export function TaskLinkMenu({
  id,
  children,
  more,
}: {
  id: string;
  children: ReactElement;
  more?: ReactNode;
}) {
  return (
    <RowMenu items={<TaskLinkItems id={id} more={more} />}>{children}</RowMenu>
  );
}

/** That menu's items, for its row's ⋯ too. */
export function TaskLinkItems({ id, more }: { id: string; more?: ReactNode }) {
  const navigate = useNavigate();
  const open = useCallback(() => navigate(taskTo(id)), [navigate, id]);
  const copyLink = useCallback(
    () => copy(`${location.origin}${taskHref(id)}`),
    [id]
  );
  return (
    <>
      <DropdownMenuItem onClick={open}>
        <Icon name="arrow-up-right" />
        Open task
      </DropdownMenuItem>
      <DropdownMenuItem onClick={copyLink}>
        <Icon name="link" />
        Copy link
      </DropdownMenuItem>
      <ShareItem url={`${location.origin}${taskHref(id)}`} />
      {more ? (
        <>
          <DropdownMenuSeparator />
          {more}
        </>
      ) : null}
    </>
  );
}

// The menu's items and the dialogs they open, apart from them: a menu's rows go as it closes. `back`: where the focus
// goes after (the ⋯; on a row, the browser's default).
function useTaskDialogs(
  id: string,
  name: string,
  workers: number,
  back?: RefObject<HTMLElement | null>
) {
  const [asking, setAsking] = useState<Asking | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const clear = useCallback(() => setFailed(null), []);
  const items = loaded ? (
    <loaded.TaskItems ask={setAsking} fail={setFailed} id={id} />
  ) : (
    <Suspense fallback={null}>
      <TaskItems ask={setAsking} fail={setFailed} id={id} />
    </Suspense>
  );
  const shown = (
    <>
      {asking ? (
        <Suspense fallback={null}>
          <TaskDialogs
            asking={asking}
            back={back}
            fail={setFailed}
            id={id}
            name={name}
            setAsking={setAsking}
            workers={workers}
          />
        </Suspense>
      ) : null}
      <Failed back={back} onClose={clear} said={failed} />
    </>
  );
  return { items, shown };
}

/** An op a menu started, refused: said in a dialog, as nothing else on the page shows it. */
export function Failed({
  said,
  back,
  onClose,
}: {
  said: string | null;
  back?: RefObject<HTMLElement | null>;
  onClose: () => void;
}) {
  const openChange = useCallback(
    (open: boolean) => !open && onClose(),
    [onClose]
  );
  useEffect(() => {
    if (said) {
      haptic("error");
    }
  }, [said]);
  return (
    <Dialog onOpenChange={openChange} open={!!said}>
      <DialogContent
        className="w-[min(340px,calc(100vw-2rem))]"
        finalFocus={back}
      >
        <DialogTitle>Something went wrong</DialogTitle>
        <p className="text-muted text-sm [overflow-wrap:anywhere]" role="alert">
          {said}
        </p>
        <div className="flex justify-end">
          <DialogClose className={primary}>OK</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}
