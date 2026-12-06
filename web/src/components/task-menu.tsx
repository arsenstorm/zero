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
import { primary } from "./ui/look";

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
  | { kind: "move"; to: { path: string; name: string; files: number } };
export type Ask = (asking: Asking) => void;
export type Fail = (said: string) => void;

// A task's menu in its title bar, as the Mac's (TasksSidebar.swift TaskMenu): the task itself, then what its agent does,
// then copying it, then putting it away. A worker's has no Later of its own, and leaves its lead instead of moving.
export function TaskMenu({
  id,
  name,
  workers,
}: {
  id: string;
  name: string;
  workers: number;
}) {
  const more = useRef<HTMLButtonElement | null>(null);
  const dialogs = useTaskDialogs(id, name, workers, more);
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          aria-label="More"
          ref={more}
          title="More"
          {...readsFor(id)}
          className="text-muted hover:bg-hover hover:text-ink data-popup-open:bg-hover data-popup-open:text-ink relative flex size-11 shrink-0 items-center justify-center rounded-lg transition-colors duration-150 md:size-7 md:rounded-[7px] md:before:absolute md:before:-inset-1.5"
        >
          <Icon className="size-[18px] md:size-[15px]" name="dots" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">{dialogs.items}</DropdownMenuContent>
      </DropdownMenu>
      {dialogs.shown}
    </>
  );
}

// A Skeleton's walk can hand the row on as an array of one: the first child is cloned, as RowMenu reads it.
/** The same menu on a task's row (the sidebar's, All tasks', a lead's workers): right-click, Shift+F10, a long press. */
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
  const navigate = useNavigate();
  const open = useCallback(
    () => navigate({ to: "/t/$id", params: { id } }),
    [navigate, id]
  );
  const copyLink = useCallback(() => copy(`${location.origin}/t/${id}`), [id]);
  const items = (
    <>
      <DropdownMenuItem onClick={open}>
        <Icon name="arrow-up-right" />
        Open task
      </DropdownMenuItem>
      <DropdownMenuItem onClick={copyLink}>
        <Icon name="link" />
        Copy link
      </DropdownMenuItem>
      <ShareItem url={`${location.origin}/t/${id}`} />
      {more ? (
        <>
          <DropdownMenuSeparator />
          {more}
        </>
      ) : null}
    </>
  );
  return <RowMenu items={items}>{children}</RowMenu>;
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
