import { Link, useNavigate } from "@tanstack/react-router";
import {
  type ReactElement,
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
} from "react";
import { pageKey } from "../lib/keyboard";
import { keys, mac, pressed, shortcutKeys } from "../lib/keys";
import { machines, useMacNames } from "../lib/network";
import { begun, taskOrder, useView, type Walk, walked } from "../lib/order";
import { plain } from "../lib/plain";
import { placeOf, useZero } from "../lib/zero";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { more } from "./ui/look";
import { Skeleton } from "./ui/skeleton";

export type Crumb = ReactElement | string;

// A page's top on a wider screen (a task, a pad, a Later item), Linear's concept: in the page, its fill, no line under
// it, as tall as the sidebar's header and level with it. Where it sits › its name, its menu right after the name, and
// at the far end what steps through its list. A phone keeps PhoneBar.
// `crumbs`: the places before the name, each a link with a key of its own, or words. `heading`: the name is the
// page's h1 (a pad and a Later item have their own). `title` null: still loading, its place held.
export function TopBar({
  crumbs,
  title,
  heading,
  icon,
  menu,
  trail,
}: {
  crumbs: Crumb[];
  title: string | null;
  heading?: boolean;
  icon?: ReactNode;
  menu?: ReactNode;
  trail?: ReactNode;
}) {
  return (
    <header className="flex h-14 shrink-0 items-center gap-3 px-5 max-md:hidden">
      <Skeleton
        className="min-w-0"
        data={title}
        label="Loading the name"
        sample="A task's name, about this long"
      >
        {(name) => (
          <nav
            aria-label="Where it is"
            className="flex min-w-0 items-center gap-1.5 text-[13px] font-medium"
          >
            {crumbs.map((c) => (
              // Quieter than the name, and giving way first when the bar is short of room (the Mac's lead before a
              // worker): whole up to 240 px while there is room.
              <span
                className="text-muted flex max-w-60 min-w-8 shrink-[4] items-center gap-1.5 font-normal"
                key={typeof c === "string" ? c : c.key}
              >
                <span className="min-w-0 truncate">{c}</span>
                <Icon
                  className="text-faint size-2.5 shrink-0"
                  name="chevron-right"
                />
              </span>
            ))}
            {icon ? <span className="flex shrink-0">{icon}</span> : null}
            <Name heading={heading} text={plain(name)} />
            {menu ? (
              <span className="-ml-0.5 flex shrink-0">{menu}</span>
            ) : null}
          </nav>
        )}
      </Skeleton>
      {trail ? (
        <div className="ml-auto flex shrink-0 items-center gap-0.5">
          {trail}
        </div>
      ) : null}
    </header>
  );
}

// A crumb that goes somewhere: muted, ink under the pointer.
export const crumb = "rounded-sm transition-colors duration-150 hover:text-ink";

// The name on one line: a long one is cut with "…", as the Mac's title, never wraps, never pushes the menu out.
function Name({ text, heading }: { text: string; heading?: boolean }) {
  const Tag = heading ? "h1" : "span";
  return <Tag className="text-ink min-w-0 truncate">{text}</Tag>;
}

// A task's place in the sidebar's list ("3 / 12") and the steps to the one above and below, in the list's own order
// (its sort, what's folded or opened); ⌥↓ and ⌥↑ step too. Nothing when the task isn't in the list or is alone in it.
// The walk under way: the order taken as the open task opened, or at the last step, and that task (lib/order.ts).
let walk: Walk = null;

export function TaskSteps({ id }: { id: string }) {
  const rows = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  const workspace = useZero((s) => s.workspace);
  const spaces = useZero((s) => s.macSpaces);
  const devices = useMacNames();
  const view = useView();
  const navigate = useNavigate();
  // The order as it stood when this task opened: opened, it is marked seen and moves in the live list.
  const live = taskOrder({
    rows,
    tasks,
    others: machines(rows, tasks, devices, spaces),
    workspace,
    view,
    holding: placeOf(tasks, id)?.lead,
    lead: placeOf(tasks, id)?.lead ?? id,
  });
  walk = begun(walk, live, id);
  const order = walked(walk, live, id);
  const at = order.indexOf(id);
  const go = (to: number) => {
    if (to < 0 || to >= order.length) {
      return;
    }
    walk = { order, at: order[to] };
    navigate({ to: "/t/$id", params: { id: order[to] } });
  };
  // From the task open now, in the order as it is now.
  const by = useRef((step: number) => go(at + step));
  by.current = (step: number) => go(at + step);
  const shown = at >= 0 && order.length > 1;
  useEffect(() => {
    if (!shown) {
      return;
    }
    const key = (e: KeyboardEvent) => {
      // Not while typing, nor over a menu or dialog.
      if (!pageKey(e.target as HTMLElement, document)) {
        return;
      }
      let step = 0;
      if (pressed(e, keys.nextTask.chord)) {
        step = 1;
      } else if (pressed(e, keys.previousTask.chord)) {
        step = -1;
      }
      if (!step) {
        return;
      }
      e.preventDefault();
      by.current(step);
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, [shown]);
  const previous = useCallback(() => by.current(-1), []);
  const next = useCallback(() => by.current(1), []);
  if (!shown) {
    return null;
  }
  return (
    <>
      <span className="text-muted mr-1.5 text-[13px] tabular-nums">
        {at + 1} / {order.length}
      </span>
      <button
        aria-label="Previous task"
        className={`${more} disabled:pointer-events-none disabled:opacity-40`}
        disabled={at === 0}
        onClick={previous}
        title={`Previous task (${shortcutKeys(keys.previousTask).join(mac ? "" : "+")})`}
        type="button"
      >
        <Icon className="size-4 rotate-180" name="chevron-down" />
      </button>
      <button
        aria-label="Next task"
        className={`${more} disabled:pointer-events-none disabled:opacity-40`}
        disabled={at === order.length - 1}
        onClick={next}
        title={`Next task (${shortcutKeys(keys.nextTask).join(mac ? "" : "+")})`}
        type="button"
      >
        <Icon className="size-4" name="chevron-down" />
      </button>
    </>
  );
}

// A crumb to a place by its link: the shape every page's first crumb takes.
export function CrumbLink({
  to,
  params,
  children,
}: {
  to: string;
  params?: Record<string, string>;
  children: ReactNode;
}) {
  return (
    <Link className={crumb} params={params} to={to}>
      {children}
    </Link>
  );
}

// A page's ⋯ right after its name, in the top bar and the phone's: the items its row's menu has in the sidebar. The
// task's own is TaskMenu, the same button.
export function BarMenu({ items }: { items: ReactNode }) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label="More"
        className="text-muted hover:bg-hover hover:text-ink data-popup-open:bg-hover data-popup-open:text-ink relative flex size-11 shrink-0 items-center justify-center rounded-lg transition-colors duration-150 md:size-7 md:rounded-[7px] md:before:absolute md:before:-inset-1.5"
        title="More"
      >
        <Icon className="size-[18px] md:size-[15px]" name="dots" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start">{items}</DropdownMenuContent>
    </DropdownMenu>
  );
}
