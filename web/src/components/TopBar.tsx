import { Link, useNavigate } from "@tanstack/react-router";
import { type ReactNode, useEffect, useRef } from "react";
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

// A page's top on a wider screen (a task, a pad, a Later item), Linear's concept: in the page, its fill, no line under
// it, as tall as the sidebar's header and level with it. Where it sits › its name, its menu right after the name, and
// at the far end what steps through its list. A phone keeps PhoneBar.
// `crumbs`: the places before the name, each a link or words. `heading`: the name is the page's h1 (a pad and a Later
// item have their own). `title` null: still loading, its place held.
export function TopBar({
  crumbs,
  title,
  heading,
  icon,
  menu,
  trail,
}: {
  crumbs: ReactNode[];
  title: string | null;
  heading?: boolean;
  icon?: ReactNode;
  menu?: ReactNode;
  trail?: ReactNode;
}) {
  return (
    <header className="flex h-14 shrink-0 items-center gap-3 px-5 max-md:hidden">
      <Skeleton
        data={title}
        sample="A task's name, about this long"
        label="Loading the name"
        className="min-w-0"
      >
        {(name) => (
          <nav
            aria-label="Where it is"
            className="flex min-w-0 items-center gap-1.5 text-[13px] font-medium"
          >
            {crumbs.map((c, i) => (
              // Quieter than the name, and giving way first when the bar is short of room (the Mac's lead before a
              // worker): whole up to 240 px while there is room.
              <span
                key={i}
                className="flex max-w-60 min-w-8 shrink-[4] items-center gap-1.5 font-normal text-muted"
              >
                <span className="min-w-0 truncate">{c}</span>
                <Icon
                  name="chevron-right"
                  className="size-2.5 shrink-0 text-faint"
                />
              </span>
            ))}
            {icon && <span className="flex shrink-0">{icon}</span>}
            <Name text={plain(name)} heading={heading} />
            {menu && <span className="-ml-0.5 flex shrink-0">{menu}</span>}
          </nav>
        )}
      </Skeleton>
      {trail && (
        <div className="ml-auto flex shrink-0 items-center gap-0.5">
          {trail}
        </div>
      )}
    </header>
  );
}

// A crumb that goes somewhere: muted, ink under the pointer.
export const crumb = "rounded-sm transition-colors duration-150 hover:text-ink";

// The name on one line: a long one is cut with "…", as the Mac's title, never wraps, never pushes the menu out.
function Name({ text, heading }: { text: string; heading?: boolean }) {
  const Tag = heading ? "h1" : "span";
  return <Tag className="min-w-0 truncate text-ink">{text}</Tag>;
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
  const goRef = useRef(go);
  goRef.current = go;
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
      const step = pressed(e, keys.nextTask.chord)
        ? 1
        : pressed(e, keys.previousTask.chord)
          ? -1
          : 0;
      if (!step) {
        return;
      }
      e.preventDefault();
      goRef.current(order.indexOf(id) + step);
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, [shown, id, order.join()]);
  if (!shown) {
    return null;
  }
  return (
    <>
      <span className="mr-1.5 text-[13px] text-muted tabular-nums">
        {at + 1} / {order.length}
      </span>
      <button
        type="button"
        aria-label="Previous task"
        title={`Previous task (${shortcutKeys(keys.previousTask).join(mac ? "" : "+")})`}
        disabled={at === 0}
        onClick={() => go(at - 1)}
        className={`${more} disabled:pointer-events-none disabled:opacity-40`}
      >
        <Icon name="chevron-down" className="size-4 rotate-180" />
      </button>
      <button
        type="button"
        aria-label="Next task"
        title={`Next task (${shortcutKeys(keys.nextTask).join(mac ? "" : "+")})`}
        disabled={at === order.length - 1}
        onClick={() => go(at + 1)}
        className={`${more} disabled:pointer-events-none disabled:opacity-40`}
      >
        <Icon name="chevron-down" className="size-4" />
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
    <Link to={to} params={params} className={crumb}>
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
        title="More"
        className="relative flex size-11 shrink-0 items-center justify-center rounded-lg text-muted transition-colors duration-150 hover:bg-hover hover:text-ink data-popup-open:bg-hover data-popup-open:text-ink md:size-7 md:rounded-[7px] md:before:absolute md:before:-inset-1.5"
      >
        <Icon name="dots" className="size-[18px] md:size-[15px]" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start">{items}</DropdownMenuContent>
    </DropdownMenu>
  );
}
