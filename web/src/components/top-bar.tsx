import { Link, useNavigate } from "@tanstack/react-router";
import {
  cloneElement,
  isValidElement,
  type ReactElement,
  type ReactNode,
  useContext,
  useEffect,
  useRef,
} from "react";
import { createPortal } from "react-dom";
import { pageKey } from "../lib/keyboard";
import { keys, pressed } from "../lib/keys";
import { useLeads } from "../lib/network";
import { begun, taskOrder, useView, type Walk, walked } from "../lib/order";
import { plain } from "../lib/plain";
import { taskTo } from "../lib/task-url";
import { placeOf, useZero } from "../lib/zero";
import { TitleSlot } from "./mac-band";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuTrigger,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";
import { barButton } from "./ui/look";
import { Skeleton } from "./ui/skeleton";

export type Crumb = ReactElement | string;

// A page's top on a wider screen (a task, a pad, a Later item), Linear's concept: in the page, its fill, no line under
// it, as tall as the sidebar's header and level with it. Where it sits › its name, its menu right after the name, and
// at the far end what it is given (`trail`). A phone keeps PhoneBar.
// `crumbs`: the places before the name, each a link with a key of its own, or words. `heading`: the name is the
// page's h1 (a pad and a Later item have their own). `title` null: still loading, its place held. In Zero for Mac it
// is the window's title bar: drawn in its band (components/mac-band.tsx), level with the traffic lights.
export function TopBar({
  crumbs,
  title,
  heading,
  icon,
  menu,
  trail,
  over,
}: {
  crumbs: Crumb[];
  title: string | null;
  heading?: boolean;
  icon?: ReactNode;
  menu?: ReactNode;
  trail?: ReactNode;
  // Laid over the page's top (a task): the page scrolls under it and fades out at the very top, no band of its own.
  over?: boolean;
}) {
  const slot = useContext(TitleSlot);
  let place = "h-[52px] shrink-0 pr-3 pl-2 max-md:hidden";
  if (slot) {
    place = "h-full pr-5";
  } else if (over) {
    place +=
      " from-page pointer-events-none absolute inset-x-0 top-0 z-20 bg-linear-to-b from-24% to-transparent [&>*]:pointer-events-auto";
  }
  // TaskMenu takes the title as its trigger (its `titles`): the name, its state and a chevron open the task's menu.
  const titled =
    isValidElement(menu) && (menu.type as { titles?: boolean }).titles === true;
  const bar = (
    <header className={`flex items-center gap-1 ${place}`} data-top-bar>
      {/* In the band, ZeroApp's line between the sidebar and the title: over the sidebar's edge, the name 19 px past it. */}
      {slot ? (
        <span
          aria-hidden
          className="bg-stroke mr-[7px] -ml-px h-4 w-px shrink-0"
        />
      ) : null}
      <Skeleton
        className="min-w-0"
        data={title}
        label="Loading the name"
        sample="A task's name, about this long"
      >
        {(name) => (
          <nav
            aria-label="Where it is"
            className={`flex min-w-0 items-center gap-1.5 text-[15px] ${titled ? "" : "px-3"}`}
          >
            {crumbs.map((c) => (
              // Quieter than the name, and giving way first when the bar is short of room (the Mac's lead before a
              // worker): whole up to 240 px while there is room.
              <span
                className={`text-faint flex max-w-60 min-w-8 shrink-[4] items-center gap-1.5 ${titled ? "pl-3" : ""}`}
                key={typeof c === "string" ? c : c.key}
              >
                {typeof c === "string" ? (
                  <span className="min-w-0 truncate pr-2">{c}</span>
                ) : (
                  c
                )}
                <Icon
                  className={`text-faint size-3 shrink-0 ${titled ? "" : "mr-2"}`}
                  name="chevron-right"
                />
              </span>
            ))}
            {titled ? (
              <Title heading={heading}>
                {cloneElement(menu as ReactElement<{ label?: ReactNode }>, {
                  label: (
                    <>
                      {icon ? (
                        <span className="flex shrink-0">{icon}</span>
                      ) : null}
                      <span className="min-w-0 truncate font-[510]">
                        {plain(name)}
                      </span>
                    </>
                  ),
                })}
              </Title>
            ) : (
              <>
                {icon ? <span className="flex shrink-0">{icon}</span> : null}
                <Name heading={heading} text={plain(name)} />
                {menu ? (
                  <span className="-ml-0.5 flex shrink-0">{menu}</span>
                ) : null}
              </>
            )}
          </nav>
        )}
      </Skeleton>
      {trail ? (
        <div className="ml-auto flex shrink-0 items-center gap-1">{trail}</div>
      ) : null}
    </header>
  );
  return slot ? createPortal(bar, slot) : bar;
}

// A crumb that goes somewhere: muted, ink under the pointer.
export const crumb = "rounded-sm transition-colors duration-150 hover:text-ink";

// The name on one line: a long one is cut with "…", as the Mac's title, never wraps, never pushes the menu out.
function Name({ text, heading }: { text: string; heading?: boolean }) {
  const Tag = heading ? "h1" : "span";
  return <Tag className="text-ink min-w-0 truncate font-[510]">{text}</Tag>;
}

// The title that is its menu's trigger: the heading holds the button.
function Title({
  heading,
  children,
}: {
  heading?: boolean;
  children: ReactNode;
}) {
  const Tag = heading ? "h1" : "div";
  return <Tag className="text-ink flex min-w-0">{children}</Tag>;
}

// ⌥↓ and ⌥↑ step to the task below and above in the sidebar's list, in the list's own order (its order, what's folded
// or opened). No switcher is drawn (the user, 2026-12-05: removed from the top bar); the keys stay.
// The walk under way: the order taken as the open task opened, or at the last step, and that task (lib/order.ts).
let walk: Walk = null;

export function useTaskSteps(id: string) {
  const { leads: rows } = useLeads();
  const tasks = useZero((s) => s.tasks);
  const workspace = useZero((s) => s.workspace);
  const order = useZero(
    (s) => s.workspaces.find((w) => w.id === s.workspace)?.tasks
  );
  const view = useView();
  const navigate = useNavigate();
  // The order as it stood when this task opened: opened, it is marked seen and moves in the live list.
  const live = taskOrder({
    rows,
    tasks,
    workspace,
    view,
    path: placeOf(tasks, id)?.path,
    order,
  });
  walk = begun(walk, live, id);
  const steps = walked(walk, live, id);
  const at = steps.indexOf(id);
  const go = (to: number) => {
    if (to < 0 || to >= steps.length) {
      return;
    }
    walk = { order: steps, at: steps[to] };
    navigate(taskTo(steps[to]));
  };
  // From the task open now, in the order as it is now.
  const by = useRef((step: number) => go(at + step));
  by.current = (step: number) => go(at + step);
  const shown = at >= 0 && steps.length > 1;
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
}

// A crumb to a place by its link: the shape every page's first crumb takes. Its fill on hover is the title's beside it
// (task-menu.tsx titleButton), 8 px round its words, which stay where a crumb with no link has them.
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
    <Link
      className="hover:bg-hover hover:text-ink band:rounded-[7px] band:leading-7 -ml-2 block min-w-0 truncate rounded-lg px-2 leading-9 transition-colors duration-150"
      params={params}
      to={to}
    >
      {children}
    </Link>
  );
}

// A page's ⋯ right after its name, in the top bar and the phone's: the items its row's menu has in the sidebar. The
// task's own is TaskMenu, the same button.
export function BarMenu({ items }: { items: ReactNode }) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger aria-label="More" className={barButton} title="More">
        <Icon className="size-[18px] md:size-[15px]" name="dots" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start">{items}</DropdownMenuContent>
    </DropdownMenu>
  );
}
