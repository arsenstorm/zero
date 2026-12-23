import { Link, useRouterState } from "@tanstack/react-router";
import {
  cloneElement,
  isValidElement,
  type ReactElement,
  type ReactNode,
} from "react";
import { inApp } from "../lib/app-shell";
import { openDrawer } from "../lib/drawer";
import { plain } from "../lib/plain";
import { backPressed, listTitles, parentOf } from "../lib/stack";
import {
  joinAgain,
  linkLost,
  linkWord,
  lostLine,
  lostTip,
  useZero,
  zero,
} from "../lib/zero";
import { Icon } from "./ui/icon";
import { Skeleton } from "./ui/skeleton";

function retry() {
  zero.retryNow();
}

// A page's top line on a phone (PhoneHeader), 52 px: the drawer's button and New task, or back to the list a page was
// opened from; the title in the middle, its menu's chevron when the page has one (`menu`, a TaskMenu); its state and
// `actions` at the end. A wider screen has TopBar instead. `title` null: still loading, its place held. `lead`: on a
// worker's page, its lead's name on a line above. `back`: where the back arrow goes, when the page has a list above it.
export function PhoneBar({
  title,
  lead,
  children,
  actions,
  back,
  menu,
}: {
  title: string | null;
  lead?: string;
  children?: ReactNode;
  actions?: ReactNode;
  back?: { to: string; label: string };
  menu?: ReactNode;
}) {
  const path = useRouterState({ select: (s) => s.location.pathname });
  // The machine out of reach a while (the list's line, hidden here): said, with a Retry, in the bar's own height.
  const lost = useZero(linkLost);
  const join = useZero(joinAgain);
  const limited = useZero(lostLine);
  const lostWhole = useZero(lostTip);
  // Its short line keeps its width: the workspace's name gives way, not the word.
  const damaged = useZero((s) => !!s.damaged);
  const word = useZero(linkWord);
  // Its tip: the whole of it, the lead's name first; none while it loads.
  let whole: string | undefined;
  if (title !== null) {
    whole = lead ? `${lead} › ${title}` : title;
  }
  // Its start: in the app, back up to a list; else back where the page says; else the drawer and New task.
  const up = inApp ? parentOf(path) : null;
  let start: ReactNode;
  if (up) {
    start = <AppBack up={up} />;
  } else if (back) {
    start = (
      <Link aria-label={back.label} className={round} to={back.to}>
        <Icon className="size-5 rotate-180" name="chevron-right" />
      </Link>
    );
  } else {
    start = (
      <>
        <button
          aria-label="Show the sidebar"
          className={round}
          onClick={openDrawer}
          type="button"
        >
          <Icon className="size-5" name="menu-2" />
        </button>
        <Link aria-label="New task" className={round} to="/new">
          <Icon className="size-5" name="compose" />
        </Link>
      </>
    );
  }
  const name = (
    <Skeleton
      className="min-w-0"
      data={title}
      label="Loading the name"
      sample="A task's name"
    >
      {(shown) => <span className="block truncate">{plain(shown)}</span>}
    </Skeleton>
  );
  const titled =
    isValidElement(menu) && (menu.type as { titles?: boolean }).titles === true;
  return (
    <header className="flex h-[calc(52px+env(safe-area-inset-top))] shrink-0 items-center px-2 pt-[env(safe-area-inset-top)] md:hidden">
      <div className="flex min-w-[72px] shrink-0 items-center">{start}</div>
      <h1
        className="flex min-w-0 flex-1 basis-0 flex-col items-center text-base font-[510]"
        title={whole}
      >
        {lead ? (
          <span className="text-faint max-w-full truncate text-xs leading-[14px] font-normal">
            {plain(lead)} ›
          </span>
        ) : null}
        {titled ? (
          cloneElement(menu as ReactElement<{ label?: ReactNode }>, {
            label: name,
          })
        ) : (
          <span className="flex max-w-full min-w-0 items-center">{name}</span>
        )}
      </h1>
      {!lost && word && (
        <span
          className="text-muted flex h-11 shrink-0 items-center px-2 text-[13px] whitespace-nowrap"
          role="status"
        >
          {word}
        </span>
      )}
      {lost && (
        <span
          className={`text-muted flex h-11 items-center px-2 text-[13px] whitespace-nowrap ${limited && !damaged ? "min-w-0 flex-1 justify-end" : "shrink-0"}`}
          title={lostWhole}
        >
          {limited ? (
            <span className="min-w-0 truncate">{limited}</span>
          ) : (
            "Can't reach"
          )}
          &nbsp;·&nbsp;
          <button
            className="text-ink h-11 font-medium"
            onClick={retry}
            type="button"
          >
            Retry
          </button>
          {join && (
            <>
              &nbsp;·&nbsp;
              <Link
                className="text-ink flex h-11 items-center font-medium"
                to="/account"
              >
                Join again
              </Link>
            </>
          )}
        </span>
      )}
      <div className="flex min-w-[72px] shrink-0 items-center justify-end">
        {actions}
        {children ? (
          <span className="flex size-9 shrink-0 items-center justify-center">
            {children}
          </span>
        ) : null}
      </div>
    </header>
  );
}

// The header's 36 px round buttons, 44 px to a finger.
const round =
  "hover:bg-hover relative flex size-9 shrink-0 items-center justify-center rounded-full transition-colors duration-150 after:absolute after:-inset-1";

// In the iPhone app, an iOS back button: a chevron and the list's title, up the app's hierarchy (lib/stack.ts) in place
// of this page in history, sliding the page back out.
function AppBack({ up }: { up: string }) {
  const title = listTitles[up] ?? "Back";
  return (
    <Link
      aria-label={`Back to ${title}`}
      className="-ml-1 flex h-11 max-w-[40%] shrink-0 items-center gap-0.5 rounded-lg pr-2 text-[17px]"
      onClick={backPressed}
      replace
      to={up}
    >
      <Icon className="size-6 shrink-0 rotate-180" name="chevron-right" />
      <span className="truncate">{title}</span>
    </Link>
  );
}
